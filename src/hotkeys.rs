//! The commands of the tray menu and their hotkeys.

use crate::config::Config;
use anyhow::{Result, anyhow, bail};
use global_hotkey::hotkey::HotKey;

pub type Command = &'static [&'static str];

pub const REGION: Command = &["region"];
pub const LAST: Command = &["last"];
pub const WINDOW: Command = &["window"];
pub const PICK_WINDOW: Command = &["pick-window"];
pub const FULL: Command = &["full"];
pub const UPDATE: Command = &["update"];

pub fn parse_hotkeys(cfg: &Config) -> Result<Vec<(HotKey, Command)>> {
    let mut out: Vec<(HotKey, Command)> = Vec::new();
    for (text, command) in [
        (&cfg.hotkey_region, REGION),
        (&cfg.hotkey_window, WINDOW),
        (&cfg.hotkey_fullscreen, FULL),
        (&cfg.hotkey_last_region, LAST),
    ] {
        if text.trim().is_empty() {
            continue;
        }
        let key: HotKey = text.trim().parse().map_err(|_| anyhow!("The hotkey \"{text}\" is not valid"))?;
        if out.iter().any(|(k, _)| k.id() == key.id()) {
            bail!("The hotkey {text} is used twice");
        }
        out.push((key, command));
    }
    Ok(out)
}

/// An empty label is a line between the items.
pub const MENU: [(&str, Command); 10] = [
    ("Capture region", REGION),
    ("Capture last region", LAST),
    ("Capture window…", PICK_WINDOW),
    ("Capture full screen", FULL),
    ("", &[]),
    ("Open image from clipboard", &["clipboard"]),
    ("Open image…", &["open"]),
    ("", &[]),
    ("Settings…", &["settings"]),
    ("Check for updates…", UPDATE),
];

/// How the desktops write it: https://specifications.freedesktop.org/shortcuts-spec
#[cfg(target_os = "linux")]
pub fn portal_name(key: &HotKey) -> Option<String> {
    use global_hotkey::hotkey::Modifiers;
    let code = key.key.to_string();
    let name = match code.as_str() {
        "PrintScreen" => "Print".to_string(),
        "Space" => "space".into(),
        "Enter" => "Return".into(),
        c if c.starts_with("Key") => c[3..].to_lowercase(),
        c if c.starts_with("Digit") => c[5..].into(),
        c @ ("Insert" | "Delete" | "Home" | "End" | "Pause" | "Escape" | "Tab") => c.into(),
        c if c.starts_with('F') && c[1..].parse::<u8>().is_ok() => c.into(),
        // The user picks a key in the settings of the desktop
        _ => return None,
    };
    let mut out = String::new();
    for (m, text) in [(Modifiers::CONTROL, "CTRL+"), (Modifiers::ALT, "ALT+"), (Modifiers::SHIFT, "SHIFT+"), (Modifiers::META, "LOGO+")] {
        if key.mods.contains(m) {
            out += text;
        }
    }
    Some(out + &name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_region_has_a_hotkey_by_default() {
        let keys = parse_hotkeys(&Config::default()).unwrap();
        assert_eq!(keys.iter().map(|k| k.1).collect::<Vec<_>>(), [REGION]);
    }

    #[test]
    fn hotkeys_can_be_off_but_not_double() {
        let mut c = Config { hotkey_window: "Alt+PrintScreen".into(), hotkey_last_region: "Shift+PrintScreen".into(), ..Default::default() };
        assert_eq!(parse_hotkeys(&c).unwrap().len(), 3);
        c.hotkey_region = "Alt+PrintScreen".into();
        assert!(parse_hotkeys(&c).is_err());
        c.hotkey_region.clear();
        assert_eq!(parse_hotkeys(&c).unwrap().len(), 2);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn names_for_the_desktop() {
        let name = |s: &str| portal_name(&s.parse().unwrap());
        assert_eq!(name("Ctrl+PrintScreen").as_deref(), Some("CTRL+Print"));
        assert_eq!(name("Ctrl+Alt+Shift+F9").as_deref(), Some("CTRL+ALT+SHIFT+F9"));
        assert_eq!(name("Super+S").as_deref(), Some("LOGO+s"));
    }
}
