use std::io;
use std::os::windows::process::CommandExt;
use std::process::{Command, Output};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const HIGH_INTEGRITY_SID: &str = "S-1-16-12288";
const PAGING_FILES_KEY: &str =
    r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management";

fn repair_command(task: &str) -> Option<(&'static str, &'static [&'static str])> {
    match task {
        "sfc" => Some(("sfc", &["/scannow"])),
        "dism-check" => Some(("DISM", &["/Online", "/Cleanup-Image", "/CheckHealth"])),
        "dism-scan" => Some(("DISM", &["/Online", "/Cleanup-Image", "/ScanHealth"])),
        "dism-restore" => Some(("DISM", &["/Online", "/Cleanup-Image", "/RestoreHealth"])),
        "chkdsk" => Some(("chkdsk", &["C:", "/scan"])),
        "flushdns" => Some(("ipconfig", &["/flushdns"])),
        _ => None,
    }
}

fn hibernate_command(enable: bool) -> (&'static str, &'static [&'static str]) {
    if enable {
        ("powercfg", &["/h", "on"])
    } else {
        ("powercfg", &["/h", "off"])
    }
}

fn run(program: &str, args: &[&str]) -> io::Result<Output> {
    let mut command = Command::new(program);
    command.args(args).creation_flags(CREATE_NO_WINDOW);
    command.output()
}

pub fn is_elevated() -> bool {
    match run("whoami", &["/groups"]) {
        Ok(output) => String::from_utf8_lossy(&output.stdout).contains(HIGH_INTEGRITY_SID),
        Err(_) => false,
    }
}

pub fn launch_elevated_copy() -> io::Result<()> {
    let exe = std::env::current_exe()?;
    let script = format!("Start-Process -FilePath '{}' -Verb RunAs", exe.display());
    run("powershell", &["-NoProfile", "-Command", &script])?;
    Ok(())
}

pub fn apply_swap_file(initial_mb: u32, max_mb: u32) -> io::Result<()> {
    if initial_mb == 0 || max_mb == 0 || initial_mb > max_mb {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Swap size must be greater than 0 and initial size must not exceed maximum size",
        ));
    }
    let paging_files = format!(r"C:\pagefile.sys {initial_mb} {max_mb}");
    // AutomaticManagedPagefile must stay 0, otherwise Windows ignores PagingFiles.
    run(
        "reg",
        &[
            "add",
            PAGING_FILES_KEY,
            "/v",
            "AutomaticManagedPagefile",
            "/t",
            "REG_DWORD",
            "/d",
            "0",
            "/f",
        ],
    )?;
    run(
        "reg",
        &[
            "add",
            PAGING_FILES_KEY,
            "/v",
            "PagingFiles",
            "/t",
            "REG_MULTI_SZ",
            "/d",
            &paging_files,
            "/f",
        ],
    )?;
    Ok(())
}

pub fn execute(task: &str) -> Result<String, String> {
    match repair_command(task) {
        Some((program, args)) => describe(run(program, args)),
        None => Err(format!("Unknown task: {task}")),
    }
}

pub fn set_hibernation(enable: bool) -> Result<String, String> {
    let (program, args) = hibernate_command(enable);
    describe(run(program, args))
}

fn describe(result: io::Result<Output>) -> Result<String, String> {
    let output = result.map_err(|err| format!("Failed to start process: {err}"))?;
    let mut text = String::new();
    push_section(&mut text, "stdout", &output.stdout);
    push_section(&mut text, "stderr", &output.stderr);
    if output.status.success() {
        return Ok(text.trim().to_string());
    }
    Err(format!(
        "Process exited with {}\n{text}",
        output.status.code().unwrap_or(-1)
    ))
}

fn push_section(text: &mut String, label: &str, bytes: &[u8]) {
    let section = String::from_utf8_lossy(bytes).trim().to_string();
    if !section.is_empty() {
        use std::fmt::Write;
        let _ = writeln!(text, "[{label}] {section}");
    }
}
