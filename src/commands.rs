use std::io;
use std::os::windows::process::CommandExt;
use std::process::{Command, Output};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const HIGH_INTEGRITY_SID: &str = "S-1-16-12288";
const PAGING_FILES_KEY: &str =
    r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management";
const SMART_SCRIPT: &str =
    "Get-PhysicalDisk | Format-Table FriendlyName, HealthStatus, OperationalStatus -AutoSize";
const NTFS_SCAN_SCRIPT: &str = "$e = Get-WinEvent -FilterHashtable @{LogName='System'; Id=55; ProviderName='Ntfs'; StartTime=(Get-Date).AddDays(-30)} -MaxEvents 20 -ErrorAction SilentlyContinue; if ($e) { $recent = ((Get-Date) - $e[0].TimeCreated).TotalHours -lt 48; $kind = if ($recent) { 'CORRUPTION_RECENT' } else { 'CORRUPTION_HISTORICAL' }; $kind + ' events=' + @($e).Count + ' last=' + $e[0].TimeCreated.ToString('yyyy-MM-dd HH:mm') } else { 'CLEAN' }";
const STORAGE_RECENT_SCRIPT: &str = "$e = Get-WinEvent -FilterHashtable @{LogName='System'; ProviderName=@('disk','Ntfs','volmgr','storahci'); StartTime=(Get-Date).AddDays(-7)} -MaxEvents 5 -ErrorAction SilentlyContinue; if ($e) { 'STORAGE_RECENT count=' + @($e).Count + ' last=' + $e[0].TimeCreated.ToString('yyyy-MM-dd HH:mm') } else { 'STORAGE_RECENT count=0' }";
const PROBLEM_DEVICES_SCRIPT: &str = "$d = Get-PnpDevice -PresentOnly | Where-Object { $_.Status -ne 'OK' }; if ($d) { $d | Format-Table FriendlyName, InstanceId, Status -AutoSize } else { 'All present devices report status OK.' }";
const EVENT_LOG_SCRIPT: &str = "$e = Get-WinEvent -FilterHashtable @{LogName='System'; Level=1,2; StartTime=(Get-Date).AddDays(-3)} -MaxEvents 30 -ErrorAction SilentlyContinue; if ($e) { $e | Format-Table TimeCreated, ProviderName, Id, Message -Wrap -AutoSize } else { 'No critical or error events in the System log over the last 3 days.' }";
const STORAGE_EVENTS_SCRIPT: &str = "$e = Get-WinEvent -FilterHashtable @{LogName='System'; ProviderName=@('disk','Ntfs','volmgr','storahci'); StartTime=(Get-Date).AddDays(-30)} -MaxEvents 50 -ErrorAction SilentlyContinue; if ($e) { $e | Format-Table TimeCreated, ProviderName, Id, Message -Wrap -AutoSize; ''; 'Storage-related errors found - see providers disk/Ntfs/volmgr/storahci above for the failing component.' } else { 'No storage errors (disk/Ntfs/volmgr/storahci IDs) in the last 30 days.' }";

