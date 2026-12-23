//! Other terminals' saved sessions on this computer: where PuTTY, SecureCRT,
//! Xshell, MobaXterm and ZOC keep them, and how many there are, for PrzmTerm to offer to
//! import them. Finding them reads only names; nothing is read from them
//! until they are imported, and nothing of theirs is changed.

use std::path::{Path, PathBuf};

use crate::securecrt::{Report, sorted_entries};

/// A terminal PrzmTerm imports from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Program {
    PuTTY,
    SecureCrt,
    Xshell,
    MobaXterm,
    Zoc,
}

impl Program {
    pub fn name(self) -> &'static str {
        match self {
            Program::PuTTY => "PuTTY",
            Program::SecureCrt => "SecureCRT",
            Program::Xshell => "Xshell",
            Program::MobaXterm => "MobaXterm",
            Program::Zoc => "ZOC",
        }
    }
}

/// Where a program's sessions are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Location {
    /// PuTTY's key in this user's registry (Windows).
    Registry,
    /// A folder, or a file: PuTTY's `.reg`, MobaXterm's `MobaXterm.ini`,
    /// ZOC's `HostDirectory.zhd`.
    Path(PathBuf),
}

/// Sessions found on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub program: Program,
    /// The program's version, when there is more than one place (Xshell 7,
    /// 8; ZOC 7, 8).
    pub version: Option<String>,
    pub location: Location,
    pub sessions: usize,
}

impl Found {
    /// "Xshell 8", "PuTTY".
    pub fn title(&self) -> String {
        match &self.version {
            Some(v) => format!("{} {v}", self.program.name()),
            None => self.program.name().to_string(),
        }
    }

    /// Where, for showing.
    pub fn place(&self) -> String {
        match &self.location {
            Location::Registry => format!(
                r"Registry: HKEY_CURRENT_USER\{}",
                crate::putty::REGISTRY_KEY
            ),
            Location::Path(p) => p.display().to_string(),
        }
    }

    /// Reads the sessions, for the import wizard.
    pub fn read(&self) -> Result<Report, String> {
        match (&self.location, self.program) {
            #[cfg(windows)]
            (Location::Registry, _) => crate::putty::parse_registry(),
            #[cfg(not(windows))]
            (Location::Registry, _) => Err("the registry is only on Windows".into()),
            (Location::Path(p), Program::PuTTY) => crate::putty::parse_file(p),
            (Location::Path(p), Program::SecureCrt) => crate::securecrt::parse_config_dir(p),
            (Location::Path(p), Program::Xshell) => crate::xshell::parse_dir(p),
            (Location::Path(p), Program::MobaXterm) => crate::mobaxterm::parse_file(p),
            (Location::Path(p), Program::Zoc) => crate::zoc::parse_file(p),
        }
    }
}

/// The files under `dir` (and its folders) that `is_session` takes,
/// counted. Stops at a depth no session tree reaches, against loops.
fn count(dir: &Path, depth: usize, is_session: &dyn Fn(&str) -> bool) -> usize {
    if depth > 16 {
        return 0;
    }
    sorted_entries(dir)
        .iter()
        .map(|p| {
            if p.is_dir() {
                count(p, depth + 1, is_session)
            } else {
                p.file_name()
                    .map(|n| n.to_string_lossy())
                    .is_some_and(|n| is_session(&n)) as usize
            }
        })
        .sum()
}

fn securecrt_sessions(config: &Path) -> usize {
    let sessions = config.join("Sessions");
    let top = |n: &str| n == "Default.ini" || n.starts_with("Default_");
    let below = count(&sessions, 0, &|n| {
        n.ends_with(".ini") && !n.starts_with("__")
    });
    // The templates at the top are not sessions.
    below.saturating_sub(
        sorted_entries(&sessions)
            .iter()
            .filter(|p| p.file_name().is_some_and(|n| top(&n.to_string_lossy())))
            .count(),
    )
}

fn xshell_sessions(dir: &Path) -> usize {
    count(dir, 0, &|n| n.to_ascii_lowercase().ends_with(".xsh"))
}

