//! Other terminals' saved sessions on this computer: where PuTTY, MTPuTTY,
//! SecureCRT, Xshell, MobaXterm, ZOC, OpenSSH (`~/.ssh/config`), iTerm2,
//! Royal TS and WezTerm keep them, and how many there are, for PrzmTerm to offer to
//! import them. Finding them reads only names; nothing is read from them
//! until they are imported, and nothing of theirs is changed.

use std::path::{Path, PathBuf};

use crate::securecrt::{Report, sorted_entries};

/// A terminal PrzmTerm imports from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Program {
    PuTTY,
    /// MTPuTTY's own servers, `mtputty.xml` (Windows).
    MtPutty,
    SecureCrt,
    Xshell,
    MobaXterm,
    Zoc,
    /// OpenSSH's client configuration, `~/.ssh/config`.
    SshConfig,
    /// iTerm2's profiles (macOS).
    ITerm2,
    /// A Royal TSX (macOS) or Royal TS (Windows) document.
    RoyalTs,
    /// WezTerm's configuration, `wezterm.lua`.
    WezTerm,
}

impl Program {
    pub const ALL: [Program; 10] = [
        Program::PuTTY,
        Program::MtPutty,
        Program::SecureCrt,
        Program::Xshell,
        Program::MobaXterm,
        Program::Zoc,
        Program::SshConfig,
        Program::ITerm2,
        Program::RoyalTs,
        Program::WezTerm,
    ];

    /// "PuTTY, SecureCRT, Xshell, MobaXterm and ZOC", or with `or`.
    pub fn all_names(last: &str) -> String {
        let names: Vec<&str> = Program::ALL.iter().map(|p| p.name()).collect();
        let (end, rest) = names.split_last().expect("programs");
        format!("{} {last} {end}", rest.join(", "))
    }

