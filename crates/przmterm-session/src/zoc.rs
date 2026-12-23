//! Import from ZOC's host directory: `HostDirectory.zhd`, in the `Options`
//! folder of ZOC's data folder (`Documents\ZOC8 Files`, or the folder set
//! in its options), or from ZOC's *Export Configuration* (`.zcfg`, a ZIP
//! archive of the data folder: `Options/HostDirectory.zhd` and the
//! profiles beside it).
//!
//! The file is text. Its first lines name the tabs (`Section#<n>=PRZM`)
//! and the folders (`Folder#<handle>=<tab>.<parent handle>|<name>`, the
//! parent 0 at the top of the tab); then each entry is a `[HOST]` block of
//! `key=value` lines (`name`, `connectto`, `deviceid`, `deviceopts`,
//! `username`, `authfile`, `section`, `folder`…), text in quotes. Tabs
//! and folders become folders here: `ZOC › <tab> › <folder> › …`.
//!
//! `deviceid` says how it connects: 9 SSH, 3 Telnet, 12 serial, -1 as the
//! session profile named in `optfile` says (`ActiveDevice`). `deviceopts`
//! starting with `-` takes the profile's options for that connection
//! (`DeviceOpts#<id>`). Passwords are never imported: ZOC keeps them
//! encrypted.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use przmterm_core::Protocol;
use przmterm_core::serial::{FlowControl, Parity};

use crate::SessionSettings;
use crate::archive::Archive;
use crate::securecrt::{Imported, Report, clean_name, decode_text};

const SSH: i32 = 9;
const TELNET: i32 = 3;
const SERIAL: i32 = 12;

/// The serial line's flags (`9600-8N1|<flags>|…`): the ones that matter
/// here. 4 is DSR/DTR flow control, 8 the CD signal, 16 and 32 RTS and DTR
/// off, 64 always there, 256 the port in ZOC's status bar.
const RTS_CTS: u32 = 1;
const XON_XOFF: u32 = 2;
const DSR_DTR: u32 = 4;

/// What sessions do that PrzmTerm does not take over, for the notes.
#[derive(Default)]
struct Left {
    /// SSH keys in PuTTY's format.
    ppk: Vec<String>,
    /// Keys in a folder named by a ZOC variable PrzmTerm does not know.
    key_places: Vec<String>,
    /// Keys in ZOC's data folder, read from an export: inside it.
    in_export: Vec<String>,
    /// Entries that log in with a script or a recorded login.
    scripts: Vec<String>,
    /// SSH through a proxy.
    proxies: Vec<String>,
    /// Serial lines with DSR/DTR flow control.
    dsr_dtr: Vec<String>,
}

/// A `key=value` line's value, without its quotes.
fn unquote(value: &str) -> &str {
    let value = value.trim();
    value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .unwrap_or(value)
}

/// The settings of a session profile (`Standard.zoc`) that an entry
/// without its own connection uses.
#[derive(Default)]
struct Profile {
    device: Option<i32>,
    /// `DeviceOpts#<id>`, by id.
    options: HashMap<i32, String>,
}

impl Profile {
    fn parse(bytes: Option<Vec<u8>>) -> Profile {
        let mut profile = Profile::default();
        let Some(bytes) = bytes else {
            return profile;
        };
        for line in decode_text(&bytes).lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            if key == "ActiveDevice" {
                profile.device = value.trim().parse().ok();
            } else if let Some(id) = key.strip_prefix("DeviceOpts#")
                && let Ok(id) = id.parse()
            {
                profile.options.insert(id, unquote(value).to_string());
            }
        }
        profile
    }
}

/// Where `%ZOCFILES%` (ZOC's data folder) is, for key paths.
enum Files {
    Folder(PathBuf),
    /// The data folder is in the export being read: its keys are not
    /// files here.
    InExport,
}

/// A host directory is a few megabytes at most.
const MAX_FILE: u64 = 64 << 20;

