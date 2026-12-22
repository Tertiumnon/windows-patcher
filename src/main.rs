mod commands;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use slint::{invoke_from_event_loop, Model, ModelRc, VecModel, Weak};

slint::include_modules!();

const BUSY_MESSAGE: &str = "Another task is already running - wait for it to finish";

// (task id, needs administrator)
const SCAN_STEPS: [(&str, bool); 8] = [
    ("ntfs-status", false),
    ("storage-recent", false),
    ("devices", false),
    ("events", false),
    ("smart", true),
    ("dirty", true),
    ("sfc", true),
    ("dism-check", true),
];

fn spawn_task<F>(busy: Arc<AtomicBool>, weak: &Weak<MainWindow>, id: String, work: F)
where
    F: FnOnce() -> Result<String, String> + Send + 'static,
{
    if busy.swap(true, Ordering::SeqCst) {
        append_log(weak, BUSY_MESSAGE.to_string());
        return;
    }
    let thread_log = weak.clone();
    std::thread::spawn(move || {
        append_log(&thread_log, format!("> {id}"));
        match work() {
            Ok(output) => append_log(&thread_log, output),
            Err(error) => append_log(&thread_log, format!("ERROR: {error}")),
        }
        busy.store(false, Ordering::SeqCst);
    });
}

/// Runs the scan on a worker thread and clears the scanning state when it ends.
/// The caller must already hold the `busy` lock.
fn run_scan_in_background(busy: Arc<AtomicBool>, window: Weak<MainWindow>) {
    let thread_window = window.clone();
    std::thread::spawn(move || {
        run_scan(&thread_window);
        busy.store(false, Ordering::SeqCst);
        let finish = thread_window.clone();
        invoke_from_event_loop(move || {
            if let Some(window) = finish.upgrade() {
                window.set_is_scanning(false);
                window.set_scan_progress(0.0);
            }
        })
        .expect("Slint event loop failed");
    });
}

fn run_scan(window: &Weak<MainWindow>) {
    let elevated = commands::is_elevated();
    let mut skipped_admin = 0;
    let mut issues = false;
    let mut needs_reboot = false;
    for (index, (step, needs_admin)) in SCAN_STEPS.iter().enumerate() {
        append_log(window, format!("> {step}"));
        let outcome = if *needs_admin && !elevated {
            skipped_admin += 1;
            Err("skipped - administrator rights required".to_string())
        } else {
            commands::execute(step)
        };
        match &outcome {
            Ok(output) => append_log(window, output.clone()),
            Err(error) => append_log(window, format!("ERROR: {error}")),
        }
        issues |= classify(window, step, &outcome, &mut needs_reboot);
        let progress = (index + 1) as f32 / SCAN_STEPS.len() as f32;
        let setter = window.clone();
        invoke_from_event_loop(move || {
            if let Some(window) = setter.upgrade() {
                window.set_scan_progress(progress);
            }
        })
        .expect("Slint event loop failed");
    }
    if skipped_admin > 0 {
        report(
            window,
            &format!("{skipped_admin} checks skipped - restart as administrator for a full scan"),
            Severity::Warn,
        );
        issues = true;
    }
    if needs_reboot {
        report(
            window,
            "NEXT STEP: restart your PC now to apply the repair",
            Severity::Action,
        );
    } else if !issues {
        report(window, "All checks passed - nothing found", Severity::Ok);
    }
    append_log(window, "Scan & Fix finished.".to_string());
}

