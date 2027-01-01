//! Windows: the icon next to the clock and the hotkeys. Each capture runs as its own process, so this one stays
//! small and can't be blocked by an open editor.

use crate::{
    config::Config,
    hotkeys::{Command, FULL, LAST, MENU, PICK_WINDOW, REGION, UPDATE, WINDOW, parse_hotkeys},
    spawn, update,
};
use anyhow::{Context, Result, bail};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    ASFW_ANY, AllowSetForegroundWindow,     DispatchMessageW, GetMessageW, KillTimer, MSG, PostThreadMessageW, SetTimer, TranslateMessage, WM_APP,
};

struct Hotkeys {
    manager: GlobalHotKeyManager,
    active: Vec<(HotKey, Command)>,
}

impl Hotkeys {
    /// Returns the problems to tell the user.
    fn load(&mut self, cfg: &Config) -> Vec<String> {
        for (k, _) in self.active.drain(..) {
            let _ = self.manager.unregister(k);
        }
        let keys = match parse_hotkeys(cfg) {
            Ok(k) => k,
            Err(e) => return vec![format!("{e:#}")],
        };
        let mut taken = Vec::new();
        for (key, command) in keys {
            match self.manager.register(key) {
                Ok(()) => self.active.push((key, command)),
                Err(_) => taken.push(format!("{key} is used by another program")),
            }
        }
        taken
    }
}

/// A process which has its window ready and waits for a command.
struct Standby {
    child: Option<Child>,
    /// When to start the next one: later, to not slow down the capture which just began
    next: Instant,
    /// The window of the icon, it shows the notifications
    tray: isize,
}

impl Standby {
    fn start(&mut self) -> Result<()> {
        let exe = std::env::current_exe()?;
        self.child = Some(std::process::Command::new(exe).arg("standby").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().context("can't start Screenshot Taker")?);
        Ok(())
    }

    fn capture(&mut self, command: &str) -> Result<()> {
        // It could have been ended from outside
        if !self.child.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None))) {
            self.start()?;
        }
        self.next = Instant::now() + Duration::from_millis(1500);
        let mut child = self.child.take().context("can't start Screenshot Taker")?;
        if let Some(out) = child.stdout.take() {
            let tray = self.tray;
            std::thread::spawn(move || {
                for line in BufReader::new(out).lines().map_while(Result::ok) {
                    crate::platform::balloon(tray, &line);
                }
            });
        }
        // Not ready yet is fine too, it reads the command later
        let mut pipe = child.stdin.take().context("can't start Screenshot Taker")?;
        writeln!(pipe, "{command}").context("can't start the capture")
    }
}

pub fn run() -> Result<()> {
    // The icon, the hotkeys and the lock are free again after `icon`
    if icon()? {
        spawn(&[])?;
    }
    Ok(())
}

