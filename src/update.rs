//! Updates from the releases on GitHub.
//!
//! Windows: the new exe is downloaded into the cache folder. It replaces the running one when the user restarts or exits
//! ScreenshotTaker. What is in that folder is all there is to know: the icon and the update window both just look there.
//!
//! Linux: ScreenshotTaker is a package, only the user can install a new one. So this only tells about it.

use crate::config::Config;
use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::{fs, path::{Path, PathBuf}, time::Duration};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
#[cfg(target_os = "linux")]
pub const PAGE: &str = "https://github.com/zeroskew/ScreenshotTaker/releases/latest";
const API: &str = "https://api.github.com/repos/zeroskew/ScreenshotTaker/releases/latest";
/// The file of a release for Windows, see scripts/Build, Commit and Publish.ps1
const ASSET: &str = "ScreenshotTaker.exe";

/// Major, minor, patch
type Version = [u32; 3];

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    browser_download_url: String,
}

fn parse(version: &str) -> Option<Version> {
    let parts: Vec<u32> = version.split('.').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    parts.try_into().ok()
}

fn text([a, b, c]: Version) -> String {
    format!("{a}.{b}.{c}")
}

/// The version of the release when it is newer than `current`.
fn newer(release: &Release, current: &str) -> Result<Option<Version>> {
    let tag = &release.tag_name;
    let new = parse(tag.strip_prefix('v').unwrap_or(tag)).with_context(|| format!("the release has a strange version: {tag}"))?;
    Ok((Some(new) > parse(current)).then_some(new))
}

/// Ask GitHub for a newer version, on Windows also download it. `progress` gets the bytes so far and the size.
pub fn check(progress: &mut dyn FnMut(u64, u64)) -> Result<Option<String>> {
    let release: Release = serde_json::from_slice(&crate::http::get(API, &mut |_| {})?).context("can't read the answer of GitHub")?;
    let Some(new) = newer(&release, VERSION)? else { return Ok(None) };
    if cfg!(windows) {
        let asset = release.assets.iter().find(|a| a.name == ASSET).with_context(|| format!("version {} has no {ASSET}", text(new)))?;
        download(asset, &dir()?.join(file_name(new)), progress)?;
    }
    Ok(Some(text(new)))
}

fn download(asset: &Asset, to: &Path, progress: &mut dyn FnMut(u64, u64)) -> Result<()> {
    if fs::metadata(to).is_ok_and(|m| m.len() == asset.size) {
        return Ok(());
    }
    progress(0, asset.size);
    let data = crate::http::get(&asset.browser_download_url, &mut |done| progress(done, asset.size)).context("the download failed")?;
    if data.len() as u64 != asset.size || !data.starts_with(b"MZ") {
        bail!("the download is damaged");
    }
    fs::create_dir_all(to.parent().context("no folder")?)?;
    // Write aside, only whole files get the real name
    let part = to.with_extension(format!("{}.part", std::process::id()));
    fs::write(&part, data)?;
    fs::rename(&part, to)?;
    Ok(())
}

fn dir() -> Result<PathBuf> {
    // With other settings than usual it is a test
    if std::env::var_os("SCREENSHOTTAKER_CONFIG_DIR").is_some() {
        return Ok(crate::config::dir()?.join("update"));
    }
    Ok(directories::ProjectDirs::from("", "", "ScreenshotTaker").context("no home folder")?.cache_dir().join("update"))
}

fn file_name(v: Version) -> String {
    format!("ScreenshotTaker-{}.exe", text(v))
}

/// Look for updates in the background: soon after the start, then twice a day. `found` is called once per version.
pub fn watch(found: impl Fn(String) + Send + 'static) {
    // A build from the source code shouldn't replace itself
    if std::env::current_exe().is_ok_and(|p| p.components().any(|c| c.as_os_str() == "target")) {
        return;
    }
    std::thread::spawn(move || {
        let hours = |h: u64| Duration::from_secs(h * 3600);
        let mut wait = Duration::from_secs(60);
        let mut last = None;
        loop {
            std::thread::sleep(wait);
            // Sooner again when it is turned off or there is no network
            wait = hours(1);
            if !Config::load().auto_update {
                continue;
            }
            match check(&mut |_, _| {}) {
                Ok(new) => {
                    wait = hours(12);
                    if new.is_some() && new != last {
                        last = new.clone();
                        new.into_iter().for_each(&found);
                    }
                }
                Err(e) => eprintln!("ScreenshotTaker: can't look for updates: {e:#}"),
            }
        }
    });
}

#[cfg(windows)]
pub use install::*;

#[cfg(windows)]
mod install {
    use super::*;

    /// The update window ends with this when it installed the update: the icon should restart.
    pub const RESTART: i32 = 10;

    /// The newest update waiting to be installed: version and file.
    pub fn downloaded() -> Option<(String, PathBuf)> {
        newest(&dir().ok()?, VERSION)
    }