/// Reads a `HostDirectory.zhd`, or an export (`.zcfg`). The session
/// profiles it names are read from beside it; `%ZOCFILES%` in key paths is
/// the folder above.
pub fn parse_file(path: &Path) -> Result<Report, String> {
    let is_export = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("zcfg"));
    let report = if is_export {
        let mut archive = Archive::open(path)?;
        let names = archive.names();
        let find = |wanted: &str| {
            names
                .iter()
                .find(|(_, n)| n.trim_start_matches('/').eq_ignore_ascii_case(wanted))
                .map(|(i, _)| *i)
        };
        let directory = find("Options/HostDirectory.zhd")
            .ok_or_else(|| format!("{}: no host directory in this export", path.display()))?;
        let bytes = archive.read(directory, MAX_FILE)?;
        let known_hosts = find("ssh/known_hosts").and_then(|i| archive.read(i, MAX_FILE).ok());
        let mut profile = |file: &str| {
            find(&format!("Options/{file}")).and_then(|i| archive.read(i, MAX_FILE).ok())
        };
        let mut report = parse(&decode_text(&bytes), &mut profile, Files::InExport);
        report.known_hosts = known_hosts.map_or_else(Vec::new, |b| {
            crate::hostkeys::from_openssh(&decode_text(&b))
        });
        report
    } else {
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let options = path.parent().unwrap_or(Path::new("."));
        let mut profile = |file: &str| std::fs::read(options.join(file)).ok();
        let files = match options.parent() {
            Some(data) => Files::Folder(data.to_path_buf()),
            None => Files::InExport,
        };
        // ZOC's own known_hosts, in its data folder.
        let known_hosts = match &files {
            Files::Folder(data) => std::fs::read(data.join("ssh").join("known_hosts")).ok(),
            Files::InExport => None,
        };
        let mut report = parse(&decode_text(&bytes), &mut profile, files);
        report.known_hosts = known_hosts.map_or_else(Vec::new, |b| {
            crate::hostkeys::from_openssh(&decode_text(&b))
        });
        report
    };
    if report.sessions.is_empty() && report.skipped.is_empty() {
        return Err(format!(
            "{}: no ZOC host directory entries in it",
            path.display()
        ));
    }
    Ok(report)
}

/// How many entries an export (`.zcfg`) has.
pub fn zcfg_count(path: &Path) -> usize {
    let Ok(mut archive) = Archive::open(path) else {
        return 0;
    };
    let names = archive.names();
    names
        .iter()
        .find(|(_, n)| {
            n.trim_start_matches('/')
                .eq_ignore_ascii_case("Options/HostDirectory.zhd")
        })
        .and_then(|(i, _)| archive.read(*i, MAX_FILE).ok())
        .map_or(0, |b| {
            decode_text(&b)
                .lines()
                .filter(|l| l.trim() == "[HOST]")
                .count()
        })
}

fn parse(
    text: &str,
    profile_file: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
    files: Files,
) -> Report {
    let mut tabs: BTreeMap<i64, String> = BTreeMap::new();
    // Handle → (parent handle, name).
    let mut folders: HashMap<i64, (i64, String)> = HashMap::new();
    let mut entries: Vec<HashMap<String, String>> = Vec::new();
    // In a [HOST] block.
    let mut in_host = false;
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.starts_with('[') && line.trim_end().ends_with(']') {
            in_host = line.trim() == "[HOST]";
            if in_host {
                entries.push(HashMap::new());
            }
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if in_host && let Some(entry) = entries.last_mut() {
            entry.insert(key.trim().to_string(), unquote(value).to_string());
        } else if let Some(n) = key.strip_prefix("Section#")
            && let Ok(n) = n.parse()
        {
            tabs.insert(n, unquote(value).to_string());
        } else if let Some(handle) = key.strip_prefix("Folder#")
            && let Ok(handle) = handle.parse()
            && let Some((place, name)) = unquote(value).split_once('|')
        {
            let parent = place
                .split_once('.')
                .and_then(|(_, p)| p.parse().ok())
                .unwrap_or(0);
            folders.insert(handle, (parent, name.to_string()));
        }
    }

    let mut report = Report::default();
    let mut left = Left::default();
    let mut profiles: HashMap<String, Profile> = HashMap::new();
    for entry in &entries {
        let get = |key: &str| field(entry, key);
        let Some(name) = get("name") else {
            continue;
        };
        // The tab, then the folders from the top.
        let mut folder = Vec::new();
        if let Some(tab) = get("section").and_then(|s| s.parse::<i64>().ok()) {
            let name = tabs
                .get(&tab)
                .cloned()
                .unwrap_or_else(|| format!("Tab {tab}"));
            folder.push(clean_name(&name));
        }
        let mut chain = Vec::new();
        let mut handle = get("folder")
            .and_then(|f| f.parse::<i64>().ok())
            .unwrap_or(0);
        while handle != 0 && chain.len() < 64 {
            let Some((parent, name)) = folders.get(&handle) else {
                break;
            };
            chain.push(clean_name(name));
            handle = *parent;
        }
        folder.extend(chain.into_iter().rev());

        let profile = profiles
            .entry(get("optfile").unwrap_or("Standard.zoc").to_string())
            .or_insert_with_key(|file| Profile::parse(profile_file(file)));
        let settings = convert(name, entry, profile, &files, &mut report, &mut left);
        if let Some(settings) = settings {
            report.sessions.push(Imported {
                folder,
                name: clean_name(name),
                settings,
            });
        }
    }
    for (what, names, note) in [
        (
            "PuTTY key",
            &left.ppk,
            "session(s) use a PuTTY key (.ppk): convert it in PuTTYgen (Conversions › Export OpenSSH key) and choose it in the session editor.",
        ),
        (
            "key in a ZOC folder",
            &left.key_places,
            "session(s) use a key in a folder of ZOC's: choose it in the session editor.",
        ),
        (
            "key in the export",
            &left.in_export,
            "session(s) use a key kept in ZOC's folder, which is in the export: take it out of the export and choose it in the session editor.",
        ),
        (
            "login script",
            &left.scripts,
            "session(s) log in with a ZOC script or a recorded login, which were not imported.",
        ),
        (
            "proxy",
            &left.proxies,
            "session(s) connect through a proxy, which was not imported.",
        ),
        (
            "DSR/DTR flow control",
            &left.dsr_dtr,
            "serial session(s) use DSR/DTR flow control, which PrzmTerm does not have.",
        ),
    ] {
        if !names.is_empty() {
            report.notes.push(format!("{} {note}", names.len()));
            report.details.push(format!("{what}: {}", names.join(", ")));
        }
    }
    report.finish()
}