    pub fn name(self) -> &'static str {
        match self {
            Program::PuTTY => "PuTTY",
            Program::MtPutty => "MTPuTTY",
            Program::SecureCrt => "SecureCRT",
            Program::Xshell => "Xshell",
            Program::MobaXterm => "MobaXterm",
            Program::Zoc => "ZOC",
            Program::SshConfig => "SSH config",
            Program::ITerm2 => "iTerm2",
            Program::RoyalTs if cfg!(target_os = "macos") => "Royal TSX",
            Program::RoyalTs => "Royal TS",
            Program::WezTerm => "WezTerm",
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
            (Location::Path(p), Program::MtPutty) => crate::mtputty::parse_file(p),
            (Location::Path(p), Program::SecureCrt) => crate::securecrt::parse_file(p),
            (Location::Path(p), Program::Xshell) => crate::xshell::parse_path(p),
            (Location::Path(p), Program::MobaXterm) => crate::mobaxterm::parse_file(p),
            (Location::Path(p), Program::Zoc) => crate::zoc::parse_file(p),
            (Location::Path(p), Program::SshConfig) => crate::sshconfig::parse_file(p),
            (Location::Path(p), Program::ITerm2) => crate::iterm2::parse_file(p),
            (Location::Path(p), Program::RoyalTs) => crate::royal::parse_file(p),
            (Location::Path(p), Program::WezTerm) => crate::wezterm::parse_file(p),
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
/// (Windows' registry, macOS' preferences), then the usual one of this
/// system.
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
        let prefs = home.join("Library/Preferences/com.vandyke.SecureCRT.plist");
        if let Some(path) = std::fs::read(&prefs)
            .ok()
            .and_then(|bytes| securecrt_config_path(&bytes))
        {
            dirs.push(path);
        }
        dirs.push(home.join("Library/Application Support/VanDyke/SecureCRT/Config"));
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    if let Some(home) = dirs::home_dir() {
        dirs.push(home.join(".vandyke/SecureCRT/Config"));
    }
    dirs
}

/// The configuration folder SecureCRT's macOS preferences name (`Config
/// Path`): a path, `~/…` or a `file://` address.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn securecrt_config_path(plist: &[u8]) -> Option<PathBuf> {
    let value = plist::Value::from_reader(std::io::Cursor::new(plist)).ok()?;
    let text = value
        .as_dictionary()?
        .get("Config Path")?
        .as_string()?
        .trim();
    let text = text.strip_prefix("file://").unwrap_or(text);
    let text = text.replace("%20", " ");
    let path = match text.strip_prefix("~/") {
        Some(rest) => dirs::home_dir()?.join(rest),
        None => PathBuf::from(text),
    };
    path.is_absolute().then_some(path)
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
/// registry, on Windows), then `ZOC<version> Files` in Documents (on
/// macOS in Application Support, where ZOC keeps it: Documents is not
/// looked at there, which macOS would ask the user to allow). Backups ZOC
/// leaves beside them (`ZOC8 Files_PreImport_…`) are not data folders.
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
    let places = if cfg!(target_os = "macos") {
        vec![dirs::data_dir()]
    } else {
        vec![dirs::document_dir()]
    };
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

/// How deep [`find_in`] looks under the folder chosen.
const FIND_DEPTH: usize = 5;
/// How many folders [`find_in`] looks into at most (a whole drive chosen).
const FIND_FOLDERS: usize = 5000;
/// How many places [`find_in`] lists at most.
const FIND_MAX: usize = 30;

/// `program`'s sessions in the folder chosen, or in folders under it (a
/// backup or a synced copy of the program's folder, or the folder above
/// it): SecureCRT's `Config` folder or XML export, PuTTY's `sessions`
/// folder or `.reg` export, MTPuTTY's `mtputty.xml`, Xshell's `Sessions` folder or `.xts` export,
/// MobaXterm's `MobaXterm.ini` or `.mxtsessions`, ZOC's
/// `HostDirectory.zhd` or `.zcfg` export, an SSH `config`, iTerm2's
/// preferences or JSON export, a Royal TS document (`.rtsz`), WezTerm's
/// `wezterm.lua`. The newest first. Only names
/// are read, and the few files that say whether they are the program's.
pub fn find_in(program: Program, dir: &Path) -> Vec<Found> {
    let mut found = Vec::new();
    let mut budget = FIND_FOLDERS;
    look_in(program, dir, 0, &mut budget, &mut found);
    let modified = |f: &Found| match &f.location {
        Location::Path(p) => std::fs::metadata(p).and_then(|m| m.modified()).ok(),
        Location::Registry => None,
    };
    found.sort_by_key(|f| std::cmp::Reverse(modified(f)));
    found.truncate(FIND_MAX);
    found
}

fn look_in(program: Program, dir: &Path, depth: usize, budget: &mut usize, found: &mut Vec<Found>) {
    if *budget == 0 || found.len() >= FIND_MAX {
        return;
    }
    *budget -= 1;
    // The folder itself: then not what is in it.
    if let Some(f) = folder_found(program, dir) {
        found.push(f);
        return;
    }
    for path in sorted_entries(dir) {
        if path.is_dir() {
            if depth < FIND_DEPTH {
                look_in(program, &path, depth + 1, budget, found);
            }
        } else if let Some(f) = file_found(program, &path) {
            found.push(f);
        }
    }
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The start of a file, to tell whose it is.
fn head(path: &Path) -> String {
    use std::io::Read;
    let mut bytes = Vec::new();
    if let Ok(file) = std::fs::File::open(path) {
        let _ = file.take(4096).read_to_end(&mut bytes);
    }
    crate::securecrt::decode_text(&bytes)
}

fn found_at(
    program: Program,
    version: Option<String>,
    path: &Path,
    sessions: usize,
) -> Option<Found> {
    (sessions > 0).then(|| Found {
        program,
        version,
        location: Location::Path(path.to_path_buf()),
        sessions,
    })
}

/// A folder that is the program's sessions folder.
fn folder_found(program: Program, dir: &Path) -> Option<Found> {
    let name = name_of(dir);
    match program {
        Program::SecureCrt if dir.join("Sessions").is_dir() => {
            found_at(program, None, dir, securecrt_sessions(dir))
        }
        Program::PuTTY if name.eq_ignore_ascii_case("sessions") => {
            let putty = sorted_entries(dir)
                .iter()
                .filter(|p| p.is_file())
                .take(5)
                .any(|p| head(p).lines().any(|l| l.starts_with("HostName=")));
            if !putty {
                return None;
            }
            let n = count(dir, 0, &|n| n != "Default%20Settings");
            found_at(program, None, dir, n)
        }
        Program::Xshell => {
            let here = sorted_entries(dir)
                .iter()
                .filter(|p| p.is_file() && name_of(p).to_ascii_lowercase().ends_with(".xsh"))
                .count();
            if name.eq_ignore_ascii_case("Sessions") || here > 0 {
                // NetSarang Computer\<version>\Xshell\Sessions.
                let version = dir
                    .parent()
                    .filter(|p| name_of(p).eq_ignore_ascii_case("Xshell"))
                    .and_then(Path::parent)
                    .map(name_of)
                    .filter(|v| !v.is_empty() && v.chars().all(|c| c.is_ascii_digit()));
                found_at(program, version, dir, xshell_sessions(dir))
            } else {
                None
            }
        }
        _ => None,
    }
}

/// A file that is the program's sessions or export.
fn file_found(program: Program, path: &Path) -> Option<Found> {
    let name = name_of(path);
    let lower = name.to_ascii_lowercase();
    match program {
        Program::SecureCrt if lower.ends_with(".xml") && head(path).contains("<VanDyke") => {
            // An export holds more than sessions: counted when read.
            let n = crate::securecrt::parse_file(path).map_or(0, |r| r.sessions.len());
            found_at(program, None, path, n)
        }
        Program::PuTTY
            if lower.ends_with(".reg")
                && head(path)
                    .to_ascii_lowercase()
                    .contains(r"simontatham\putty") =>
        {
            let n =
                crate::putty::parse_file(path).map_or(0, |r| r.sessions.len() + r.skipped.len());
            found_at(program, None, path, n)
        }
        Program::Xshell if lower.ends_with(".xts") => {
            found_at(program, None, path, crate::xshell::xts_count(path))
        }
        Program::MobaXterm if lower == "mobaxterm.ini" || lower.ends_with(".mxtsessions") => {
            found_at(program, None, path, crate::mobaxterm::count(path))
        }
        Program::Zoc if lower == "hostdirectory.zhd" => {
            // <data folder>\Options\HostDirectory.zhd.
            let version = path
                .parent()
                .and_then(Path::parent)
                .map(name_of)
                .and_then(|n| {
                    let digits: String = n
                        .strip_prefix("ZOC")?
                        .chars()
                        .take_while(char::is_ascii_digit)
                        .collect();
                    (!digits.is_empty()).then_some(digits)
                });
            found_at(program, version, path, crate::zoc::count(path))
        }
        Program::Zoc if lower.ends_with(".zcfg") => {
            found_at(program, None, path, crate::zoc::zcfg_count(path))
        }
        Program::SshConfig
            if (lower == "config" || lower == "ssh_config")
                && crate::sshconfig::looks_like(&head(path)) =>
        {
            found_at(program, None, path, crate::sshconfig::count(path))
        }
        Program::ITerm2
            if lower == "com.googlecode.iterm2.plist"
                || (lower.ends_with(".json") && crate::iterm2::looks_like(&head(path))) =>
        {
            found_at(program, None, path, crate::iterm2::count(path))
        }
        Program::MtPutty if lower.ends_with(".xml") && crate::mtputty::looks_like(&head(path)) => {
            found_at(program, None, path, crate::mtputty::count(path))
        }
        Program::RoyalTs if lower.ends_with(".rtsz") || lower.ends_with(".rtsx") => {
            found_at(program, None, path, crate::royal::count(path))
        }
        Program::WezTerm
            if (lower == "wezterm.lua" || lower == ".wezterm.lua")
                && crate::wezterm::looks_like(&head(path)) =>
        {
            found_at(program, None, path, crate::wezterm::count(path))
        }
        _ => None,
    }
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

    if let Some(file) = crate::mtputty::user_file() {
        let n = crate::mtputty::count(&file);
        if n > 0 {
            found.push(Found {
                program: Program::MtPutty,
                version: None,
                location: Location::Path(file),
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

    #[cfg(target_os = "macos")]
    if let Some(file) = crate::iterm2::preferences() {
        let n = crate::iterm2::count(&file);
        if n > 0 {
            found.push(Found {
                program: Program::ITerm2,
                version: None,
                location: Location::Path(file),
                sessions: n,
            });
        }
    }

    if let Some(file) = crate::wezterm::user_config() {
        let n = crate::wezterm::count(&file);
        if n > 0 {
            found.push(Found {
                program: Program::WezTerm,
                version: None,
                location: Location::Path(file),
                sessions: n,
            });
        }
    }

    if let Some(file) = crate::sshconfig::user_config() {
        let n = crate::sshconfig::count(&file);
        if n > 0 {
            found.push(Found {
                program: Program::SshConfig,
                version: None,
                location: Location::Path(file),
                sessions: n,
            });
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    // Unix paths: on Windows "/Volumes/…" is not an absolute path.
    #[cfg(unix)]
    #[test]
    fn securecrt_names_its_folder_in_its_macos_preferences() {
        let plist = |value: &str| {
            let mut dict = plist::Dictionary::new();
            dict.insert("Config Path".into(), plist::Value::String(value.into()));
            dict.insert("Other".into(), plist::Value::Boolean(true));
            let mut bytes = Vec::new();
            plist::Value::Dictionary(dict)
                .to_writer_binary(&mut bytes)
                .unwrap();
            bytes
        };
        assert_eq!(
            securecrt_config_path(&plist("/Volumes/Data/SecureCRT/Config")),
            Some(PathBuf::from("/Volumes/Data/SecureCRT/Config"))
        );
        assert_eq!(
            securecrt_config_path(&plist("file:///Users/someone/My%20Config/")),
            Some(PathBuf::from("/Users/someone/My Config/"))
        );
        let home = securecrt_config_path(&plist("~/Sync/Config")).unwrap();
        assert!(home.ends_with("Sync/Config") && home.is_absolute());
        assert_eq!(securecrt_config_path(&plist("relative")), None);
        assert_eq!(securecrt_config_path(b"not a plist"), None);
    }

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

    #[test]
    fn finds_sessions_in_a_folder_chosen() {
        let dir = tempfile::tempdir().unwrap();
        let backup = dir.path().join("OneDrive").join("Backup");
        let put = |file: &str, text: &str| {
            let path = backup.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        put(
            "NetSarang Computer/8/Xshell/Sessions/Lab/a.xsh",
            "[CONNECTION]\nHost=192.0.2.1\n",
        );
        put(
            "NetSarang Computer/7/Xshell/Sessions/b.xsh",
            "[CONNECTION]\nHost=192.0.2.2\n",
        );
        put(
            "ZOC8 Files/Options/HostDirectory.zhd",
            "[HOST]\nname=\"a\"\nconnectto=\"h\"\n",
        );
        put("ZOC8 Files/Options/HostDirectory.zhd.v8.bak", "[HOST]\n");
        put(
            "VanDyke/Config/Sessions/a.ini",
            "S:\"Hostname\"=192.0.2.3\n",
        );
        put(
            "putty/sessions/router",
            "HostName=192.0.2.4\nPortNumber=22\n",
        );
        put(
            "MobaXterm/MobaXterm.ini",
            "[Bookmarks]\nSubRep=\nImgNum=42\nr=#109#0%192.0.2.5%22%%\n",
        );
        put("notes/readme.txt", "nothing");

        let xshell = find_in(Program::Xshell, &backup);
        let mut versions: Vec<_> = xshell.iter().map(|f| f.version.clone()).collect();
        versions.sort();
        assert_eq!(versions, [Some("7".into()), Some("8".into())]);
        assert!(xshell.iter().all(|f| f.read().is_ok()));

        let zoc = find_in(Program::Zoc, &backup);
        assert_eq!(zoc.len(), 1, "not the .bak");
        assert_eq!(zoc[0].version.as_deref(), Some("8"));
        assert_eq!(zoc[0].sessions, 1);

        let crt = find_in(Program::SecureCrt, &backup);
        assert_eq!(crt.len(), 1);
        assert!(matches!(&crt[0].location, Location::Path(p) if p.ends_with("Config")));

        assert_eq!(find_in(Program::PuTTY, &backup).len(), 1);
        assert_eq!(find_in(Program::MobaXterm, &backup)[0].sessions, 1);
        // Chosen lower down: the sessions folder itself.
        let low = backup.join("NetSarang Computer/8/Xshell/Sessions");
        assert_eq!(find_in(Program::Xshell, &low).len(), 1);
        assert!(find_in(Program::Zoc, &backup.join("notes")).is_empty());
    }
}
