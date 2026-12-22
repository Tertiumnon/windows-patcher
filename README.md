# Windows Patcher

A small Rust + Slint desktop utility in the style of Advanced SystemCare: one big **Scan & Fix** button, tool tiles for individual actions, and a live console docked along the bottom that streams every check and repair output. The tool area is split into tabs, one per area of the machine.

## Tabs

- **System** - the **Scan & Fix** button, its **Results** panel and every system tile: filesystem detect & fix, SFC, DISM, schedule chkdsk, SMART, problem devices, storage errors and recent errors.
- **RAM/SWAP** - the memory-file controls: hibernation on/off and the pagefile sizes.

The tabs are the only switch there is; each one scrolls on its own when it does not fit the window.

## Usage

Run `cargo run --release` (or start the built `windows-patcher.exe`). The app starts a background NTFS corruption scan immediately and prints the result to the console; nothing else runs until you ask for it.

- **Scan & Fix** (big circular button) runs all checks and repairs in order with a progress bar: NTFS corruption scan, storage events, problem devices, recent system errors, SMART health, dirty bit, SFC and DISM CheckHealth. The **Results** panel then lists what was found, what was fixed and what to do next (e.g. restart the PC). When NTFS corruption or a dirty bit is found, the scan automatically schedules `chkdsk /f` for the next boot. Steps needing admin rights are skipped with a note when not elevated. DISM /RestoreHealth is intentionally not part of the automatic run (it can take 20+ minutes) - use its tile instead.
- **Tool tiles** trigger single actions: filesystem detect & fix, SFC, DISM repair, schedule chkdsk, SMART, problem devices, storage errors, recent errors. Only one task runs at a time - starting a second one while a task is running is refused with a note in the console instead of queueing.
- The **Hibernation** buttons and the **Swap file** Apply button also need administrator rights, so they are disabled until you elevate.
- The header shows your elevation status - click **Restart as administrator** so repairs are allowed; a UAC prompt will appear. Tiles that need admin rights are greyed out until elevated.

### Filesystem corruption detect & fix

**Filesystem detect & fix (NTFS)** checks two signals - recent Ntfs Event 55 entries (30 days) and the C: dirty bit - and when either is present it schedules `chkdsk /f` for the next restart (`chkntfs /c C:`) and tells you to reboot. This is the only way to repair persistent on-disk index corruption that SFC/DISM cannot reach.

### System repair tiles

- **Repair system files (SFC)** - `sfc /scannow`; repairs damaged Windows system files.
- **Repair image (DISM)** - `DISM /Online /Cleanup-Image /RestoreHealth`; fixes the component store via Windows Update. Run SFC first; if SFC reports problems it could not fix, run this (takes several minutes).
- **Schedule chkdsk on reboot** - `chkntfs /c C:` marks C: dirty so the repair runs at next boot. Undo with `chkntfs /x C:`.

### Diagnostic tiles

- **SSD/HDD health (SMART)** - physical drive health via `Get-PhysicalDisk`; warns to back up data if any drive is Unhealthy.
- **Problem devices** - present devices whose driver status is not OK.
- **Storage errors, 30 days** - only disk/Ntfs/volmgr/storahci provider events; these directly indicate filesystem or controller trouble. Ntfs 55 = corrupted filesystem structure at runtime.
- **Recent system errors** - critical/error System-log entries from the last 3 days.

If SMART says Unhealthy or storage errors repeat on consecutive boots, suspect the drive/cable before any software fix.

### Hibernation and swap

- **Enable/disable hibernation** - `powercfg /h on` / `powercfg /h off`
- **Swap file** - pick initial and maximum pagefile size from dropdowns of common sizes (1–128 GB) and press **Apply**. This writes to the registry (`HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management`) and takes effect after a reboot.

## Console

The console sits along the bottom edge at full width and is a single stream: it records what was started, what the command printed and whether it succeeded, in the order it happened. It follows the newest line automatically as output arrives; scroll it back at any time, but the next line re-pins the view.