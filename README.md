# Windows Patcher

A small Rust + Slint desktop utility that runs common Windows repair commands, toggles hibernation and changes the swap file (pagefile) size, with an on-screen log showing every result.

## Usage

Run `cargo run --release` (or start the built `windows-patcher.exe`). The window shows your elevation status at the top - click **Restart as administrator** so system repairs are allowed; a UAC prompt will appear.

### System repair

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

### Hibernation and swap

- **Enable/disable hibernation** - `powercfg /h on` / `powercfg /h off`
- **Swap file** - pick initial and maximum pagefile size from dropdowns of common RAM-related sizes (1–128 GB) and press **Apply**. This writes to the registry (`HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management`) and takes effect after a reboot.

Only one task runs at a time; the log pane records what was started, what the command printed and whether it succeeded.