/// Logs findings for one step result; returns whether it is a problem and updates
/// `needs_reboot` when a repair was scheduled.
fn classify(
    window: &Weak<MainWindow>,
    step: &str,
    outcome: &Result<String, String>,
    needs_reboot: &mut bool,
) -> bool {
    let text = match outcome {
        Ok(text) => text.as_str(),
        Err(_) => return false,
    };
    match step {
        "ntfs-status" => {
            if text.contains("CORRUPTION_RECENT") {
                report(
                    window,
                    "Found: NTFS corruption on C: detected within 48 hours",
                    Severity::Action,
                );
                schedule_disk_check(window);
                report(
                    window,
                    "Fixed: C: marked dirty, repairing chkdsk scheduled at boot",
                    Severity::Ok,
                );
                *needs_reboot = true;
                true
            } else if text.contains("CORRUPTION_HISTORICAL") {
                report(
                    window,
                    "Historical NTFS corruption only (older than 48h) - may be gone; use the 'Filesystem detect & fix (NTFS)' tile to be sure",
                    Severity::Warn,
                );
                true
            } else {
                report(
                    window,
                    "NTFS: no corruption events in 30 days",
                    Severity::Ok,
                );
                false
            }
        }
        "dirty" => {
            if text.contains("has set dirty") {
                report(window, "Found: C: volume flagged dirty", Severity::Action);
                schedule_disk_check(window);
                *needs_reboot = true;
                true
            } else {
                report(window, "C: volume is not dirty", Severity::Ok);
                false
            }
        }
        "smart" => {
            if text.contains("Unhealthy") {
                report(
                    window,
                    "Found: drive SMART Unhealthy - back up your data immediately",
                    Severity::Action,
                );
                true
            } else {
                report(window, "SMART: drives healthy", Severity::Ok);
                false
            }
        }
        "devices" => {
            if text.contains("All present devices report status OK.") {
                report(window, "Devices: all drivers report OK", Severity::Ok);
                false
            } else {
                report(
                    window,
                    "Found: devices with problems (see console)",
                    Severity::Warn,
                );
                true
            }
        }
        "storage-recent" => {
            if text.contains("count=0") {
                report(
                    window,
                    "Storage: no errors in the last 7 days",
                    Severity::Ok,
                );
                false
            } else {
                report(
                    window,
                    "Found: storage errors in the last 7 days (see console)",
                    Severity::Warn,
                );
                true
            }
        }
        "events" => {
            if text.contains("No critical or error events") {
                report(window, "System log: no recent errors", Severity::Ok);
                false
            } else {
                report(
                    window,
                    "Found: recent system errors (see console)",
                    Severity::Warn,
                );
                true
            }
        }
        "sfc" => {
            if text.contains("did not find any integrity violations") {
                report(window, "SFC: no integrity violations", Severity::Ok);
                false
            } else if text.contains("successfully repaired")
                || text.contains("repaired successfully")
            {
                report(
                    window,
                    "Fixed: SFC repaired corrupted system files",
                    Severity::Ok,
                );
                false
            } else {
                report(
                    window,
                    "Found: SFC could not fix everything - run the 'Repair image (DISM)' tile",
                    Severity::Action,
                );
                true
            }
        }
        "dism-check" => {
            if text.contains("No component store corruption detected") {
                report(window, "DISM: component store healthy", Severity::Ok);
                false
            } else {
                report(
                    window,
                    "Found: component store corruption - run the 'Repair image (DISM)' tile",
                    Severity::Action,
                );
                true
            }
        }
        _ => false,
    }
}

fn schedule_disk_check(window: &Weak<MainWindow>) {
    append_log(
        window,
        "> auto-fix: dirty-set + schedule-chkdsk".to_string(),
    );
    // The dirty bit is what guarantees a repairing chkdsk at boot on all systems.
    if let Err(error) = commands::execute("dirty-set") {
        append_log(window, format!("ERROR: dirty-set: {error}"));
    }
    match commands::execute("schedule-chkdsk") {
        Ok(output) => append_log(window, output),
        Err(error) => {
            append_log(window, format!("ERROR: {error}"));
            report(
                window,
                "Could not schedule the disk repair automatically",
                Severity::Action,
            );
        }
    }
}

fn report(window: &Weak<MainWindow>, text: &str, severity: Severity) {
    let weak = window.clone();
    let finding = Finding {
        text: text.to_string().into(),
        severity,
    };
    invoke_from_event_loop(move || {
        if let Some(window) = weak.upgrade() {
            window.invoke_report_finding(finding.clone());
        }
    })
    .expect("Slint event loop failed");
}

fn append_log(weak: &Weak<MainWindow>, line: String) {
    let weak = weak.clone();
    invoke_from_event_loop(move || {
        if let Some(window) = weak.upgrade() {
            window.invoke_log_line(line.into());
        }
    })
    .expect("Slint event loop failed");
}

// keep in sync with SwapSizes.model in app.slint
const SWAP_SIZES_GB: [u32; 8] = [1, 2, 4, 8, 16, 32, 64, 128];

fn swap_size_mb(index: i32) -> Result<u32, String> {
    let Some(gigabytes) = usize::try_from(index)
        .ok()
        .and_then(|i| SWAP_SIZES_GB.get(i).copied())
    else {
        return Err(format!(
            "Invalid swap size selection '{index}' - pick a size from the list"
        ));
    };
    Ok(gigabytes * 1024)
}

fn resolve_sizes(initial_index: i32, max_index: i32) -> Result<(u32, u32), String> {
    let initial_mb = swap_size_mb(initial_index)?;
    let max_mb = swap_size_mb(max_index)?;
    if initial_mb > max_mb {
        return Err("Initial swap size must not exceed the maximum size".to_string());
    }
    Ok((initial_mb, max_mb))
}