    fn version_of(file: &Path) -> Option<Version> {
        parse(file.file_name()?.to_str()?.strip_prefix("ScreenshotTaker-")?.strip_suffix(".exe")?)
    }

    pub(super) fn newest(dir: &Path, current: &str) -> Option<(String, PathBuf)> {
        let files = fs::read_dir(dir).ok()?.flatten().map(|e| e.path());
        let (v, path) = files.filter_map(|p| Some((version_of(&p)?, p))).max()?;
        (Some(v) > parse(current)).then(|| (text(v), path))
    }

    /// Put the update in the place of this program. It keeps running, and so do open editors.
    pub fn install(new: &Path) -> Result<()> {
        replace(new, &std::env::current_exe()?).context("can't install the update")
    }

    fn beside(exe: &Path, end: &str) -> PathBuf {
        let mut name = exe.as_os_str().to_owned();
        name.push(end);
        name.into()
    }

    pub(super) fn replace(new: &Path, exe: &Path) -> Result<()> {
        let aside = beside(exe, ".new");
        fs::copy(new, &aside)?;
        // Windows doesn't let us overwrite a running program, but rename it
        let old = beside(exe, &format!(".old-{}", std::process::id()));
        if let Err(e) = fs::rename(exe, &old) {
            let _ = fs::remove_file(&aside);
            return Err(e.into());
        }
        if let Err(e) = fs::rename(&aside, exe) {
            fs::rename(&old, exe)?;
            let _ = fs::remove_file(&aside);
            return Err(e.into());
        }
        let _ = fs::remove_file(new);
        Ok(())
    }

    /// Delete what earlier updates left. An old program with an open editor stays until the next time.
    pub fn clean() {
        std::thread::spawn(|| {
            // The program before the update may still be ending
            std::thread::sleep(Duration::from_secs(5));
            if let Ok(exe) = std::env::current_exe() {
                remove_old(&exe);
            }
            if let Ok(dir) = dir() {
                remove_downloads(&dir, VERSION);
            }
        });
    }

    pub(super) fn remove_old(exe: &Path) {
        let (Some(dir), Some(name)) = (exe.parent(), exe.file_name()) else { return };
        let start = format!("{}.old-", name.to_string_lossy());
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            if e.file_name().to_string_lossy().starts_with(&start) {
                let _ = fs::remove_file(e.path());
            }
        }
    }

    pub(super) fn remove_downloads(dir: &Path, current: &str) {
        for path in fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()) {
            if version_of(&path).is_some_and(|v| Some(v) <= parse(current)) || path.extension().is_some_and(|e| e == "part") {
                let _ = fs::remove_file(path);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_newer_versions_are_updates() {
        let new = |tag: &str| newer(&Release { tag_name: tag.into(), assets: Vec::new() }, "0.1.9");
        assert_eq!(new("v0.1.10").unwrap(), Some([0, 1, 10]));
        assert_eq!(new("v1.0.0").unwrap(), Some([1, 0, 0]));
        assert_eq!(new("v0.1.9").unwrap(), None);
        assert_eq!(new("v0.0.12").unwrap(), None);
        // It becomes a part of a file name
        assert!(new("v1.0.0/../x").is_err());
        assert!(new("nightly").is_err());
        assert!(parse(VERSION).is_some());
    }

    #[cfg(windows)]
    #[test]
    fn replaces_a_running_program() {
        use std::process::{Command, Stdio};
        let dir = std::env::temp_dir().join(format!("ScreenshotTaker-update-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("ScreenshotTaker.exe");
        // Any program which waits for its input
        fs::copy(format!("{}/System32/sort.exe", std::env::var("WINDIR").unwrap()), &exe).unwrap();
        let mut running = Command::new(&exe).stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
        for v in ["0.1.2", "0.1.10", "0.1.9"] {
            fs::write(dir.join(format!("ScreenshotTaker-{v}.exe")), v).unwrap();
        }
        assert_eq!(newest(&dir, "0.1.10"), None);
        let (version, new) = newest(&dir, "0.1.5").unwrap();
        assert_eq!(version, "0.1.10");

        replace(&new, &exe).unwrap();
        assert_eq!(fs::read_to_string(&exe).unwrap(), "0.1.10");
        assert!(running.try_wait().unwrap().is_none());
        assert!(!new.exists());
        remove_old(&exe);
        assert!(exe.exists());

        running.kill().unwrap();
        running.wait().unwrap();
        remove_old(&exe);
        remove_downloads(&dir, "0.1.10");
        let left: Vec<_> = fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(left, ["ScreenshotTaker.exe"]);

        // A failure leaves the program as it was
        assert!(replace(&dir.join("missing"), &exe).is_err());
        assert_eq!(fs::read_to_string(&exe).unwrap(), "0.1.10");
        fs::remove_dir_all(&dir).unwrap();
    }
}