/// Returns true to start again, after an update.
fn icon() -> Result<bool> {
    let Some(_lock) = crate::config::lock("running")? else { bail!("Screenshot Taker is already running, see the icon next to the clock.") };

    crate::platform::autostart_or_log(Config::load().autostart);

    let menu = Menu::new();
    let mut items: Vec<(MenuItem, Command)> = Vec::new();
    for (label, command) in MENU {
        if label.is_empty() {
            menu.append(&PredefinedMenuItem::separator())?;
        } else {
            let item = MenuItem::new(label, true, None);
            menu.append(&item)?;
            items.push((item, command));
        }
    }
    let quit = MenuItem::new("Exit", true, None);
    menu.append(&PredefinedMenuItem::separator())?;
    menu.append(&quit)?;

    let icon = crate::icon(32);
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_icon(Icon::from_rgba(icon.rgba, icon.width, icon.height)?)
        .build()
        .context("can't add the icon next to the clock")?;

    // The menu runs its own message loop. These wake ours up after it
    let thread = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
    let wake = move || unsafe {
        PostThreadMessageW(thread, WM_APP, 0, 0);
    };
    let (send, events) = std::sync::mpsc::channel::<Event>();
    let s = send.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
        let _ = s.send(Event::Menu(e));
        wake();
    })));
    let found = send.clone();
    let s = send.clone();
    GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
        let _ = s.send(Event::Key(e));
        wake();
    }));
    TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
        let _ = send.send(Event::Tray(e));
        wake();
    }));

    let mut hotkeys = Hotkeys { manager: GlobalHotKeyManager::new()?, active: Vec::new() };
    let tell = |problems: Vec<String>| {
        let text = if problems.is_empty() { "Screenshot Taker".to_string() } else { format!("Screenshot Taker: {}", problems.join(", ")) };
        // Windows cuts the text off at 127 characters
        let _ = tray.set_tooltip(Some(text.chars().take(127).collect::<String>()));
        problems
    };
    let problems = tell(hotkeys.load(&Config::load()));
    if !problems.is_empty() {
        let text = format!(
            "Some hotkeys don't work:\n\n{}\n\nClose the other program, or choose other hotkeys in the settings. For PrintScreen also check Windows Settings > Accessibility > Keyboard > \"Use the Print screen key to open screen capture\".",
            problems.join("\n")
        );
        // On a thread, the icon should work meanwhile
        std::thread::spawn(move || crate::platform::error_box(&text));
    }

    update::clean();
    update::watch(move |version| {
        let _ = found.send(Event::Update(version));
        wake();
    });
    let update_item = items.iter().find(|i| i.1 == UPDATE).map(|i| i.0.clone()).context("no menu item for updates")?;
    // A downloaded update, the menu item installs it
    let look = || {
        let new = update::downloaded();
        update_item.set_text(new.as_ref().map_or("Check for updates…".into(), |(version, _)| format!("Restart to update to {version}")));
        new
    };
    let mut ready = look();
    let mut updater: Option<Child> = None;

    let mut settings: Option<Child> = None;
    let mut standby = Standby { child: None, next: Instant::now(), tray: tray.window_handle() as isize };
    let _ = standby.start();
    let mut timer = 0;
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    while unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        while let Ok(e) = events.try_recv() {
            let command = match e {
                Event::Menu(e) if e.id == *quit.id() => {
                    if let Some((_, file)) = &ready
                        && let Err(e) = update::install(file)
                    {
                        eprintln!("ScreenshotTaker: {e:#}");
                    }
                    return Ok(false);
                }
                Event::Update(version) => {
                    ready = look();
                    let text = format!("Version {version} is downloaded. To install it, choose \"Restart to update\" in the menu of this icon.");
                    crate::platform::balloon(standby.tray, &text);
                    None
                }
                Event::Menu(e) => items.iter().find(|(i, _)| *i.id() == e.id).map(|i| i.1),
                Event::Key(e) if e.state == HotKeyState::Pressed => hotkeys.active.iter().find(|(k, _)| k.id() == e.id).map(|k| k.1),
                Event::Tray(TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }) => Some(REGION),
                _ => None,
            };
            let Some(command) = command else { continue };
            let is_settings = command == ["settings"];
            if is_settings && settings.is_some() || command == UPDATE && updater.is_some() {
                continue;
            }
            if command == UPDATE && let Some((_, file)) = &ready {
                match update::install(file) {
                    Ok(()) => return Ok(true),
                    Err(e) => crate::platform::error_box(&format!("{e:#}")),
                }
                continue;
            }
            // The hotkey or click lets this process take the keyboard focus, pass that on to the new window
            unsafe { AllowSetForegroundWindow(ASFW_ANY) };
            let result = if [REGION, LAST, WINDOW, PICK_WINDOW, FULL].contains(&command) {
                standby.capture(command[0])
            } else {
                spawn(command).map(|c| {
                    if is_settings {
                        settings = Some(c);
                    } else if command == UPDATE {
                        updater = Some(c);
                    }
                })
            };
            if let Err(e) = result {
                crate::platform::error_box(&format!("{e:#}"));
            }
        }
        // Use changed hotkeys as soon as the settings window is closed
        let busy = settings.is_some() || updater.is_some() || standby.child.is_none();
        if busy && timer == 0 {
            timer = unsafe { SetTimer(std::ptr::null_mut(), 0, 500, None) };
        }
        if settings.as_mut().is_some_and(|c| !matches!(c.try_wait(), Ok(None))) {
            settings = None;
            tell(hotkeys.load(&Config::load()));
        }
        if let Some(end) = updater.as_mut().and_then(|c| c.try_wait().transpose()) {
            updater = None;
            if end.is_ok_and(|s| s.code() == Some(update::RESTART)) {
                return Ok(true);
            }
            ready = look();
        }
        if standby.child.is_none() && Instant::now() >= standby.next && standby.start().is_err() {
            standby.next = Instant::now() + Duration::from_secs(10);
        }
        if timer != 0 && settings.is_none() && updater.is_none() && standby.child.is_some() {
            unsafe { KillTimer(std::ptr::null_mut(), timer) };
            timer = 0;
        }
    }
    Ok(false)
}

enum Event {
    /// A new version is downloaded
    Update(String),
    Menu(MenuEvent),
    Key(GlobalHotKeyEvent),
    Tray(TrayIconEvent),
}