/// SecureCRT's configuration folders to look in: the one its options name
/// (Windows' registry), then the usual one of this system.
fn securecrt_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::HKEY_CURRENT_USER;
        if let Ok(key) =
            RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\VanDyke\SecureCRT")
            && let Ok(path) = key.get_value::<String, _>("Config Path")
        {
            dirs.push(PathBuf::from(path));
        }
        if let Some(appdata) = dirs::config_dir() {
            dirs.push(appdata.join(r"VanDyke\Config"));
        }
    }
    #[cfg(target_os = "macos")]
    if let Some(home) = dirs::home_dir() {
        dirs.push(home.join("Library/Application Support/VanDyke/SecureCRT/Config"));
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    if let Some(home) = dirs::home_dir() {
        dirs.push(home.join(".vandyke/SecureCRT/Config"));
    }
    dirs
}

/// Xshell's data folders, by version: the ones its options name (the
/// registry), then `NetSarang Computer\<version>` in Documents.
#[cfg(windows)]
fn xshell_dirs() -> Vec<(String, PathBuf)> {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;
    let mut dirs: Vec<(String, PathBuf)> = Vec::new();
    if let Ok(common) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\NetSarang\Common")
    {
        for version in common.enum_keys().filter_map(Result::ok) {
            if let Ok(data) = common.open_subkey(format!(r"{version}\UserData"))
                && let Ok(path) = data.get_value::<String, _>("UserDataPath")
            {
                dirs.push((version, PathBuf::from(path)));
            }
        }
    }
    if let Some(documents) = dirs::document_dir() {
        let root = documents.join("NetSarang Computer");
        for path in sorted_entries(&root) {
            let version = path.file_name().map(|n| n.to_string_lossy().into_owned());
            if let Some(version) = version
                && !dirs.iter().any(|(v, _)| *v == version)
            {
                dirs.push((version, path));
            }
        }
    }
    dirs
}

#[cfg(not(windows))]
fn xshell_dirs() -> Vec<(String, PathBuf)> {
    Vec::new()
}

/// MobaXterm's `MobaXterm.ini`: in `%APPDATA%\MobaXterm`, or in
/// `Documents\MobaXterm` (older installs). The portable edition keeps its
/// own next to the program, which is picked by hand.
fn mobaxterm_files() -> Vec<PathBuf> {
    let mut files = Vec::new();
    if cfg!(windows) {
        for dir in [dirs::config_dir(), dirs::document_dir()]
            .into_iter()
            .flatten()
        {
            files.push(dir.join("MobaXterm").join("MobaXterm.ini"));
        }
    }
    files
}

/// The version in a ZOC folder's or registry key's name: `8` of
/// `ZOC8 Files` or `ZOC8`.
fn zoc_version(name: &str, suffix: &str) -> Option<String> {
    let version = name.strip_prefix("ZOC")?.strip_suffix(suffix)?;
    (!version.is_empty() && version.chars().all(|c| c.is_ascii_digit()))
        .then(|| version.to_string())
}

/// ZOC's data folders, by version: the ones its options name (the
/// registry, on Windows), then `ZOC<version> Files` in Documents (and, on
/// macOS, in Application Support). Backups ZOC leaves beside them
/// (`ZOC8 Files_PreImport_…`) are not data folders.
fn zoc_dirs() -> Vec<(String, PathBuf)> {
    let mut dirs: Vec<(String, PathBuf)> = Vec::new();
    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::HKEY_CURRENT_USER;
        if let Ok(emtec) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\EmTec") {
            for name in emtec.enum_keys().filter_map(Result::ok) {
                let Some(version) = zoc_version(&name, "") else {
                    continue;
                };
                if let Ok(key) = emtec.open_subkey(&name)
                    && let Ok(path) = key
                        .get_value::<String, _>("UserConfigFolder")
                        .or_else(|_| key.get_value::<String, _>("%ZOCFILES%"))
                {
                    dirs.push((version, PathBuf::from(path)));
                }
            }
        }
    }
    let mut places = vec![dirs::document_dir()];
    if cfg!(target_os = "macos") {
        places.push(dirs::data_dir());
    }
    for place in places.into_iter().flatten() {
        for path in sorted_entries(&place) {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
            if let Some(version) = name.and_then(|n| zoc_version(&n, " Files"))
                && !dirs.iter().any(|(v, _)| *v == version)
            {
                dirs.push((version, path));
            }
        }
    }
    dirs
}