/// An entry's value, when it has one.
fn field<'a>(entry: &'a HashMap<String, String>, key: &str) -> Option<&'a str> {
    entry.get(key).map(|v| v.trim()).filter(|v| !v.is_empty())
}

/// One entry as PrzmTerm's settings; `None` when it is left out (with the
/// reason in `report`).
fn convert(
    name: &str,
    entry: &HashMap<String, String>,
    profile: &Profile,
    files: &Files,
    report: &mut Report,
    left: &mut Left,
) -> Option<SessionSettings> {
    let get = |key: &str| field(entry, key);
    let mut device = get("deviceid")
        .and_then(|d| d.parse::<i32>().ok())
        .unwrap_or(-1);
    if device < 0 {
        device = profile.device.unwrap_or(SSH);
    }
    // Its own options, or (`-…`, none) the profile's.
    let options = match get("deviceopts") {
        Some(o) if !o.starts_with('-') => o.to_string(),
        _ => profile.options.get(&device).cloned().unwrap_or_default(),
    };
    if get("password").is_some() {
        report.passwords += 1;
    }
    if get("script").is_some() || get("waitsend").is_some() || get("learn") == Some("yes") {
        left.scripts.push(name.to_string());
    }
    let mut s = match device {
        SSH | TELNET => {
            let ssh = device == SSH;
            let default_port = if ssh { 22 } else { 23 };
            let (host, port) = host_port(get("connectto").unwrap_or(""));
            let mut s = SessionSettings {
                protocol: (!ssh).then_some(Protocol::Telnet),
                host,
                port: port.filter(|&p| p != default_port),
                username: get("username").map(str::to_string),
                ..SessionSettings::default()
            };
            if ssh {
                if options
                    .split('|')
                    .any(|o| o.starts_with("proxy=") && !o.starts_with("proxy=inactive"))
                {
                    left.proxies.push(name.to_string());
                }
                if let Some(key) = get("authfile") {
                    let in_zoc = key.to_ascii_uppercase().starts_with("%ZOCFILES%");
                    if key.to_ascii_lowercase().ends_with(".ppk") {
                        left.ppk.push(name.to_string());
                    } else if in_zoc && matches!(files, Files::InExport) {
                        left.in_export.push(name.to_string());
                    } else if let Some(path) = key_path(key, files) {
                        s.identity_file = Some(path);
                    } else {
                        left.key_places.push(name.to_string());
                    }
                }
            }
            s
        }
        SERIAL => serial(name, get("connectto"), &options, left),
        _ => {
            report.skipped.push((
                name.to_string(),
                "connections other than SSH, Telnet and serial are not supported".into(),
            ));
            return None;
        }
    };
    s.description = get("memo").map(str::to_string);
    Some(s)
}

