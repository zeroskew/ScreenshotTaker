# Screenshot Taker

A screenshot tool with an annotation editor, in Rust. It is a port of the core of
[Greenshot](https://github.com/greenshot/greenshot) without the uploads and Office plugins. It runs on
Windows and Linux.

It is not made or endorsed by the Greenshot team. Their name and logo are trademarks, so
this project uses its own.

## Use

Windows: `cargo build --release`, then start `target/release/ScreenshotTaker.exe`. `scripts/Build and Run.ps1` does both.

Linux: `sudo dnf install ./ScreenshotTaker-*.x86_64.rpm`, then start Screenshot Taker from the application menu.
`scripts/Build Linux RPM.ps1` builds this package on Windows and puts it in `dist`.
`scripts/Build and Deploy to Fedora VM.ps1` also installs and starts it in a VMware machine, set at the top of the script.

An icon appears next to the clock. From then on Screenshot Taker starts at logon, the settings can turn that off.
On Windows, turning "Start at logon" on in the settings makes a scheduled task which starts it as administrator, so that the
hotkeys also work in administrator programs. Windows asks for permission once. Without it, or if you never touched the switch,
it starts without administrator rights.

A capture opens in the editor and is copied to the clipboard. The settings can change both, for example to a menu that asks
each time.

Ctrl+PrintScreen captures a region you select. The icon's menu also captures a window, the full screen or the last region
again. Those have no hotkeys. To set one, click its field in the settings and press the keys.

While selecting: Space switches between region and window, Z shows or hides the magnifier, the arrow keys move the mouse
by a pixel (Ctrl: ten), Shift keeps the width or the height, Enter starts and ends a selection, Esc cancels.
Press the right mouse button while you hold the left one to type the exact size, or change it with the arrows.

The settings can change the color of the selection, and show its dimensions at the center, at the sides or not at all.

"Appearance" in the settings has themes, which make the windows easy to tell from other programs. On Windows 11 they also color
the title bar and the outline of the windows.

Every capture also works as a command, see `ScreenshotTaker help`. Settings are in the settings window, or in
`%APPDATA%\ScreenshotTaker\config\config.toml` (Linux: `~/.config/screenshottaker/config.toml`).

### Updates

Screenshot Taker asks GitHub for a new version a minute after it starts and then twice a day. The settings can turn that off,
"Check for updates…" in the icon's menu does it right away.

- Windows: the new version is downloaded and replaces the exe when you choose "Restart to update" in the menu, or exit.
  Open editors stay open.
- Linux: the new package is downloaded, "Install and restart" in the window of "Check for updates…" installs it with `dnf`.
  The desktop asks for your password. Without `dnf` or `pkexec` it only tells you about the new version.

### Linux

- KDE: the hotkey is set in System Settings > Keyboard > Shortcuts. Ctrl+PrintScreen works after the installation, also when
  Screenshot Taker isn't running.
- Other desktops with Wayland ask once for permission to take pictures, and for the hotkeys. This needs their "portal" to
  support it.
- X11: Screenshot Taker listens to the hotkeys itself, like on Windows.
- It captures the monitor with the mouse. Wayland doesn't tell programs where windows are, so capturing a window is done by
  KDE and isn't possible on other desktops with Wayland.
- The font follows the desktop, and so do the colors with the theme "Desktop".

## Code

| File | |
|---|---|
| `capture.rs`, `capture_linux.rs` | takes the picture, lists the windows |
| `overlay.rs` | the capture screen: selection, magnifier, menu |
| `editor.rs`, `settings.rs` | the editor and the settings window |
| `theme.rs`, `widgets.rs` | colors, icons, buttons and other controls |
| `doc.rs` | image, objects, undo |
| `render.rs`, `effects.rs` | drawing, used by the screen and the export |
| `output.rs` | files and clipboard |
| `daemon.rs` | Windows: tray icon and hotkeys. Keeps one hidden `ScreenshotTaker standby` process ready, so a capture shows at once |
| `daemon_linux.rs` | Linux: the same without the waiting process |
| `recorder.rs` | the field which takes the pressed keys as a hotkey |
| `hotkeys.rs`, `feedback.rs` | names of hotkeys and commands, the camera sound |
| `update.rs`, `update_window.rs`, `http.rs` | finds, downloads and installs new versions |
| `curtain.rs` | keeps a new window hidden until it has a picture |
| `platform.rs` | the small differences between systems |
| `icon.rs` | the icon of the program |
| `packaging/linux` | files for the application menu and KDE |
| `packaging/windows`, `build.rs` | the icon of the exe |

`cargo test` runs without opening windows.

`scripts/Build, Commit and Publish.ps1` makes a release: it raises the version if needed, tests, builds the exe and the RPM,
commits and pushes everything, and publishes both files on GitHub. It needs the GitHub CLI, logged in.

## License

GPL-3.0-or-later, like Greenshot: parts follow its source code.
