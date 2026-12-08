//! On Windows, puts the product name and version into the executable's
//! version information (Explorer shows them, and code signing checks them),
//! with the icon.
//!
//! On macOS, embeds an Info.plist in the executable, so a binary run
//! outside PrzmTerm.app (`cargo run`) is still called PrzmTerm in the menu
//! bar and the Dock instead of `przmterm`. Inside the app the bundle's own
//! Info.plist (scripts/macos-app.sh) is the one used.

fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon.ico");
    // Release builds update themselves (src/update.rs).
    println!("cargo:rerun-if-env-changed=PRZMTERM_RELEASE_BUILD");
    // The release workflow's version, shown in About (test builds add their
    // run number and commit).
    println!("cargo:rerun-if-env-changed=PRZMTERM_BUILD");
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("macos") => return embed_info_plist(),
        Ok("windows") => {}
        _ => return,
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../../assets/icon.ico")
        .set("ProductName", "PrzmTerm")
        .set("FileDescription", "PrzmTerm terminal")
        .set("LegalCopyright", "MIT OR Apache-2.0")
        .set_version_info(winresource::VersionInfo::FILEVERSION, numeric_version())
        .set_version_info(winresource::VersionInfo::PRODUCTVERSION, numeric_version());
    if let Err(e) = res.compile() {
        println!("cargo:warning=no version information in the executable: {e}");
    }
}

fn embed_info_plist() {
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let short = version.split(['-', '+']).next().unwrap_or("0.0.0");
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDisplayName</key>
    <string>PrzmTerm</string>
    <key>CFBundleIdentifier</key>
    <string>io.github.rodrigoprazim.przmterm</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>PrzmTerm</string>
    <key>CFBundleShortVersionString</key>
    <string>{short}</string>
    <key>CFBundleVersion</key>
    <string>{short}</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSLocalNetworkUsageDescription</key>
    <string>PrzmTerm connects to the hosts you open on your local network over SSH and Telnet.</string>
</dict>
</plist>
"#
    );
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let path = out.join("Info.plist");
    std::fs::write(&path, plist).expect("writing Info.plist");
    // Only the desktop app's binary (not tests or other targets).
    println!(
        "cargo:rustc-link-arg-bin=przmterm=-Wl,-sectcreate,__TEXT,__info_plist,{}",
        path.display()
    );
}

/// The executable's numeric version: the workspace version, with the release
/// candidate's number as the fourth part (1.0.0-rc.21 is 1.0.0.21) and 1000
/// for the release itself (1.0.0 is 1.0.0.1000), so each release's files are
/// newer than the last one's. Windows Installer replaces an installed file
/// only with a newer one: without the fourth part every release candidate of
/// 1.0.0 would be 1.0.0.0, and the files the old setup program put there
/// would stay.
fn numeric_version() -> u64 {
    let part = |name: &str| {
        std::env::var(name)
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0)
            & 0xFFFF
    };
    let pre = std::env::var("CARGO_PKG_VERSION_PRE").unwrap_or_default();
    let fourth = match pre.strip_prefix("rc.") {
        _ if pre.is_empty() => 1000,
        Some(n) => n.parse::<u64>().unwrap_or(0).min(999),
        None => 0,
    };
    part("CARGO_PKG_VERSION_MAJOR") << 48
        | part("CARGO_PKG_VERSION_MINOR") << 32
        | part("CARGO_PKG_VERSION_PATCH") << 16
        | fourth
}
