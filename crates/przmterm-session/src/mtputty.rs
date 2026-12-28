//! MTPuTTY's servers, `mtputty.xml` (`%APPDATA%\TTYPlus` on Windows): the
//! tree under `<Servers><Putty>`, where a `Node` of type 0 is a folder and
//! one of type 1 a server. A server has its host, port, user name, the kind
//! of connection, PuTTY's command line (`CLParams`, read for a port, a key
//! file, port forwards and X11) and the lines of its script. The sessions
//! MTPuTTY lists from PuTTY's own saved sessions are not in this file: the
//! PuTTY import reads those.

use std::path::Path;

use przmterm_core::Protocol;
use przmterm_core::forward::Forward;
use przmterm_core::serial::{FlowControl, Parity};

use crate::SessionSettings;
use crate::securecrt::{Imported, Report, clean_name, decode_text};

/// The most of the file that is read.
const MAX_SIZE: u64 = 16 * 1024 * 1024;

/// The saved session a server takes nothing from.
const DEFAULT_SESSION: &str = "Default Settings";

/// Whether `head` (the start of a file) is MTPuTTY's: its `mtputty.xml`,
/// or servers exported from it, which start at `<Servers><Putty>`.
pub fn looks_like(head: &str) -> bool {
    if head.contains("<MTPutty") {
        return true;
    }
    // The export: its first element is <Servers>, and <Putty> in it.
    let body = head.trim_start_matches('\u{feff}').trim_start();
    let body = match body.strip_prefix("<?xml") {
        Some(rest) => rest.split_once("?>").map_or("", |(_, b)| b).trim_start(),
        None => body,
    };
    body.starts_with("<Servers>") && body.contains("<Putty")
}

/// The text of a node's child element, trimmed; `None` when empty.
fn field<'a>(node: roxmltree::Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.children()
        .find(|c| c.has_tag_name(name))
        .and_then(|c| c.text())
        .map(str::trim)
        .filter(|t| !t.is_empty())
}

