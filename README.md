# Windows Patcher

A small Rust + Slint desktop utility with a dark-sidebar dashboard layout that runs common Windows repair commands, detects and repairs NTFS filesystem corruption, toggles hibernation and changes the swap file (pagefile) size, with an in-app log coloring errors red.

## Usage

Run `cargo run --release` (or start the built `windows-patcher.exe`). Navigate with the left sidebar (Home / System repair / Diagnostics / System tools / Log). The sidebar bottom shows your elevation status - click **Restart as administrator** so repairs are allowed; a UAC prompt will appear. Buttons that need admin rights are greyed out until elevated.

On startup the app automatically scans the System log for NTFS corruption (Event 55) and reports the result in the log.

### Filesystem corruption detect & fix (Home page)

**Detect & fix filesystem corruption** checks two signals - recent Ntfs Event 55 entries (30 days) and the C: dirty bit - and when either is present it schedules `chkdsk /f` for the next restart (`chkntfs /c C:`) and tells you to reboot. This is the only way to repair persistent on-disk index corruption that SFC/DISM cannot reach.

### System repair (sidebar page)

Each button runs one command and streams its output to the log:

- **Repair system files** - `sfc /scannow`
- **Check image health** - `DISM /Online /Cleanup-Image /CheckHealth`
- **Scan image** - `DISM /Online /Cleanup-Image /ScanHealth`
- **Repair image** - `DISM /Online /Cleanup-Image /RestoreHealth` (takes several minutes)
- **Check disk C:** - `chkdsk C: /scan`
- **Flush DNS cache** - `ipconfig /flushdns`

### Diagnostics

Use these when repairs above report corruption they cannot fix:

- **SSD/HDD health (SMART)** - physical drive health via `Get-PhysicalDisk`; warns to back up data if any drive is Unhealthy
- **Volume dirty check (fsutil)** - whether C: is flagged dirty for chkdsk
- **Problem devices** - present devices whose driver status is not OK
- **Recent system errors (event log)** - critical/error System-log entries from the last 3 days
- **Storage errors, 30 days** - only disk/Ntfs/volmgr/storahci provider events; these directly indicate filesystem or controller trouble. Ntfs 55 = corrupted filesystem structure at runtime
- **Schedule disk check on reboot** - asks Windows to run `chkdsk /f` on C: at the next restart (undo with `chkntfs /x C:`). Use it when storage errors or a dirty volume are found; the check can take a long time.

### Hibernation and swap (System tools page)

- **Enable/disable hibernation** - `powercfg /h on` / `powercfg /h off`
- **Swap file** - pick initial and maximum pagefile size from dropdowns of common RAM-related sizes (1–128 GB) and press **Apply**. This writes to the registry (`HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management`) and takes effect after a reboot.

Only one task runs at a time; the log pane records what was started, what the command printed and whether it succeeded.