fn repair_command(task: &str) -> Option<(&'static str, &'static [&'static str])> {
    match task {
        "sfc" => Some(("sfc", &["/scannow"])),
        "dism-check" => Some(("DISM", &["/Online", "/Cleanup-Image", "/CheckHealth"])),
        "dism-scan" => Some(("DISM", &["/Online", "/Cleanup-Image", "/ScanHealth"])),
        "dism-restore" => Some(("DISM", &["/Online", "/Cleanup-Image", "/RestoreHealth"])),
        "chkdsk" => Some(("chkdsk", &["C:", "/scan"])),
        "flushdns" => Some(("ipconfig", &["/flushdns"])),
        "smart" => Some(("powershell", &["-NoProfile", "-Command", SMART_SCRIPT])),
        "dirty" => Some(("fsutil", &["dirty", "query", "C:"])),
        "devices" => Some((
            "powershell",
            &["-NoProfile", "-Command", PROBLEM_DEVICES_SCRIPT],
        )),
        "events" => Some(("powershell", &["-NoProfile", "-Command", EVENT_LOG_SCRIPT])),
        "storage-events" => Some((
            "powershell",
            &["-NoProfile", "-Command", STORAGE_EVENTS_SCRIPT],
        )),
        "schedule-chkdsk" => Some(("chkntfs", &["/c", "C:"])),
        "dirty-set" => Some(("fsutil", &["dirty", "set", "C:"])),
        "ntfs-status" => Some(("powershell", &["-NoProfile", "-Command", NTFS_SCAN_SCRIPT])),
        "storage-recent" => Some((
            "powershell",
            &["-NoProfile", "-Command", STORAGE_RECENT_SCRIPT],
        )),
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
    let (program, args) = repair_command(task).ok_or_else(|| format!("Unknown task: {task}"))?;
    let result = describe(run(program, args));
    match &result {
        Ok(text) if task == "smart" && text.contains("Unhealthy") => Ok(format!(
            "{text}\n\nA drive reports Unhealthy SMART status - back up your data before doing anything else."
        )),
        Ok(text) if task == "schedule-chkdsk" => Ok(format!(
            "{text}\n\nchkdsk /f is scheduled for C: at the next restart - it can take a long time, do not power off during it. Undo with 'chkntfs /x C:'."
        )),
        Err(error) if error.contains("Access is denied") => {
            Err(format!("{error} - run as administrator"))
        }
        _ => result,
    }
}

/// Scans for NTFS corruption (Event 55) and a dirty volume bit; schedules `chkdsk /f`
/// at next boot when either signal is present. Returns the log text.
pub fn detect_and_repair_filesystem() -> Result<String, String> {
    let scan = describe(run(
        "powershell",
        &["-NoProfile", "-Command", NTFS_SCAN_SCRIPT],
    ))?;
    let found_corruption = scan.contains("CORRUPTION_");
    let dirty = match describe(run("fsutil", &["dirty", "query", "C:"])) {
        Ok(text) => text.contains("has set dirty"),
        Err(error) if error.contains("Access is denied") => false,
        Err(error) => return Err(error),
    };
    if !found_corruption && !dirty {
        return Ok(
            "No NTFS corruption events and C: is not dirty - filesystem looks clean.".to_string(),
        );
    }
    let signals = format!(
        "scan: {} | dirty bit: {}",
        if found_corruption {
            "damage found"
        } else {
            "clean"
        },
        if dirty { "set" } else { "not set" }
    );
    // Marking C: dirty guarantees autochk runs a real repairing chkdsk at boot,
    // which plain 'chkntfs /c' does not ensure on all systems.
    describe(run("fsutil", &["dirty", "set", "C:"]))?;
    describe(run("chkntfs", &["/c", "C:"])).map(|text| {
        format!(
            "{signals}\n{text}\n\nFound filesystem damage ({signals}). C: is marked dirty and disk check is scheduled for the next restart - chkdsk will repair it during boot, do not power off. The dirty flag clears itself after the repair."
        )
    })
}

pub fn ntfs_status() -> Result<String, String> {
    match describe(run("powershell", &["-NoProfile", "-Command", NTFS_SCAN_SCRIPT]))?.as_str() {
        scan if scan.contains("CORRUPTION_RECENT") => Ok(format!(
            "{scan}\nRECENT NTFS corruption - damage is active, use 'Filesystem detect & fix (NTFS)' and restart to repair it."
        )),
        scan if scan.contains("CORRUPTION_HISTORICAL") => Ok(format!(
            "{scan}\nHistorical corruption events only (none in the last 48 hours) - may already be gone; run 'Filesystem detect & fix (NTFS)' to be sure."
        )),
        _ => Ok("No NTFS corruption events (Event 55) in the last 30 days.".to_string()),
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
