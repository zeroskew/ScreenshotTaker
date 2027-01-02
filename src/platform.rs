//! The few things which differ per system.

use crate::doc::IRect;

#[cfg(windows)]
mod imp {
    use super::*;
    use crate::capture::Pointer;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_CANCELLED, HWND, POINT},
        Graphics::Dwm::{
            DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_CLOAK, DWMWA_TEXT_COLOR, DWMWA_TRANSITIONS_FORCEDISABLED, DwmFlush, DwmSetWindowAttribute,
        },
        Graphics::Gdi::{
            BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush,
            GetObjectW, SelectObject,
        },
        Media::Audio::{PlaySoundW, SND_MEMORY, SND_NODEFAULT},
        System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegDeleteKeyValueW, RegSetKeyValueW},
        System::Threading::{GetCurrentThreadId, GetExitCodeProcess, INFINITE, WaitForSingleObject},
        UI::{
            Shell::{
                IsUserAnAdmin, NIF_INFO, NIIF_INFO, NIIF_NOSOUND, NIM_MODIFY, NOTIFYICONDATAW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS,
                SHELLEXECUTEINFOW, ShellExecuteExW, Shell_NotifyIconW,
            },
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            WindowsAndMessaging::{
                CURSOR_SHOWING, CURSORINFO, DI_NORMAL, DrawIconEx, GetCursorInfo, GetIconInfo, ICONINFO,
                GetCursorPos, HWND_TOPMOST, MB_ICONERROR, MB_OK, MessageBoxW, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, ShowWindow, GetMessageW, MSG, PostThreadMessageW, WM_NULL, SetCursorPos, SetForegroundWindow,
                SetWindowPos,
            },
        },
    };

    /// Get real pixels from Windows, not scaled ones.
    pub fn init() {
        unsafe {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            // Windows shows a busy cursor for a new program until it reads its first message
            let mut msg: MSG = std::mem::zeroed();
            if PostThreadMessageW(GetCurrentThreadId(), WM_NULL, 0, 0) != 0 {
                GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0);
            }
        }
    }

    pub fn cursor() -> Option<(i32, i32)> {
        let mut p = POINT { x: 0, y: 0 };
        (unsafe { GetCursorPos(&mut p) } != 0).then_some((p.x, p.y))
    }

    /// A window, usable from every thread.
    #[derive(Clone, Copy)]
    pub struct Window(isize);

    impl Window {
        pub fn new(w: &impl HasWindowHandle) -> Option<Window> {
            match w.window_handle().ok()?.as_raw() {
                RawWindowHandle::Win32(h) => Some(Window(h.hwnd.get())),
                _ => None,
            }
        }
    }

    fn set(hwnd: HWND, attribute: i32, on: bool) {
        set_value(hwnd, attribute, on as u32);
    }

    fn set_value(hwnd: HWND, attribute: i32, value: u32) {
        unsafe { DwmSetWindowAttribute(hwnd, attribute as u32, (&raw const value).cast(), 4) };
    }

    /// Color the title bar, its text and the outline of the window, each as red, green, blue. Windows 10 can't, there nothing changes.
    pub fn color_frame(w: Window, title: [u8; 3], text: [u8; 3], edge: [u8; 3]) {
        for (attribute, [r, g, b]) in [(DWMWA_CAPTION_COLOR, title), (DWMWA_TEXT_COLOR, text), (DWMWA_BORDER_COLOR, edge)] {
            set_value(w.0 as _, attribute, u32::from_le_bytes([r, g, b, 0]));
        }
    }

    /// Keep the window out of sight until `reveal`, also while it is open: Windows shows a new window white until its picture is drawn.
    pub fn cloak(w: Window) {
        set(w.0 as _, DWMWA_CLOAK, true);
        set(w.0 as _, DWMWA_TRANSITIONS_FORCEDISABLED, true);
    }

    pub fn hide(w: Window) {
        unsafe { ShowWindow(w.0 as _, SW_HIDE) };
    }

    /// Put the window over the area, still out of sight.
    pub fn cover(w: Window, b: IRect) {
        // A window of exactly the size of the screen can make the graphics driver switch to fullscreen mode, which blinks.
        // One more line, below the screen, avoids that.
        // The first line of a window with a shadow but no title bar isn't part of its content: it would drag the window and move the
        // picture down. So it goes above the screen
        unsafe { SetWindowPos(w.0 as _, HWND_TOPMOST, b.l, b.t - 1, b.w(), b.h() + 2, SWP_SHOWWINDOW | SWP_NOACTIVATE) };
    }

    pub fn uncloak(w: Window) {
        let hwnd = w.0 as HWND;
        // Wait until the last picture has arrived
        unsafe { DwmFlush() };
        set(hwnd, DWMWA_CLOAK, false);
        unsafe { SetForegroundWindow(hwnd) };
    }

    pub fn reveal(w: Window) {
        uncloak(w);
        unsafe {
            // Windows changes the cursor only when the mouse moves, so move it by a pixel and back
            if let Some((x, y)) = cursor() {
                SetCursorPos(x ^ 1, y);
                SetCursorPos(x, y);
            }
        }
    }

    /// None while it is hidden, for example during typing.
    pub fn pointer() -> Option<Pointer> {
        unsafe {
            let mut info = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..std::mem::zeroed() };
            if GetCursorInfo(&mut info) == 0 || info.flags != CURSOR_SHOWING {
                return None;
            }
            let mut icon: ICONINFO = std::mem::zeroed();
            if GetIconInfo(info.hCursor, &mut icon) == 0 {
                return None;
            }
            let mut bitmap: BITMAP = std::mem::zeroed();
            // Without colors it has two pictures below each other
            let colors = !icon.hbmColor.is_null();
            let source = if colors { icon.hbmColor } else { icon.hbmMask };
            GetObjectW(source as _, size_of::<BITMAP>() as i32, (&raw mut bitmap).cast());
            let (w, h) = (bitmap.bmWidth, if colors { bitmap.bmHeight } else { bitmap.bmHeight / 2 });
            DeleteObject(icon.hbmMask as _);
            if colors {
                DeleteObject(icon.hbmColor as _);
            }
            if !(1..=512).contains(&w) || !(1..=512).contains(&h) {
                return None;
            }
            // Windows only draws it. The difference between black and white below tells how transparent it is
            let draw = |below: u8| -> Option<Vec<u8>> {
                let dc = CreateCompatibleDC(std::ptr::null_mut());
                let mut format: BITMAPINFO = std::mem::zeroed();
                format.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
                (format.bmiHeader.biWidth, format.bmiHeader.biHeight) = (w, -h);
                (format.bmiHeader.biPlanes, format.bmiHeader.biBitCount) = (1, 32);
                let mut bits = std::ptr::null_mut();
                let dib = CreateDIBSection(dc, &format, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
                let mut out = None;
                if !dib.is_null() {
                    let len = (w * h * 4) as usize;
                    std::ptr::write_bytes(bits.cast::<u8>(), below, len);
                    let old = SelectObject(dc, dib as _);
                    if DrawIconEx(dc, 0, 0, info.hCursor, w, h, 0, std::ptr::null_mut(), DI_NORMAL) != 0 {
                        GdiFlush();
                        out = Some(std::slice::from_raw_parts(bits.cast::<u8>(), len).to_vec());
                    }
                    SelectObject(dc, old);
                    DeleteObject(dib as _);
                }
                DeleteDC(dc);
                out
            };
            let (black, white) = (draw(0)?, draw(255)?);
            let pixels = black.chunks_exact(4).zip(white.chunks_exact(4)).map(|(b, w)| {
                // Inverting pixels are white on black and black on white: they come out as transparent here
                let alpha = 255 - (w[1] as i32 - b[1] as i32).clamp(0, 255);
                let inverts = b[1] > w[1];
                [b[2], b[1], b[0], if inverts { 0 } else { alpha as u8 }]
            }).collect();
            Some(Pointer { x: info.ptScreenPos.x - icon.xHotspot as i32, y: info.ptScreenPos.y - icon.yHotspot as i32, width: w, pixels })
        }
    }

    pub fn play(wav: &[u8]) {
        unsafe { PlaySoundW(wav.as_ptr().cast(), std::ptr::null_mut(), SND_MEMORY | SND_NODEFAULT) };
    }

    /// Only the process with the icon next to the clock can show notifications. It reads what the capture prints.
    pub fn notify(text: &str) {
        use std::io::Write;
        let _ = writeln!(std::io::stdout(), "{}", text.replace('\n', "\t"));
    }

    /// The other end of it.
    pub fn balloon(tray: isize, text: &str) {
        unsafe {
            let mut data = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: tray as _, uFlags: NIF_INFO, ..std::mem::zeroed() };
            data.dwInfoFlags = NIIF_INFO | NIIF_NOSOUND;
            for (to, c) in data.szInfoTitle.iter_mut().zip("Screenshot Taker".encode_utf16()) {
                *to = c;
            }
            // The end stays 0
            for (to, c) in data.szInfo[..255].iter_mut().zip(text.trim().replace('\t', "\n").encode_utf16()) {
                *to = c;
            }
            // The library doesn't tell the number of the icon, but there is only one
            for id in 0..4 {
                data.uID = id;
                if Shell_NotifyIconW(NIM_MODIFY, &data) != 0 {
                    return;
                }
            }
        }
    }

    pub fn error_box(text: &str) {
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        unsafe { MessageBoxW(std::ptr::null_mut(), wide(text).as_ptr(), wide("Screenshot Taker").as_ptr(), MB_OK | MB_ICONERROR) };
    }

    pub fn no_animation(_: &eframe::CreationContext<'_>) {}

    /// Only a scheduled task can start a program as administrator at logon without a question. Without administrator rights the
    /// hotkeys don't work while a window of an administrator program is active.
    const TASK: &str = "ScreenshotTaker elevated";

    /// The switch in the settings makes the task, which Windows asks the user to allow. Without that the normal entry has to do.
    /// Never both: the one without administrator rights could win. The Task Manager keeps its own list of what the user turned off
    /// there, so this doesn't undo that.
    pub fn autostart_entry(on: bool, asked: bool) -> anyhow::Result<()> {
        let mut task = task_exists();
        if asked && (on || task) {
            let allowed = if unsafe { IsUserAnAdmin() } != 0 { autostart_task(on.then(user).as_deref()).map(|_| true)? } else { ask_for_task(on)? };
            if !on && !allowed {
                anyhow::bail!("Windows needs your permission to remove the task \"{TASK}\"");
            }
            task = on && (allowed || task);
        }
        run_entry("Software\\Microsoft\\Windows\\CurrentVersion\\Run", on && !task)
    }

    fn user() -> String {
        let var = |name| std::env::var(name).unwrap_or_default();
        format!("{}\\{}", var("USERDOMAIN"), var("USERNAME"))
    }

    fn schtasks() -> std::process::Command {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        let mut c = std::process::Command::new(std::path::Path::new(&windows).join("System32\\schtasks.exe"));
        c.creation_flags(CREATE_NO_WINDOW).stdin(std::process::Stdio::null());
        c
    }

    fn task_exists() -> bool {
        schtasks().args(["/query", "/tn", TASK]).output().is_ok_and(|o| o.status.success())
    }

    /// Run `autostart_task` in a process with administrator rights. Returns false when the user doesn't allow it.
    fn ask_for_task(on: bool) -> anyhow::Result<bool> {
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        // The administrator can be another user than this one
        let args = if on { format!("autostart on \"{}\"", user()) } else { "autostart off".into() };
        let (verb, exe, args) = (wide("runas"), wide(&std::env::current_exe()?.display().to_string()), wide(&args));
        unsafe {
            let mut info = SHELLEXECUTEINFOW {
                cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
                fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
                lpVerb: verb.as_ptr(),
                lpFile: exe.as_ptr(),
                lpParameters: args.as_ptr(),
                nShow: SW_HIDE,
                ..std::mem::zeroed()
            };
            if ShellExecuteExW(&mut info) == 0 {
                let e = std::io::Error::last_os_error();
                return if e.raw_os_error() == Some(ERROR_CANCELLED as i32) { Ok(false) } else { Err(e.into()) };
            }
            let mut code = 1;
            WaitForSingleObject(info.hProcess, INFINITE);
            GetExitCodeProcess(info.hProcess, &mut code);
            CloseHandle(info.hProcess);
            anyhow::ensure!(code == 0, "can't change the task \"{TASK}\"");
        }
        Ok(true)
    }

    /// Make the task for this user, or remove it. Needs administrator rights.
    pub fn autostart_task(user: Option<&str>) -> anyhow::Result<()> {
        let out = if let Some(user) = user {
            let file = std::env::temp_dir().join(format!("ScreenshotTaker-task-{}.xml", std::process::id()));
            let xml = task_xml(user, &std::env::current_exe()?);
            std::fs::write(&file, xml.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>())?;
            let out = schtasks().args(["/create", "/f", "/tn", TASK, "/xml"]).arg(&file).output();
            let _ = std::fs::remove_file(&file);
            out?
        } else {
            schtasks().args(["/delete", "/f", "/tn", TASK]).output()?
        };
        anyhow::ensure!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr).trim());
        Ok(())
    }

    /// The defaults would end it after three days, not start it on battery and give it a low priority (7, 4 is normal).
    fn task_xml(user: &str, exe: &std::path::Path) -> String {
        // Tells schtasks that it is UTF-16
        const BOM: char = '\u{feff}';
        let escape = |s: String| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        let user = escape(user.into());
        let dir = escape(exe.parent().unwrap_or(exe).display().to_string());
        let exe = escape(exe.display().to_string());
        format!(
            r#"{BOM}<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>Launch Screenshot Taker elevated at user sign-in.</Description></RegistrationInfo>
  <Triggers><LogonTrigger><UserId>{user}</UserId></LogonTrigger></Triggers>
  <Principals><Principal id="Author">
    <UserId>{user}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>HighestAvailable</RunLevel>
  </Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>4</Priority>
  </Settings>
  <Actions Context="Author"><Exec><Command>{exe}</Command><WorkingDirectory>{dir}</WorkingDirectory></Exec></Actions>
</Task>
"#
        )
    }

    fn run_entry(key: &str, on: bool) -> anyhow::Result<()> {
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (key, name) = (wide(key), wide("ScreenshotTaker"));
        let result = if on {
            let command = wide(&format!("\"{}\"", std::env::current_exe()?.display()));
            unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ, command.as_ptr().cast(), command.len() as u32 * 2) }
        } else {
            unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) }
        };
        // 2: there is no entry to delete
        if result == 0 || (!on && result == 2) { Ok(()) } else { Err(std::io::Error::from_raw_os_error(result as i32).into()) }
    }

    #[cfg(test)]
    mod tests {
        use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegDeleteTreeW, RegGetValueW};

        #[test]
        fn task_runs_this_user_and_program() {
            let xml = super::task_xml("PC\\Tom & Co", std::path::Path::new("C:\\A & B\\ScreenshotTaker.exe"));
            assert!(xml.starts_with("\u{feff}<?xml"));
            assert_eq!(xml.matches("<UserId>PC\\Tom &amp; Co</UserId>").count(), 2);
            assert!(xml.contains("<Command>C:\\A &amp; B\\ScreenshotTaker.exe</Command><WorkingDirectory>C:\\A &amp; B</WorkingDirectory>"));
            assert!(xml.contains("<RunLevel>HighestAvailable</RunLevel>"));
        }

        #[test]
        fn autostart_writes_and_removes_its_entry() {
            let key = format!("Software\\ScreenshotTaker-test-{}", std::process::id());
            let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
            let read = || {
                let (mut text, mut size) = ([0u16; 1000], 2000u32);
                let r = unsafe {
                    RegGetValueW(HKEY_CURRENT_USER, wide(&key).as_ptr(), wide("ScreenshotTaker").as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), text.as_mut_ptr().cast(), &mut size)
                };
                (r == 0).then(|| String::from_utf16_lossy(&text[..size as usize / 2 - 1]))
            };
            super::run_entry(&key, true).unwrap();
            let on = read();
            super::run_entry(&key, false).unwrap();
            let off = read();
            let again = super::run_entry(&key, false);
            unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(&key).as_ptr()) };
            assert_eq!(on, Some(format!("\"{}\"", std::env::current_exe().unwrap().display())));
            assert_eq!(off, None);
            again.unwrap();
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    use std::process::{Command, Stdio};

    pub fn init() {}

    /// Not available on Wayland
    pub fn cursor() -> Option<(i32, i32)> {
        None
    }

    /// Windows can't be opened hidden on Wayland, so none of this is needed.
    #[derive(Clone, Copy)]
    pub struct Window;

    impl Window {
        pub fn new<T>(_: &T) -> Option<Window> {
            None
        }
    }

    pub fn cloak(_: Window) {}

    /// The desktop draws the title bars.
    pub fn color_frame(_: Window, _: [u8; 3], _: [u8; 3], _: [u8; 3]) {}

    pub fn uncloak(_: Window) {}

    /// KDE enlarges new windows while they appear. For the frozen picture of the screen that looks like a zoom.
    ///
    /// It doesn't do this to panels. This has to come after the window became fullscreen, panels can't, and before the first
    /// picture. Does nothing on other desktops.
    pub fn no_animation(cc: &eframe::CreationContext<'_>) {
        if let Err(e) = kde_panel(cc) {
            eprintln!("ScreenshotTaker: the capture screen may be animated: {e:#}");
        }
    }

    fn kde_panel(cc: &eframe::CreationContext<'_>) -> anyhow::Result<()> {
        use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
        use wayland_client::{Connection, Proxy, backend::{Backend, ObjectId}, globals::registry_queue_init, protocol::wl_surface::WlSurface};
        use wayland_protocols_plasma::plasma_shell::client::{org_kde_plasma_shell::OrgKdePlasmaShell, org_kde_plasma_surface::Role};

        let (RawDisplayHandle::Wayland(display), RawWindowHandle::Wayland(window)) = (cc.display_handle()?.as_raw(), cc.window_handle()?.as_raw())
        else {
            return Ok(()); // X11
        };
        // Both belong to the window, which lives longer than this function
        let connection = Connection::from_backend(unsafe { Backend::from_foreign_display(display.display.as_ptr().cast()) });
        let (globals, queue) = registry_queue_init::<Ignore>(&connection)?;
        let Ok(shell) = globals.bind::<OrgKdePlasmaShell, _, _>(&queue.handle(), 4..=4, ()) else { return Ok(()) };
        let surface = unsafe { ObjectId::from_ptr(WlSurface::interface(), window.surface.as_ptr().cast()) }?;
        let panel = shell.get_surface(&WlSurface::from_id(&connection, surface)?, &queue.handle(), ());
        panel.set_role(Role::Panel as u32);
        // For Esc and the other keys
        panel.set_panel_takes_focus(1);
        connection.flush()?;
        Ok(())
    }

    /// Nothing here sends events we need.
    struct Ignore;
    wayland_client::delegate_noop!(Ignore: ignore wayland_protocols_plasma::plasma_shell::client::org_kde_plasma_shell::OrgKdePlasmaShell);
    wayland_client::delegate_noop!(Ignore: ignore wayland_protocols_plasma::plasma_shell::client::org_kde_plasma_surface::OrgKdePlasmaSurface);
    impl wayland_client::Dispatch<wayland_client::protocol::wl_registry::WlRegistry, wayland_client::globals::GlobalListContents> for Ignore {
        fn event(
            _: &mut Self,
            _: &wayland_client::protocol::wl_registry::WlRegistry,
            _: wayland_client::protocol::wl_registry::Event,
            _: &wayland_client::globals::GlobalListContents,
            _: &wayland_client::Connection,
            _: &wayland_client::QueueHandle<Self>,
        ) {
        }
    }

    pub fn hide(_: Window) {}

    pub fn cover(_: Window, _: IRect) {}

    pub fn reveal(_: Window) {}

    pub fn wayland() -> bool {
        std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
    }

    /// Who listens to the hotkeys.
    #[derive(Clone, Copy, PartialEq)]
    pub enum HotkeysBy {
        /// KDE reads them from the .desktop file
        Kde,
        /// Other desktops with Wayland
        Portal,
        /// X11
        ScreenshotTaker,
    }

    pub fn hotkeys_by() -> HotkeysBy {
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        if desktop.split(':').any(|d| d == "KDE") {
            HotkeysBy::Kde
        } else if wayland() {
            HotkeysBy::Portal
        } else {
            HotkeysBy::ScreenshotTaker
        }
    }

    /// Tell the desktop who we are, so that it remembers what the user allowed.
    pub async fn register() {
        if let Ok(id) = APP_ID.try_into()
            && let Err(e) = ashpd::register_host_app(id).await
        {
            eprintln!("ScreenshotTaker: {e}");
        }
    }

    pub fn play(wav: &[u8]) {
        let path = std::env::temp_dir().join(format!("ScreenshotTaker-{}.wav", std::process::id()));
        if std::fs::write(&path, wav).is_ok() {
            for program in ["pw-play", "paplay", "aplay"] {
                if Command::new(program).arg(&path).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success()) {
                    break;
                }
            }
            let _ = std::fs::remove_file(&path);
        }
    }

    pub fn notify(text: &str) {
        use std::collections::HashMap;
        use zbus::wire::Variant;
        // The text can have markup, a file name must not be read as that
        let text = text.replace('&', "&amp;").replace('<', "&lt;");
        let r = zbus::block_on(async {
            let bus = zbus::Connection::session().await?;
            let path = "/org/freedesktop/Notifications";
            let none: Vec<&str> = Vec::new();
            let hints: HashMap<&str, Variant> = [("desktop-entry", Variant::from(APP_ID))].into();
            let args = ("Screenshot Taker", 0u32, ICON, "Screenshot Taker", text.as_str(), none, hints, -1i32);
            bus.call_method(Some("org.freedesktop.Notifications"), path, Some("org.freedesktop.Notifications"), "Notify", &args).await
        });
        if let Err(e) = r {
            eprintln!("ScreenshotTaker: no notification: {e}");
        }
    }

    pub fn error_box(text: &str) {
        let title = "Screenshot Taker";
        let programs: [(&str, &[&str]); 3] = [
            ("kdialog", &["--title", title, "--error", text]),
            ("zenity", &["--error", "--no-markup", "--title", title, "--text", text]),
            ("notify-send", &[title, text]),
        ];
        for (program, args) in programs {
            if Command::new(program).args(args).stderr(Stdio::null()).status().is_ok_and(|s| s.success()) {
                return;
            }
        }
    }

    pub fn autostart_entry(on: bool, asked: bool) -> anyhow::Result<()> {
        let dirs = directories::BaseDirs::new().ok_or_else(|| anyhow::anyhow!("no home folder"))?;
        autostart_file(&dirs.config_dir().join("autostart"), on, asked)
    }

    fn autostart_file(dir: &std::path::Path, on: bool, asked: bool) -> anyhow::Result<()> {
        let path = dir.join(format!("{APP_ID}.desktop"));
        if !on {
            return match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
                _ => Ok(()),
            };
        }
        // The desktop writes this when the user turns it off there
        let old = std::fs::read_to_string(&path).unwrap_or_default();
        if !asked && old.lines().any(|l| l.trim().eq_ignore_ascii_case("Hidden=true")) {
            return Ok(());
        }
        let exe = std::env::current_exe()?.display().to_string();
        // Two rules at once: for quoted text in Exec, and for text in the file
        let mut quoted = String::new();
        for c in exe.chars() {
            match c {
                '\\' => quoted += "\\\\\\\\",
                '"' | '`' | '$' => quoted.extend(["\\\\", &c.to_string()]),
                '%' => quoted += "%%",
                _ => quoted.push(c),
            }
        }
        // With TryExec nothing happens when ScreenshotTaker was uninstalled
        let text = format!(
            "[Desktop Entry]\nType=Application\nName=Screenshot Taker\nComment=Screenshot tool\nTryExec={}\nExec=\"{quoted}\"\nIcon={ICON}\nTerminal=false\n",
            exe.replace('\\', "\\\\")
        );
        if old != text {
            std::fs::create_dir_all(dir)?;
            std::fs::write(path, text)?;
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::autostart_file;

        #[test]
        fn autostart_respects_the_desktop() {
            let dir = std::env::temp_dir().join(format!("ScreenshotTaker-autostart-{}", std::process::id()));
            let path = dir.join("local.ScreenshotTaker.desktop");
            autostart_file(&dir, true, false).unwrap();
            let text = std::fs::read_to_string(&path).unwrap();
            assert!(text.contains(&format!("\nExec=\"{}\"\n", std::env::current_exe().unwrap().display())), "{text}");
            // Turned off in the desktop
            std::fs::write(&path, format!("{text}Hidden=true\n")).unwrap();
            autostart_file(&dir, true, false).unwrap();
            assert!(std::fs::read_to_string(&path).unwrap().contains("Hidden"));
            // Turned on in the settings of ScreenshotTaker
            autostart_file(&dir, true, true).unwrap();
            assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
            autostart_file(&dir, false, false).unwrap();
            autostart_file(&dir, false, false).unwrap();
            assert!(!path.exists());
            std::fs::remove_dir(&dir).unwrap();
        }
    }
}

pub use imp::*;

/// Start ScreenshotTaker with the desktop, or not. `asked`: the user just changed it in the settings.
pub fn autostart(on: bool, asked: bool) -> anyhow::Result<()> {
    use anyhow::Context;
    // With other settings than usual it is a test
    if std::env::var_os("SCREENSHOTTAKER_CONFIG_DIR").is_some() {
        return Ok(());
    }
    autostart_entry(on, asked).context("can't change the start at logon")
}

pub fn autostart_or_log(on: bool) {
    if let Err(e) = autostart(on, false) {
        eprintln!("ScreenshotTaker: {e:#}");
    }
}

/// The name of the .desktop file on Linux, which gives the windows their icon.
pub const APP_ID: &str = "local.ScreenshotTaker";

/// The name of the icon file on Linux, also in the .desktop file and Cargo.toml. KDE keeps showing the old picture from its
/// cache when only the file changes, so a new drawing needs a new name.
#[cfg(not(windows))]
pub const ICON: &str = "local.ScreenshotTaker.camera";
