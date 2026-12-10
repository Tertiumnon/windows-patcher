mod commands;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use slint::{invoke_from_event_loop, Model, ModelRc, VecModel, Weak};

slint::include_modules!();

const BUSY_MESSAGE: &str = "Another task is already running - wait for it to finish";

// (task id, needs administrator)
const SCAN_STEPS: [(&str, bool); 8] = [
    ("ntfs-status", false),
    ("storage-events", false),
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

fn start_scan_and_fix(busy: Arc<AtomicBool>, window: Weak<MainWindow>) {
    if busy.swap(true, Ordering::SeqCst) {
        append_log(&window, BUSY_MESSAGE.to_string());
        return;
    }
    let thread_window = window.clone();
    std::thread::spawn(move || {
        let elevated = commands::is_elevated();
        for (step, needs_admin) in SCAN_STEPS {
            append_log(&thread_window, format!("> {step}"));
            if needs_admin && !elevated {
                append_log(
                    &thread_window,
                    "ERROR: skipped - administrator rights required".to_string(),
                );
                continue;
            }
            match commands::execute(step) {
                Ok(output) => append_log(&thread_window, output),
                Err(error) => append_log(&thread_window, format!("ERROR: {error}")),
            }
        }
        append_log(&thread_window, "Scan & Fix finished.".to_string());
        busy.store(false, Ordering::SeqCst);
        invoke_from_event_loop(move || {
            if let Some(window) = thread_window.upgrade() {
                window.set_is_scanning(false);
            }
        })
        .expect("Slint event loop failed");
    });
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
    window.on_log_line({
        move |line| {
            let entry = LogEntry {
                is_error: line.starts_with("ERROR"),
                text: line,
            };
            log_entries.push_row(entry).expect("log model rejected row");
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
        let (busy, weak) = (busy.clone(), weak.clone());
        move || {
            if let Some(window) = weak.upgrade() {
                window.set_is_scanning(true);
            }
            start_scan_and_fix(busy.clone(), weak.clone());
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