/// `host:port`, `[v6]:port` or just the host.
fn host_port(text: &str) -> (Option<String>, Option<u16>) {
    let text = text.trim();
    if text.is_empty() {
        return (None, None);
    }
    if let Some(rest) = text.strip_prefix('[')
        && let Some((host, after)) = rest.split_once(']')
    {
        let port = after.strip_prefix(':').and_then(|p| p.parse().ok());
        return (Some(host.to_string()), port);
    }
    match text.rsplit_once(':') {
        // One colon: a port. More: an IPv6 address without one.
        Some((host, port)) if !host.contains(':') => (Some(host.to_string()), port.parse().ok()),
        _ => (Some(text.to_string()), None),
    }
}

/// A key path, with `%ZOCFILES%` (ZOC's data folder) made real; `None`
/// when another of ZOC's variables names its folder.
fn key_path(key: &str, files: &Files) -> Option<String> {
    let Some(rest) = key.strip_prefix('%') else {
        return Some(key.to_string());
    };
    let (var, rest) = rest.split_once('%')?;
    if !var.eq_ignore_ascii_case("ZOCFILES") {
        return None;
    }
    let Files::Folder(data) = files else {
        return None;
    };
    let rest = rest.trim_start_matches(['\\', '/']);
    Some(
        data.join(rest.replace('\\', std::path::MAIN_SEPARATOR_STR))
            .display()
            .to_string(),
    )
}

/// A serial line: `[12]COM3:9600-8N1|<flags>|<break>…`; the port is
/// `connectto` (or the one in the options).
fn serial(name: &str, connectto: Option<&str>, options: &str, left: &mut Left) -> SessionSettings {
    let body = options.split_once(']').map_or(options, |(_, b)| b);
    let mut parts = body.split('|');
    let line = parts.next().unwrap_or("");
    let flags: u32 = parts
        .next()
        .and_then(|f| f.trim().parse().ok())
        .unwrap_or(0);
    let (port, line) = line.rsplit_once(':').unwrap_or(("", line));
    let (speed, format) = line.split_once('-').unwrap_or((line, ""));
    let mut format = format.chars();
    let data_bits = format.next().and_then(|c| c.to_digit(10)).map(|d| d as u8);
    let parity = match format.next() {
        Some('O') => Some(Parity::Odd),
        Some('E') => Some(Parity::Even),
        _ => None,
    };
    let stop_bits: String = format.collect();
    let port = connectto
        .map(str::to_string)
        .or_else(|| (!port.is_empty()).then(|| port.to_string()));
    let flow = if flags & RTS_CTS != 0 {
        Some(FlowControl::Hardware)
    } else if flags & XON_XOFF != 0 {
        Some(FlowControl::Software)
    } else {
        if flags & DSR_DTR != 0 {
            left.dsr_dtr.push(name.to_string());
        }
        None
    };
    SessionSettings {
        protocol: Some(Protocol::Serial),
        serial_port: port,
        baud_rate: speed
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|&b| b > 0 && b != crate::DEFAULT_BAUD_RATE),
        data_bits: data_bits.filter(|&b| (5..8).contains(&b)),
        parity,
        stop_bits: (stop_bits == "2").then_some(2),
        flow_control: flow,
        ..SessionSettings::default()
    }
}

