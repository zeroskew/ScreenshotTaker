//! Settings (config.toml) and the state remembered between captures (state.toml).

use crate::doc::{IRect, Style, Tool};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{collections::BTreeMap, fs, path::PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Destination {
    /// Ask after each capture
    Picker,
    Editor,
    Save,
    SaveAs,
    Clipboard,
}

/// Where the capture screen shows the size of the selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Dimensions {
    None,
    Center,
    /// The width at the top, the height at the left
    Sides,
}

/// The colors of the windows, see theme.rs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    /// Like the desktop, where it tells its colors
    #[cfg_attr(target_os = "linux", default)]
    System,
    #[cfg_attr(not(target_os = "linux"), default)]
    Dark,
    Light,
    Ocean,
    Forest,
    Violet,
    Ember,
    Teal,
    Berry,
    Olive,
    Coffee,
    Neon,
    Sand,
    Mint,
    Sky,
    Lavender,
    Blossom,
    Black,
    Midnight,
    Abyss,
    Pine,
    Eclipse,
    Crimson,
    Plum,
    Moss,
    Espresso,
    Amber,
    Lagoon,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub theme: Theme,
    pub hotkey_region: String,
    pub hotkey_window: String,
    pub hotkey_fullscreen: String,
    pub hotkey_last_region: String,
    pub destination: Destination,
    /// In addition to the destination
    pub also_copy: bool,
    pub output_dir: PathBuf,
    /// Without extension. strftime fields like %Y and %H, and {title}
    pub filename: String,
    /// png, jpg, bmp, webp, gif or tiff
    pub format: String,
    pub jpeg_quality: u8,
    pub copy_path_after_save: bool,
    pub show_magnifier: bool,
    /// Red, green, blue
    pub selection_color: [u8; 3],
    pub dimensions: Dimensions,
    pub capture_mouse: bool,
    pub sound: bool,
    pub notifications: bool,
    /// Wait before each capture, to open a menu first
    pub delay_ms: u64,
    /// Start with the desktop
    pub autostart: bool,
    /// Look for new versions
    pub auto_update: bool,
}

impl Default for Config {
    fn default() -> Self {
        let pictures = directories::UserDirs::new()
            .and_then(|d| d.picture_dir().map(PathBuf::from).or_else(|| Some(d.home_dir().into())))
            .unwrap_or_default();
        Self {
            theme: Theme::default(),
            hotkey_region: "Ctrl+PrintScreen".into(),
            hotkey_window: String::new(),
            hotkey_fullscreen: String::new(),
            hotkey_last_region: String::new(),
            destination: Destination::Editor,
            also_copy: true,
            output_dir: pictures.join("Screenshots"),
            filename: "%Y-%m-%d %H_%M_%S-{title}".into(),
            format: "png".into(),
            jpeg_quality: 80,
            copy_path_after_save: false,
            show_magnifier: true,
            selection_color: [0, 153, 51],
            dimensions: Dimensions::Center,
            capture_mouse: false,
            sound: false,
            notifications: true,
            delay_ms: 0,
            autostart: true,
            auto_update: true,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// In screen coordinates
    pub last_region: Option<IRect>,
    /// The style used last with each tool
    pub styles: BTreeMap<String, Style>,
}

impl State {
    pub fn style(&self, tool: Tool) -> Style {
        self.styles.get(&format!("{tool:?}")).copied().unwrap_or_else(|| Style::for_tool(tool))
    }
    pub fn set_style(&mut self, tool: Tool, style: Style) {
        self.styles.insert(format!("{tool:?}"), style);
    }
}

pub fn dir() -> Result<PathBuf> {
    if let Some(d) = std::env::var_os("SCREENSHOTTAKER_CONFIG_DIR") {
        return Ok(d.into());
    }
    Ok(directories::ProjectDirs::from("", "", "ScreenshotTaker").context("no home folder")?.config_dir().into())
}

/// None when another process has the lock. It's released when the process ends, however that happens.
pub fn lock(name: &str) -> Result<Option<fs::File>> {
    let dir = dir()?;
    fs::create_dir_all(&dir)?;
    let f = fs::File::create(dir.join(format!("{name}.lock")))?;
    match f.try_lock() {
        Ok(()) => Ok(Some(f)),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(e)) => Err(e.into()),
    }
}

fn load<T: Default + DeserializeOwned>(name: &str) -> T {
    let read = || -> Result<T> {
        let path = dir()?.join(name);
        if !path.exists() {
            return Ok(T::default());
        }
        toml::from_str(&fs::read_to_string(&path)?).with_context(|| format!("{} is not valid", path.display()))
    };
    read().unwrap_or_else(|e| {
        eprintln!("ScreenshotTaker: {e:#}, using the defaults");
        T::default()
    })
}

fn save<T: Serialize>(name: &str, value: &T) -> Result<()> {
    let dir = dir()?;
    fs::create_dir_all(&dir)?;
    // Write aside, so a crash doesn't leave half a file
    let tmp = dir.join(format!("{name}.{}.tmp", std::process::id()));
    fs::write(&tmp, toml::to_string_pretty(value)?)?;
    fs::rename(&tmp, dir.join(name))?;
    Ok(())
}

impl Config {
    pub fn load() -> Self {
        load("config.toml")
    }
    pub fn save(&self) -> Result<()> {
        save("config.toml", self)
    }
}

impl State {
    pub fn load() -> Self {
        load("state.toml")
    }
    /// Change the stored state. Other ScreenshotTaker windows can be open, so this reads it again first.
    pub fn update(change: impl FnOnce(&mut State)) {
        let mut s = State::load();
        change(&mut s);
        if let Err(e) = save("state.toml", &s) {
            eprintln!("ScreenshotTaker: can't save the state: {e:#}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_a_round_trip() {
        let c = Config { destination: Destination::SaveAs, delay_ms: 5, selection_color: [1, 2, 3], dimensions: Dimensions::Sides, theme: Theme::Ocean, ..Default::default() };
        assert_eq!(toml::from_str::<Config>(&toml::to_string_pretty(&c).unwrap()).unwrap(), c);
        let mut s = State { last_region: Some(IRect::new(-5, 0, 10, 20)), ..Default::default() };
        s.set_style(Tool::Arrow, Style { thickness: 7.0, ..Default::default() });
        let back: State = toml::from_str(&toml::to_string_pretty(&s).unwrap()).unwrap();
        assert_eq!(back, s);
        assert_eq!(back.style(Tool::Arrow).thickness, 7.0);
    }

    #[test]
    fn old_files_get_defaults_for_new_settings() {
        let c: Config = toml::from_str("format = \"jpg\"").unwrap();
        assert_eq!(c, Config { format: "jpg".into(), ..Default::default() });
    }
}
