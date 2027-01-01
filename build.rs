//! Puts the icon into the exe.

fn main() {
    const ICON: &str = "packaging/windows/ScreenshotTaker.ico";
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={ICON}");
    // The target, not this system: the Linux version is built on Windows too
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new().set_icon(ICON).set("FileDescription", "Screenshot Taker").set("ProductName", "Screenshot Taker").compile().expect("can't add the icon to the exe");
    }
}