/// How many entries a `HostDirectory.zhd` has, for the list of what is on
/// this computer.
pub fn count(path: &Path) -> usize {
    std::fs::read(path)
        .map(|b| {
            decode_text(&b)
                .lines()
                .filter(|l| l.trim() == "[HOST]")
                .count()
        })
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fictional entries in the layout of ZOC 8.
    const ZHD: &str = "ZOC8.03.2 // HOST DIRECTORY C:\\Users\\someone\\Documents\\ZOC8 Files\\Options\\HostDirectory.zhd\r
\r
# LAST WRITTEN 2026-01-01 10:00:00\r
\r
[HOSTDIRECTORY]\r
Flags=0\r
NumSections=2\r
// Section#<number>=name\r
Section#0=Main\r
Section#1=Lab\r
// Folder#<handle>=section.parent|name\r
Folder#100=1.0|Core\r
Folder#101=1.100|Consoles\r
\r
[HOST]\r
section=1\r
folder=100\r
handle=1\r
name=\"core sw\"\r
connectto=\"192.0.2.10:2222\"\r
deviceid=9\r
deviceopts=\"-[9]{v2}|nopts=0,0,1,0,1,1,0,0|proxy=inactive://|bopts={keepalive}\"\r
username=\"netops\"\r
password=\"\"\r
authfile=\"%ZOCFILES%\\ssh\\id_lab\"\r
script=\"\"\r
waitsend=\"\"\r
learn=no\r
optfile=\"Standard.zoc\"\r
memo=\"Core switch\"\r
\r
[HOST]\r
section=1\r
folder=100\r
handle=2\r
name=\"router\"\r
connectto=\"192.0.2.20:23\"\r
deviceid=3\r
deviceopts=\"-[3]2048:10023|*|*|*|*|\"\r
username=\"admin\"\r
password=\"x\"\r
learn=yes\r
optfile=\"Standard.zoc\"\r
\r
[HOST]\r
section=1\r
folder=101\r
handle=3\r
name=\"COM3 7E2\"\r
connectto=\"COM3\"\r
deviceid=12\r
deviceopts=\"[12]COM3:115200-7E2|65|250<>\"\r
optfile=\"Standard.zoc\"\r
\r
[HOST]\r
section=0\r
folder=0\r
handle=4\r
name=\"by the profile\"\r
connectto=\"192.0.2.30\"\r
deviceid=-1\r
deviceopts=\"-\"\r
authfile=\"C:\\keys\\lab.ppk\"\r
optfile=\"Standard.zoc\"\r
\r
[HOST]\r
section=0\r
folder=0\r
handle=5\r
name=\"modem\"\r
connectto=\"5551234\"\r
deviceid=1\r
optfile=\"Standard.zoc\"\r
";

    const PROFILE: &str = "// SESSION PROFILE: DEVICE\r
ActiveDevice=9\r
DeviceOpts#09=\"[9]{v2}|nopts=0,0,1,0,1,1,0,0|proxy=socks5://192.0.2.99:1080|bopts={keepalive}\"\r
DeviceOpts#12=\"[12]:9600-8N1|112|250<>\"\r
DeviceOpts#13=EOL\r
";

    fn known_hosts() -> String {
        format!("192.0.2.10 ssh-ed25519 {}\n", crate::hostkeys::tests::ED)
    }

    fn session<'a>(r: &'a Report, name: &str) -> &'a Imported {
        r.sessions
            .iter()
            .find(|s| s.name == name)
            .unwrap_or_else(|| panic!("{name} not imported"))
    }

    #[test]
    fn reads_a_host_directory() {
        let dir = tempfile::tempdir().unwrap();
        let options = dir.path().join("ZOC8 Files").join("Options");
        std::fs::create_dir_all(&options).unwrap();
        let path = options.join("HostDirectory.zhd");
        std::fs::write(&path, ZHD).unwrap();
        std::fs::write(options.join("Standard.zoc"), PROFILE).unwrap();
        let ssh = dir.path().join("ZOC8 Files").join("ssh");
        std::fs::create_dir_all(&ssh).unwrap();
        std::fs::write(ssh.join("known_hosts"), known_hosts()).unwrap();
        assert_eq!(count(&path), 5);
        let r = parse_file(&path).unwrap();
        assert_eq!(r.known_hosts.len(), 1);

        let sw = session(&r, "core sw");
        assert_eq!(sw.folder, ["Lab", "Core"]);
        let s = &sw.settings;
        assert_eq!(s.protocol, None, "SSH");
        assert_eq!(s.host.as_deref(), Some("192.0.2.10"));
        assert_eq!(s.port, Some(2222));
        assert_eq!(s.username.as_deref(), Some("netops"));
        assert_eq!(s.description.as_deref(), Some("Core switch"));
        let key = s.identity_file.as_deref().unwrap();
        assert!(
            key.starts_with(&dir.path().join("ZOC8 Files").display().to_string())
                && key.ends_with("id_lab"),
            "{key}"
        );

        let router = &session(&r, "router").settings;
        assert_eq!(router.protocol, Some(Protocol::Telnet));
        assert_eq!(router.port, None, "the Telnet port");
        assert_eq!(router.username.as_deref(), Some("admin"));

        let console = session(&r, "COM3 7E2");
        assert_eq!(console.folder, ["Lab", "Core", "Consoles"]);
        let c = &console.settings;
        assert_eq!(c.protocol, Some(Protocol::Serial));
        assert_eq!(c.serial_port.as_deref(), Some("COM3"));
        assert_eq!(c.baud_rate, Some(115_200));
        assert_eq!(c.data_bits, Some(7));
        assert_eq!(c.parity, Some(Parity::Even));
        assert_eq!(c.stop_bits, Some(2));
        assert_eq!(c.flow_control, Some(FlowControl::Hardware));

        // deviceid -1: the profile's connection (SSH); options starting with
        // `-` (not ZOC's "Override session profile settings"): the
        // profile's (a proxy, for both SSH entries).
        let by_profile = session(&r, "by the profile");
        assert_eq!(by_profile.folder, ["Main"]);
        assert_eq!(by_profile.settings.protocol, None, "SSH");
        assert_eq!(by_profile.settings.host.as_deref(), Some("192.0.2.30"));
        assert_eq!(by_profile.settings.identity_file, None, "a .ppk key");

        assert_eq!(r.sessions.len(), 4);
        assert_eq!(r.skipped.len(), 1, "the modem");
        let notes = r.notes.join("\n");
        assert!(notes.contains("1 saved password"), "{notes}");
        assert!(notes.contains("1 session(s) use a PuTTY key"), "{notes}");
        assert!(
            notes.contains("1 session(s) log in with a ZOC script"),
            "{notes}"
        );
        assert!(
            notes.contains("2 session(s) connect through a proxy"),
            "{notes}"
        );
    }

    #[test]
    fn reads_an_export() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ZocExportedConfiguration.zcfg");
        crate::archive::write_test_archive(
            &path,
            &[
                (".ZocFiles", b""),
                ("Options/HostDirectory.zhd", ZHD.as_bytes()),
                (
                    "Options/HostDirectory.zhd.v8.01.1.bak",
                    b"[HOST]\r\nname=\"old\"\r\n",
                ),
                ("Options/Standard.zoc", PROFILE.as_bytes()),
                ("ssh/id_lab", b"not read"),
                ("ssh/known_hosts", known_hosts().as_bytes()),
            ],
        );
        assert_eq!(
            parse_file(&path).unwrap().known_hosts,
            [format!(
                "192.0.2.10 ssh-ed25519 {}",
                crate::hostkeys::tests::ED
            )]
        );
        assert_eq!(zcfg_count(&path), 5);
        let r = parse_file(&path).unwrap();
        assert_eq!(r.sessions.len(), 4);
        assert_eq!(session(&r, "core sw").folder, ["Lab", "Core"]);
        // The profile came from the export: SSH, with its proxy.
        assert_eq!(session(&r, "by the profile").settings.protocol, None);
        let s = &session(&r, "core sw").settings;
        assert_eq!(s.identity_file, None, "the key is in the export");
        let notes = r.notes.join("\n");
        assert!(
            notes.contains("1 session(s) use a key kept in ZOC's folder"),
            "{notes}"
        );
        assert!(
            notes.contains("2 session(s) connect through a proxy"),
            "{notes}"
        );

        let empty = dir.path().join("other.zcfg");
        crate::archive::write_test_archive(&empty, &[("Options/Standard.zoc", b"")]);
        assert!(parse_file(&empty).is_err());
    }

    #[test]
    fn serial_flags_and_addresses() {
        let mut left = Left::default();
        let flow = |opts: &str, left: &mut Left| serial("x", Some("COM3"), opts, left).flow_control;
        assert_eq!(flow("[12]COM3:9600-8N1|64|250<>", &mut left), None);
        assert_eq!(
            flow("[12]COM3:9600-8N1|66|250<>", &mut left),
            Some(FlowControl::Software)
        );
        assert_eq!(
            flow("[12]COM3:9600-8N1|97|250<>", &mut left),
            Some(FlowControl::Hardware)
        );
        assert_eq!(flow("[12]COM3:9600-8N1|84|250<>", &mut left), None);
        assert_eq!(left.dsr_dtr, ["x"]);
        let s = serial("y", None, "[12]COM4:9600-8N1|112|250<>", &mut left);
        assert_eq!(s.serial_port.as_deref(), Some("COM4"));
        assert_eq!(s.baud_rate, None, "9600 is the default");
        assert_eq!(s.data_bits, None, "8 is the default");

        assert_eq!(host_port("h:22"), (Some("h".into()), Some(22)));
        assert_eq!(host_port("h"), (Some("h".into()), None));
        assert_eq!(
            host_port("[2001:db8::1]:2222"),
            (Some("2001:db8::1".into()), Some(2222))
        );
        assert_eq!(host_port("2001:db8::1"), (Some("2001:db8::1".into()), None));
        assert_eq!(host_port(""), (None, None));
        assert_eq!(key_path("%ZOC%\\x", &Files::InExport), None);
        assert_eq!(
            key_path("C:\\k\\id", &Files::InExport).as_deref(),
            Some("C:\\k\\id")
        );
    }
}