/// The newest first; no version shown when there is one.
fn by_version(mut found: Vec<Found>) -> Vec<Found> {
    found.sort_by(|a, b| {
        let v = |f: &Found| f.version.as_deref().and_then(|v| v.parse::<u32>().ok());
        v(b).cmp(&v(a))
    });
    if found.len() == 1 {
        found[0].version = None;
    }
    found
}

/// The other terminals' sessions on this computer.
pub fn detect() -> Vec<Found> {
    let mut found = Vec::new();

    #[cfg(windows)]
    {
        let n = crate::putty::registry_count();
        if n > 0 {
            found.push(Found {
                program: Program::PuTTY,
                version: None,
                location: Location::Registry,
                sessions: n,
            });
        }
    }
    #[cfg(not(windows))]
    if let Some(home) = dirs::home_dir() {
        let dir = home.join(".putty/sessions");
        let n = count(&dir, 0, &|n| n != "Default%20Settings");
        if n > 0 {
            found.push(Found {
                program: Program::PuTTY,
                version: None,
                location: Location::Path(dir),
                sessions: n,
            });
        }
    }

    if let Some(dir) = securecrt_dirs()
        .into_iter()
        .find(|d| d.join("Sessions").is_dir())
    {
        let n = securecrt_sessions(&dir);
        if n > 0 {
            found.push(Found {
                program: Program::SecureCrt,
                version: None,
                location: Location::Path(dir),
                sessions: n,
            });
        }
    }

    let xshell: Vec<Found> = xshell_dirs()
        .into_iter()
        .filter_map(|(version, data)| {
            let dir = data.join("Xshell").join("Sessions");
            let n = xshell_sessions(&dir);
            (n > 0).then_some(Found {
                program: Program::Xshell,
                version: Some(version),
                location: Location::Path(dir),
                sessions: n,
            })
        })
        .collect();
    found.extend(by_version(xshell));

    if let Some((file, n)) = mobaxterm_files()
        .into_iter()
        .map(|f| {
            let n = crate::mobaxterm::count(&f);
            (f, n)
        })
        .find(|(_, n)| *n > 0)
    {
        found.push(Found {
            program: Program::MobaXterm,
            version: None,
            location: Location::Path(file),
            sessions: n,
        });
    }

    let zoc: Vec<Found> = zoc_dirs()
        .into_iter()
        .filter_map(|(version, data)| {
            let file = data.join("Options").join("HostDirectory.zhd");
            let n = crate::zoc::count(&file);
            (n > 0).then_some(Found {
                program: Program::Zoc,
                version: Some(version),
                location: Location::Path(file),
                sessions: n,
            })
        })
        .collect();
    found.extend(by_version(zoc));
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_sessions_but_not_templates_or_folder_files() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("Config");
        for file in [
            "Sessions/Default.ini",
            "Sessions/Default_LocalShell.ini",
            "Sessions/__FolderData__.ini",
            "Sessions/a.ini",
            "Sessions/Lab/b.ini",
            "Sessions/Lab/__FolderData__.ini",
            "Sessions/Lab/Default.ini",
        ] {
            let path = config.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        // Default.ini in a folder is a session named Default.
        assert_eq!(securecrt_sessions(&config), 3);

        let xsh = dir.path().join("Xshell");
        std::fs::create_dir_all(xsh.join("Lab")).unwrap();
        std::fs::write(xsh.join("a.xsh"), "").unwrap();
        std::fs::write(xsh.join("Lab/B.XSH"), "").unwrap();
        std::fs::write(xsh.join("notes.txt"), "").unwrap();
        assert_eq!(xshell_sessions(&xsh), 2);

        let found = Found {
            program: Program::Xshell,
            version: Some("8".into()),
            location: Location::Path(xsh.clone()),
            sessions: 2,
        };
        assert_eq!(found.title(), "Xshell 8");
        assert_eq!(zoc_version("ZOC8 Files", " Files").as_deref(), Some("8"));
        assert_eq!(zoc_version("ZOC8 Files_PreImport_2024", " Files"), None);
        assert_eq!(zoc_version("ZOC7", "").as_deref(), Some("7"));
        assert_eq!(zoc_version("ZOCX", ""), None);
        assert!(
            found.read().is_ok(),
            "empty files are sessions with defaults"
        );
    }
}