fn main() {
    let window = MainWindow::new().expect("Failed to create window");
    let log_entries: ModelRc<LogEntry> = ModelRc::new(VecModel::from(Vec::<LogEntry>::new()));
    window.set_log_entries(log_entries.clone());
    let findings_model = std::rc::Rc::new(VecModel::from(Vec::<Finding>::new()));
    let findings: ModelRc<Finding> = ModelRc::new(findings_model.clone());
    window.set_findings(findings);
    let clear_model = findings_model.clone();
    window.on_report_finding({
        move |finding| {
            findings_model
                .push_row(finding)
                .expect("findings model rejected row");
        }
    });
    window.on_log_line({
        let window = window.as_weak();
        move |line| {
            let entry = LogEntry {
                is_error: line.starts_with("ERROR"),
                text: line,
            };
            log_entries.push_row(entry).expect("log model rejected row");
            if let Some(window) = window.upgrade() {
                window.set_console_line_count(window.get_console_line_count() + 1);
            }
        }
    });

    let elevated = commands::is_elevated();
    window.set_is_admin(elevated);
    let weak = window.as_weak();
    append_log(
        &weak,
        if elevated {
            "Windows Patcher started with administrator rights.".to_string()
        } else {
            "Started without elevation - use 'Restart as administrator' for system repairs."
                .to_string()
        },
    );

    let busy = Arc::new(AtomicBool::new(false));
    spawn_task(
        busy.clone(),
        &weak,
        "startup filesystem scan".to_string(),
        commands::ntfs_status,
    );

    window.on_repair_clicked({
        let (busy, weak) = (busy.clone(), weak.clone());
        move |task| {
            let id = task.to_string();
            match id.as_str() {
                "ntfs-auto" => spawn_task(
                    busy.clone(),
                    &weak,
                    id,
                    commands::detect_and_repair_filesystem,
                ),
                _ => spawn_task(busy.clone(), &weak, id.clone(), move || {
                    commands::execute(&id)
                }),
            }
        }
    });

    window.on_hibernate_clicked({
        let (busy, weak) = (busy.clone(), weak.clone());
        move |enable| {
            spawn_task(busy.clone(), &weak, "hibernation".to_string(), move || {
                commands::set_hibernation(enable)
            });
        }
    });

    window.on_swap_clicked({
        let (busy, weak) = (busy.clone(), weak.clone());
        move |initial, max| match resolve_sizes(initial, max) {
            Err(error) => append_log(&weak, format!("ERROR: {error}")),
            Ok((initial_mb, max_mb)) => {
                spawn_task(busy.clone(), &weak, "swap file".to_string(), move || {
                    commands::apply_swap_file(initial_mb, max_mb)
                        .map_err(|err| format!("Failed to update pagefile registry: {err}"))?;
                    Ok(format!(
                        "Pagefile set to {initial_mb}-{max_mb} MB on C:. Reboot required to apply."
                    ))
                })
            }
        }
    });

    window.on_scan_fix_clicked({
        let (busy, weak, clear_findings) = (busy.clone(), weak.clone(), clear_model.clone());
        move || {
            if busy.swap(true, Ordering::SeqCst) {
                append_log(&weak, BUSY_MESSAGE.to_string());
                return;
            }
            // Entered only after the lock is taken: a rejected scan would otherwise
            // leave the button stuck on "Scanning..." with no way to restart it.
            if let Some(window) = weak.upgrade() {
                window.set_is_scanning(true);
                window.set_scan_progress(0.0);
                clear_findings.clear();
            }
            run_scan_in_background(busy.clone(), weak.clone());
        }
    });

    window.on_elevate_clicked({
        let weak = weak.clone();
        move || match commands::launch_elevated_copy() {
            Ok(()) => {
                append_log(
                    &weak,
                    "Relaunching elevated - closing this window.".to_string(),
                );
                slint::quit_event_loop().expect("Failed to quit event loop");
            }
            Err(error) => append_log(&weak, format!("ERROR: could not elevate: {error}")),
        }
    });

    window.run().expect("Failed to run Slint app");
}

#[cfg(test)]
mod tests {
    use super::{resolve_sizes, swap_size_mb};

    #[test]
    fn swap_size_converts_a_selection_index_to_megabytes() {
        assert_eq!(swap_size_mb(0), Ok(1024));
        assert_eq!(swap_size_mb(7), Ok(131_072));
    }

    #[test]
    fn swap_size_rejects_a_selection_outside_the_list() {
        assert!(swap_size_mb(-1).is_err());
        assert!(swap_size_mb(8).is_err());
    }

    #[test]
    fn resolve_sizes_accepts_an_initial_size_below_the_maximum() {
        assert_eq!(resolve_sizes(3, 4), Ok((8192, 16_384)));
        assert_eq!(resolve_sizes(3, 3), Ok((8192, 8192)));
    }

    #[test]
    fn resolve_sizes_rejects_an_initial_size_above_the_maximum() {
        assert!(resolve_sizes(5, 4).is_err());
    }
}