/// A server's kind of connection: MTPuTTY numbers PuTTY's in its order,
/// from 1 (Raw, Telnet, Rlogin, SSH, Serial); 0 leaves it to the command
/// line or the saved session.
#[derive(PartialEq)]
enum Kind {
    Ssh,
    Telnet,
    Serial,
    /// Not imported, with the reason.
    Other(&'static str),
}

fn kind(con_type: Option<&str>, words: &[String]) -> Kind {
    let flag = |f: &str| words.iter().any(|w| w == f);
    match con_type.and_then(|t| t.parse::<u32>().ok()).unwrap_or(0) {
        4 => Kind::Ssh,
        2 => Kind::Telnet,
        1 => Kind::Other("Raw connections are not supported"),
        3 => Kind::Other("Rlogin connections are not supported"),
        5 => Kind::Serial,
        _ if flag("-telnet") => Kind::Telnet,
        _ if flag("-raw") => Kind::Other("Raw connections are not supported"),
        _ if flag("-rlogin") => Kind::Other("Rlogin connections are not supported"),
        _ if flag("-serial") => Kind::Serial,
        _ => Kind::Ssh,
    }
}

/// What a server's PuTTY command line adds: port, user name, key file,
/// port forwards, X11; and whether it carries a password (`-pw`) or names
/// a saved session (`-load`), and the serial settings (`-sercfg`).
struct CommandLine {
    password: bool,
    load: Option<String>,
    serial: Option<String>,
}

fn command_line(
    words: &[String],
    s: &mut SessionSettings,
    forwards: &mut Vec<Forward>,
) -> CommandLine {
    let mut out = CommandLine {
        password: false,
        load: None,
        serial: None,
    };
    let mut i = 0;
    while i < words.len() {
        let word = words[i].as_str();
        let next = words.get(i + 1).map(String::as_str);
        // `-L8080:host:80` as well as `-L 8080:host:80`.
        let (flag, attached) = match word.get(..2) {
            Some(f @ ("-L" | "-R" | "-D")) if word.len() > 2 => (f, Some(&word[2..])),
            _ => (word, None),
        };
        match flag {
            "-P" => {
                if let Some(p) = next {
                    crate::sshcmd::option('p', p, s, forwards);
                }
                i += 1;
            }
            "-l" => {
                if s.username.is_none()
                    && let Some(u) = next
                {
                    s.username = Some(u.to_string());
                }
                i += 1;
            }
            "-i" => {
                if let Some(key) = next {
                    crate::sshcmd::option('i', key, s, forwards);
                }
                i += 1;
            }
            "-L" | "-R" | "-D" => {
                if let Some(value) = attached.or(next) {
                    let letter = flag.chars().nth(1).unwrap_or('L');
                    crate::sshcmd::option(letter, value, s, forwards);
                }
                if attached.is_none() {
                    i += 1;
                }
            }
            "-X" => s.x11_forwarding = Some(true),
            "-pw" => {
                out.password = true;
                i += 1;
            }
            "-load" => {
                out.load = next.map(str::to_string);
                i += 1;
            }
            // Flags with a value that PrzmTerm takes from elsewhere or
            // does not have.
            "-sercfg" => {
                out.serial = next.map(str::to_string);
                i += 1;
            }
            "-m" | "-proxycmd" | "-hostkey" | "-pwfile" | "-sessionlog" | "-sshlog"
            | "-sshrawlog" | "-loghost" => i += 1,
            _ => {}
        }
        i += 1;
    }
    out
}

/// PuTTY's `-sercfg`, such as `115200,8,n,1,N`: in any order, a speed,
/// data bits (5 to 9), stop bits (1, 1.5, 2), parity (n, o, e, m, s) and
/// flow control (N, X, R, D). PrzmTerm's defaults are left unset.
fn serial_config(config: &str, s: &mut SessionSettings) {
    for item in config.split(',').map(str::trim) {
        match item {
            "5" | "6" | "7" => s.data_bits = item.parse().ok(),
            "8" | "9" => {}
            "1" | "1.5" => {}
            "2" => s.stop_bits = Some(2),
            "o" => s.parity = Some(Parity::Odd),
            "e" => s.parity = Some(Parity::Even),
            "n" | "m" | "s" => {}
            "X" => s.flow_control = Some(FlowControl::Software),
            "R" => s.flow_control = Some(FlowControl::Hardware),
            // None, and DSR/DTR (not a choice in PrzmTerm).
            "N" | "D" => {}
            _ => {
                s.baud_rate = item
                    .parse::<u32>()
                    .ok()
                    .filter(|&b| b != 0 && b != crate::DEFAULT_BAUD_RATE);
            }
        }
    }
}

fn convert(
    node: roxmltree::Node,
    folder: &mut Vec<String>,
    report: &mut Report,
    based: &mut Vec<String>,
) {
    for child in node.children().filter(|c| c.has_tag_name("Node")) {
        match child.attribute("Type") {
            Some("0") => {
                folder.push(clean_name(field(child, "DisplayName").unwrap_or("Folder")));
                convert(child, folder, report, based);
                folder.pop();
            }
            Some("1") => server(child, folder, report, based),
            _ => {}
        }
    }
}

fn server(node: roxmltree::Node, folder: &[String], report: &mut Report, based: &mut Vec<String>) {
    let name = field(node, "DisplayName")
        .or_else(|| field(node, "ServerName"))
        .unwrap_or("Server")
        .to_string();
    let words = field(node, "CLParams")
        .map(crate::sshcmd::shell_words)
        .unwrap_or_default();
    let kind = kind(field(node, "PuttyConType"), &words);
    if let Kind::Other(why) = kind {
        report.skipped.push((name, why.into()));
        return;
    }
    if kind == Kind::Serial {
        serial(node, &words, name, folder, report);
        return;
    }
    let telnet = kind == Kind::Telnet;
    let default_port = if telnet { 23 } else { 22 };
    let mut s = SessionSettings {
        protocol: telnet.then_some(Protocol::Telnet),
        host: field(node, "ServerName").map(str::to_string),
        username: field(node, "UserName").map(str::to_string),
        ..SessionSettings::default()
    };
    let mut forwards = Vec::new();
    let line = command_line(&words, &mut s, &mut forwards);
    // The field wins over the command line's -P.
    if let Some(port) = field(node, "Port").and_then(|p| p.parse::<u16>().ok())
        && port != 0
    {
        s.port = Some(port);
    }
    s.port = s.port.filter(|&p| p != default_port);
    if telnet {
        // Keys, forwards and X11 are SSH's.
        s.identity_file = None;
        s.x11_forwarding = None;
        forwards.clear();
    }
    if !forwards.is_empty() {
        s.forwards = Some(forwards);
    }
    if field(node, "Password").is_some() || line.password {
        report.passwords += 1;
    }
    let saved = field(node, "SavedSession")
        .map(str::to_string)
        .or(line.load)
        .filter(|n| n != DEFAULT_SESSION);
    if saved.is_some() {
        based.push(name.clone());
    }
    // The script: one line typed after an SSH login is a login command;
    // anything more is left for the user to set up.
    let lines = script(node);
    match lines.as_slice() {
        [] => {}
        [one] if !telnet => s.login_command = Some((*one).to_string()),
        _ => report.scripted.push(name.clone()),
    }
    report.sessions.push(Imported {
        folder: folder.to_vec(),
        name: clean_name(&name),
        settings: s,
    });
}

/// A serial server: its line (COM3) in the server name, as PuTTY's
/// `-serial COM3` takes it, and its settings in `-sercfg`. No user,
/// password or login command; a script is left for the user.
fn serial(
    node: roxmltree::Node,
    words: &[String],
    name: String,
    folder: &[String],
    report: &mut Report,
) {
    let mut s = SessionSettings {
        protocol: Some(Protocol::Serial),
        serial_port: field(node, "ServerName").map(str::to_string),
        ..SessionSettings::default()
    };
    let mut ignored = SessionSettings::default();
    if let Some(config) = command_line(words, &mut ignored, &mut Vec::new()).serial {
        serial_config(&config, &mut s);
    }
    if !script(node).is_empty() {
        report.scripted.push(name.clone());
    }
    report.sessions.push(Imported {
        folder: folder.to_vec(),
        name: clean_name(&name),
        settings: s,
    });
}

/// A server's script, its non-empty lines (`<L0>`, `<L1>`…).
fn script<'a>(node: roxmltree::Node<'a, '_>) -> Vec<&'a str> {
    node.children()
        .find(|c| c.has_tag_name("Script"))
        .map(|script| {
            script
                .children()
                .filter(roxmltree::Node::is_element)
                .filter_map(|l| l.text())
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_xml(xml: &str) -> Result<Report, String> {
    let xml = xml.trim_start_matches('\u{feff}');
    let doc = roxmltree::Document::parse(xml).map_err(|e| format!("not valid XML: {e}"))?;
    let root = doc.root_element();
    // mtputty.xml holds <Servers> with its settings; an export of the
    // servers is <Servers> alone.
    let servers = if root.has_tag_name("MTPutty") {
        root.children().find(|c| c.has_tag_name("Servers"))
    } else if root.has_tag_name("Servers") {
        Some(root)
    } else {
        return Err("not MTPuTTY's mtputty.xml or servers exported from it".into());
    };
    let mut report = Report::default();
    let mut based = Vec::new();
    if let Some(tree) = servers.and_then(|s| s.children().find(|c| c.has_tag_name("Putty"))) {
        convert(tree, &mut Vec::new(), &mut report, &mut based);
    }
    if !based.is_empty() {
        report.notes.push(format!(
            "{} server(s) take their other settings from a PuTTY saved session: import PuTTY's \
             sessions too for those.",
            based.len()
        ));
        report.details.push(format!(
            "based on a PuTTY saved session: {}",
            based.join(", ")
        ));
    }
    // MTPuTTY lets two servers of a folder have the same name: the
    // second one is imported as "name (2)", not taken for the first.
    let mut seen: std::collections::HashMap<(Vec<String>, String), usize> =
        std::collections::HashMap::new();
    for imported in &mut report.sessions {
        let n = seen
            .entry((imported.folder.clone(), imported.name.to_lowercase()))
            .or_insert(0);
        *n += 1;
        if *n > 1 {
            imported.name = format!("{} ({n})", imported.name);
        }
    }
    Ok(report.finish())
}

pub fn parse_file(path: &Path) -> Result<Report, String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(MAX_SIZE).read_to_end(&mut bytes))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    parse_xml(&decode_text(&bytes))
}

/// How many servers the file at `path` has (any kind).
pub fn count(path: &Path) -> usize {
    parse_file(path).map_or(0, |r| r.sessions.len() + r.skipped.len())
}

/// This user's `mtputty.xml` (Windows).
pub fn user_file() -> Option<std::path::PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    let file = dirs::config_dir()?.join("TTYPlus").join("mtputty.xml");
    file.is_file().then_some(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use przmterm_core::forward::ForwardKind;

    /// A fictional `mtputty.xml` in the layout MTPuTTY 1.7 saves (the
    /// global settings left out).
    const FILE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<MTPutty version="1.7">
  <Servers>
    <Putty>
      <Node Type="0" Expanded="1">
        <DisplayName>Lab</DisplayName>
        <Node Type="0" Expanded="1">
          <DisplayName>North</DisplayName>
          <Node Type="1">
            <SavedSession>Default Settings</SavedSession>
            <DisplayName>core-ssh</DisplayName>
            <ServerName>192.0.2.10</ServerName>
            <PuttyConType>4</PuttyConType>
            <Port>0</Port>
            <UserName>przm-user</UserName>
            <Password>bm90LWEtcmVhbC1wYXNzd29yZA==</Password>
            <CLParams>192.0.2.10 -l przm-user -ssh -i "C:\keys\test key.ppk" -L 8080:127.0.0.1:80 -D1080 -X</CLParams>
            <Script><L0>sudo su -</L0></Script>
          </Node>
        </Node>
        <Node Type="1">
          <SavedSession>Default Settings</SavedSession>
          <DisplayName>old-telnet</DisplayName>
          <ServerName>192.0.2.11</ServerName>
          <PuttyConType>2</PuttyConType>
          <Port>2323</Port>
          <UserName>przm-telnet</UserName>
          <CLParams>192.0.2.11 -l przm-telnet</CLParams>
          <Script><L0>enable</L0><L1>terminal length 0</L1></Script>
        </Node>
      </Node>
      <Node Type="1">
        <SavedSession>przm-base</SavedSession>
        <DisplayName>from-putty</DisplayName>
        <ServerName>192.0.2.12</ServerName>
        <PuttyConType>0</PuttyConType>
        <Port>0</Port>
        <CLParams>192.0.2.12 -P 2222 -pw x</CLParams>
      </Node>
      <Node Type="1">
        <DisplayName>console</DisplayName>
        <ServerName>COM3</ServerName>
        <PuttyConType>5</PuttyConType>
        <UserName>przm-user</UserName>
        <Password>bm90LWEtcmVhbC1wYXNzd29yZA==</Password>
        <CLParams>COM3 -serial -sercfg 115200,7,e,2,X</CLParams>
      </Node>
      <Node Type="1">
        <DisplayName>raw-port</DisplayName>
        <ServerName>192.0.2.13</ServerName>
        <PuttyConType>1</PuttyConType>
      </Node>
    </Putty>
  </Servers>
</MTPutty>"#;

    #[test]
    fn servers_become_sessions_in_their_folders() {
        let report = parse_xml(FILE).unwrap();
        let names: Vec<&str> = report.sessions.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["core-ssh", "old-telnet", "from-putty", "console"]);

        let ssh = &report.sessions[0];
        assert_eq!(ssh.folder, ["Lab", "North"]);
        let s = &ssh.settings;
        assert_eq!(s.protocol, None);
        assert_eq!(s.host.as_deref(), Some("192.0.2.10"));
        assert_eq!(s.port, None);
        assert_eq!(s.username.as_deref(), Some("przm-user"));
        assert!(
            s.identity_file
                .as_deref()
                .unwrap()
                .ends_with("test key.ppk")
        );
        assert_eq!(s.x11_forwarding, Some(true));
        assert_eq!(s.login_command.as_deref(), Some("sudo su -"));
        let f = s.forwards.as_ref().unwrap();
        assert_eq!(f.len(), 2);
        assert_eq!(
            (f[0].listen.as_str(), f[0].target.as_str()),
            ("8080", "127.0.0.1:80")
        );
        assert_eq!(f[1].kind, ForwardKind::Dynamic);

        let telnet = &report.sessions[1];
        assert_eq!(telnet.folder, ["Lab"]);
        assert_eq!(telnet.settings.protocol, Some(Protocol::Telnet));
        assert_eq!(telnet.settings.port, Some(2323));
        // Two lines: not a login command.
        assert_eq!(telnet.settings.login_command, None);

        let based = &report.sessions[2];
        assert!(based.folder.is_empty());
        assert_eq!(based.settings.port, Some(2222));

        let console = &report.sessions[3].settings;
        assert_eq!(console.protocol, Some(Protocol::Serial));
        assert_eq!(console.serial_port.as_deref(), Some("COM3"));
        assert_eq!(console.host, None);
        assert_eq!(console.username, None);
        assert_eq!(console.baud_rate, Some(115_200));
        assert_eq!(console.data_bits, Some(7));
        assert_eq!(console.parity, Some(Parity::Even));
        assert_eq!(console.stop_bits, Some(2));
        assert_eq!(console.flow_control, Some(FlowControl::Software));

        assert_eq!(report.skipped.len(), 1);
        assert!(report.skipped[0].1.contains("Raw"));
        let notes = report.notes.join(" ");
        assert!(notes.contains("2 saved password"), "{notes}");
        assert!(notes.contains("PuTTY saved session"), "{notes}");
        // The Telnet server's two lines and the serial one's none.
        assert!(notes.contains("1 session(s) with logon actions"), "{notes}");
        assert_eq!(notes.matches("logon actions").count(), 1, "{notes}");
    }

    #[test]
    fn another_file_is_refused_and_an_empty_one_is_empty() {
        assert!(parse_xml("<SessionData version=\"1.0\"><Sessions/></SessionData>").is_err());
        let report =
            parse_xml("<MTPutty version=\"1.7\"><Servers><Putty/></Servers></MTPutty>").unwrap();
        assert!(report.sessions.is_empty());
        assert!(looks_like(
            "<?xml version=\"1.0\"?>\n<MTPutty version=\"1.7\">"
        ));
    }

    #[test]
    fn servers_exported_from_it_are_read_as_well() {
        // The export is <Servers> alone, without <MTPutty> and its settings.
        let start = FILE.find("<Servers>").unwrap();
        let end = FILE.find("</Servers>").unwrap() + "</Servers>".len();
        let export = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n{}",
            &FILE[start..end]
        );
        assert!(looks_like(&export));
        let report = parse_xml(&export).unwrap();
        assert_eq!(report.sessions.len(), 4);
        assert_eq!(report.sessions[0].folder, ["Lab", "North"]);
        // Another program's <Servers> is not taken for it.
        assert!(!looks_like(
            "<?xml version=\"1.0\"?>\n<Servers><Server/></Servers>"
        ));
    }

    #[test]
    fn two_servers_of_a_folder_with_one_name_are_both_imported() {
        let server = r#"<Node Type="1"><DisplayName>twin</DisplayName><ServerName>192.0.2.20</ServerName><PuttyConType>4</PuttyConType></Node>"#;
        let xml = format!(
            "<MTPutty version=\"1.7\"><Servers><Putty>{server}{server}</Putty></Servers></MTPutty>"
        );
        let report = parse_xml(&xml).unwrap();
        let names: Vec<&str> = report.sessions.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["twin", "twin (2)"]);
    }
}
