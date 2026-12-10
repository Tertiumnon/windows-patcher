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

### Hibernation and swap

- **Enable/disable hibernation** - `powercfg /h on` / `powercfg /h off`
- **Swap file** - pick initial and maximum pagefile size from dropdowns of common RAM-related sizes (1, 2, 4, 8, 16 or 32 GB) and press **Apply**. This writes to the registry (`HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management`) and takes effect after a reboot.

Only one task runs at a time; the log pane records what was started, what the command printed and whether it succeeded.