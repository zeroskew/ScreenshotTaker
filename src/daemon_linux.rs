//! Linux: the icon in the tray and the hotkeys. Each capture runs as its own process.

use crate::{
    config::Config,
    hotkeys::{Command, MENU, REGION, parse_hotkeys, portal_name},
    platform::{APP_ID, HotkeysBy, hotkeys_by},
};
use anyhow::{Context, Result, bail};
use ksni::blocking::TrayMethods;
use std::sync::mpsc::{Sender, channel};

enum Event {
    Run(Command),
    /// The settings window was closed
    Settings,
    /// The update window installed a new version
    Restart,
    Quit,
}

struct Tray(Sender<Event>);

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        APP_ID.into()
    }

    fn title(&self) -> String {
        "Screenshot Taker".into()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        let i = crate::icon(32);
        let data = i.rgba.chunks_exact(4).flat_map(|p| [p[3], p[0], p[1], p[2]]).collect();
        vec![ksni::Icon { width: i.width as i32, height: i.height as i32, data }]
    }

    fn activate(&mut self, _: i32, _: i32, _: Option<String>) {
        let _ = self.0.send(Event::Run(REGION));
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::{MenuItem, StandardItem};
        let item = |label: &str, e: fn(Command) -> Event, c: Command| {
            StandardItem {
                label: label.into(),
                activate: Box::new(move |t: &mut Tray, _| {
                    let _ = t.0.send(e(c));
                }),
                ..Default::default()
            }
            .into()
        };
        let mut out: Vec<_> =
            MENU.iter().map(|(label, c)| if label.is_empty() { MenuItem::Separator } else { item(label, Event::Run, c) }).collect();
        out.push(MenuItem::Separator);
        out.push(item("Exit", |_| Event::Quit, &[]));
        out
    }
}

/// Wayland: the desktop asks the user once, and remembers the hotkeys.
fn portal(cfg: Config, events: Sender<Event>) -> Result<()> {
    use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
    use futures_util::StreamExt;
    zbus::block_on(async {
        crate::platform::register().await;
        let shortcuts = GlobalShortcuts::new().await?;
        let session = shortcuts.create_session(Default::default()).await?;
        let keys = parse_hotkeys(&cfg)?;
        let list: Vec<NewShortcut> = MENU
            .iter()
            .take_while(|m| !m.0.is_empty())
            .map(|(label, c)| {
                let key = keys.iter().find(|k| k.1 == *c).and_then(|k| portal_name(&k.0));
                NewShortcut::new(c[0], *label).preferred_trigger(key.as_deref())
            })
            .collect();
        let mut pressed = std::pin::pin!(shortcuts.receive_activated().await?);
        shortcuts.bind_shortcuts(&session, &list, None, Default::default()).await?.response()?;
        while let Some(e) = pressed.next().await {
            if let Some((_, c)) = MENU.iter().find(|(_, c)| c.first() == Some(&e.shortcut_id())) {
                let _ = events.send(Event::Run(c));
            }
        }
        Ok(())
    })
}

/// X11: ScreenshotTaker takes the keys itself.
struct X11Keys {
    manager: global_hotkey::GlobalHotKeyManager,
    active: Vec<(global_hotkey::hotkey::HotKey, Command)>,
}

impl X11Keys {
    fn load(&mut self) -> Result<()> {
        for (k, _) in self.active.drain(..) {
            let _ = self.manager.unregister(k);
        }
        let mut taken = Vec::new();
        for (key, command) in parse_hotkeys(&Config::load())? {
            match self.manager.register(key) {
                Ok(()) => self.active.push((key, command)),
                Err(_) => taken.push(key.to_string()),
            }
        }
        if !taken.is_empty() {
            bail!("Used by another program: {}", taken.join(", "));
        }
        Ok(())
    }
}

pub fn run() -> Result<()> {
    let Some(_lock) = crate::config::lock("running")? else { bail!("Screenshot Taker is already running, see its icon in the tray.") };
    let warn = |e: anyhow::Error| {
        eprintln!("ScreenshotTaker: {e:#}");
        std::thread::spawn(move || crate::platform::error_box(&format!("The hotkeys don't work.\n{e:#}")));
    };
    crate::platform::autostart_or_log(Config::load().autostart);
    let (send, events) = channel();
    let _tray = Tray(send.clone()).assume_sni_available(true).spawn().context("can't add the icon to the tray")?;

    crate::update::clean();
    crate::update::watch(|version| {
        let what = if crate::update::can_install() { "is downloaded. To install it, choose" } else { "is available, see" };
        crate::platform::notify(&format!("Version {version} {what} \"Check for updates\" in the menu of the icon."));
    });

    let mut x11 = None;
    match hotkeys_by() {
        // They are in the .desktop file and work without this process
        HotkeysBy::Kde => {}
        HotkeysBy::Portal => {
            let send = send.clone();
            std::thread::spawn(move || {
                if let Err(e) = portal(Config::load(), send) {
                    warn(e.context("Set one in the settings of the desktop, with the command \"ScreenshotTaker region\""));
                }
            });
        }
        HotkeysBy::ScreenshotTaker => {
            let mut keys = X11Keys { manager: global_hotkey::GlobalHotKeyManager::new()?, active: Vec::new() };
            if let Err(e) = keys.load() {
                warn(e);
            }
            x11 = Some(keys);
        }
    }
    let pressed = global_hotkey::GlobalHotKeyEvent::receiver();

    let mut settings = false;
    loop {
        // Only X11 has a second source of events
        let event = if let Some(keys) = &x11 {
            while let Ok(e) = pressed.try_recv() {
                if e.state == global_hotkey::HotKeyState::Pressed
                    && let Some((_, c)) = keys.active.iter().find(|(k, _)| k.id() == e.id)
                {
                    let _ = send.send(Event::Run(c));
                }
            }
            match events.recv_timeout(std::time::Duration::from_millis(30)) {
                Ok(e) => e,
                Err(_) => continue,
            }
        } else {
            events.recv()?
        };
        match event {
            Event::Quit => return Ok(()),
            Event::Restart => crate::platform::error_box(&format!("{:#}", crate::update::restart())),
            Event::Settings => {
                settings = false;
                if let Some(Err(e)) = x11.as_mut().map(X11Keys::load) {
                    warn(e);
                }
            }
            Event::Run(command) => {
                let is_settings = command == ["settings"];
                if is_settings && settings {
                    continue;
                }
                match crate::spawn(command) {
                    Ok(mut child) => {
                        settings |= is_settings;
                        let send = send.clone();
                        // Without this ended processes stay in the list of the system
                        std::thread::spawn(move || {
                            let end = child.wait();
                            if command == ["update"] && end.is_ok_and(|s| s.code() == Some(crate::update::RESTART)) {
                                let _ = send.send(Event::Restart);
                            }
                            if is_settings {
                                let _ = send.send(Event::Settings);
                            }
                        });
                    }
                    Err(e) => crate::platform::error_box(&format!("{e:#}")),
                }
            }
        }
    }
}
