//! On Windows, puts the product name and version into the executable's
//! version information (Explorer shows them, and code signing checks them),
//! with the icon.

fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../../assets/icon.ico")
        .set("ProductName", "PrzmTerm")
        .set("FileDescription", "PrzmTerm command line (przm)")
        .set("LegalCopyright", "MIT OR Apache-2.0")
        .set_version_info(winresource::VersionInfo::FILEVERSION, numeric_version())
        .set_version_info(winresource::VersionInfo::PRODUCTVERSION, numeric_version());
    if let Err(e) = res.compile() {
        println!("cargo:warning=no version information in the executable: {e}");
    }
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
