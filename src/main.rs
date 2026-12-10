mod commands;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use slint::{invoke_from_event_loop, Model, ModelRc, SharedString, VecModel, Weak};

slint::include_modules!();

const BUSY_MESSAGE: &str = "Another task is already running - wait for it to finish";
const MAX_SWAP_MB: u32 = 1_048_576;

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

fn append_log(weak: &Weak<MainWindow>, line: String) {
    let weak = weak.clone();
    invoke_from_event_loop(move || {
        if let Some(window) = weak.upgrade() {
            window.invoke_log_line(line.into());
        }
    })
    .expect("Slint event loop failed");
}

fn validate_sizes(initial_mb: i32, max_mb: i32) -> Result<(u32, u32), String> {
    if initial_mb <= 0 || max_mb <= 0 {
        return Err("Swap sizes must be greater than 0 MB".to_string());
    }
    if initial_mb > max_mb as i32 {
        return Err("Initial swap size must not exceed the maximum size".to_string());
    }
    if (initial_mb as u32) > MAX_SWAP_MB || (max_mb as u32) > MAX_SWAP_MB {
        return Err(format!("Swap sizes must not exceed {MAX_SWAP_MB} MB"));
    }
    Ok((initial_mb as u32, max_mb as u32))
}

fn main() {
    let window = MainWindow::new().expect("Failed to create window");
    let log_lines: ModelRc<SharedString> = ModelRc::new(VecModel::from(Vec::<SharedString>::new()));
    window.set_log_lines(log_lines.clone());
    window.on_log_line({
        move |line| {
            log_lines.push_row(line).expect("log model rejected row");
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

    window.on_repair_clicked({
        let (busy, weak) = (busy.clone(), weak.clone());
        move |task| {
            let id = task.to_string();
            spawn_task(busy.clone(), &weak, id.clone(), move || {
                commands::execute(&id)
            });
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
        move |initial, max| match validate_sizes(initial, max) {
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
