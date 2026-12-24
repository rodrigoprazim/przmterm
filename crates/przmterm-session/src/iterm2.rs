//! iTerm2's profiles: the JSON of *Settings › Profiles › Other Actions ›
//! Save All Profiles as JSON* (or a Dynamic Profiles file), or its
//! preferences (`com.googlecode.iterm2.plist`, the profiles under
//! `New Bookmarks`). A profile that runs `ssh` (*Command*, or the *SSH*
//! choice, which keeps only its arguments) becomes a session; its first
//! tag is its folder (`a/b` folders in folders). The rest (a shell, any
//! other command) are not sessions and are left out.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::securecrt::{Imported, MAX_SCROLLBACK, Report, clean_name};

/// The most a file is read.
const MAX_SIZE: u64 = 64 * 1024 * 1024;

fn read(path: &Path) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(MAX_SIZE).read_to_end(&mut bytes))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(bytes)
}

/// A property list's value as JSON's.
fn plist_to_json(value: plist::Value) -> Value {
    match value {
        plist::Value::Array(items) => Value::Array(items.into_iter().map(plist_to_json).collect()),
        plist::Value::Dictionary(dict) => Value::Object(
            dict.into_iter()
                .map(|(k, v)| (k, plist_to_json(v)))
                .collect(),
        ),
        plist::Value::Boolean(b) => Value::Bool(b),
        plist::Value::String(s) => Value::String(s),
        plist::Value::Real(r) => serde_json::Number::from_f64(r).map_or(Value::Null, Value::Number),
        plist::Value::Integer(i) => i
            .as_signed()
            .map(Value::from)
            .or_else(|| i.as_unsigned().map(Value::from))
            .unwrap_or(Value::Null),
        _ => Value::Null,
    }
}

/// The profiles in a file: an object with `Profiles` (JSON) or `New
/// Bookmarks` (the preferences), a list of profiles, or one profile.
fn profiles(bytes: &[u8]) -> Result<Vec<Value>, String> {
    let root = if bytes.starts_with(b"bplist") || bytes.trim_ascii_start().starts_with(b"<?xml") {
        plist::Value::from_reader(std::io::Cursor::new(bytes))
            .map(plist_to_json)
            .map_err(|e| format!("not a property list: {e}"))?
    } else {
        serde_json::from_slice(bytes).map_err(|e| format!("not iTerm2's JSON: {e}"))?
    };
    Ok(match root {
        Value::Array(list) => list,
        Value::Object(mut map) => match map
            .remove("Profiles")
            .or_else(|| map.remove("New Bookmarks"))
        {
            Some(Value::Array(list)) => list,
            _ if map.contains_key("Guid") => vec![Value::Object(map)],
            _ => Vec::new(),
        },
        _ => Vec::new(),
    })
}

fn text<'a>(profile: &'a Value, key: &str) -> Option<&'a str> {
    profile.get(key).and_then(Value::as_str).map(str::trim)
}

/// The `ssh` command line a profile runs, if it runs one.
fn ssh_command(profile: &Value) -> Option<String> {
    let command = text(profile, "Command")?;
    match text(profile, "Custom Command")? {
        // The SSH choice: the arguments alone.
        "SSH" => Some(command.to_string()),
        "Yes" => {
            let first = crate::sshcmd::shell_words(command).into_iter().next()?;
            (first == "ssh" || first.ends_with("/ssh")).then(|| command.to_string())
        }
        _ => None,
    }
}

fn convert(profile: &Value, report: &mut Report) -> Option<Imported> {
    let name = text(profile, "Name").filter(|n| !n.is_empty())?;
    let command = ssh_command(profile)?;
    let Some(mut settings) = crate::sshcmd::parse(&command) else {
        report
            .skipped
            .push((name.to_string(), "its ssh command names no host".into()));
        return None;
    };
    // "Monaco 12": the font, then its size.
    if let Some((font, size)) = text(profile, "Normal Font").and_then(|f| f.rsplit_once(' ')) {
        settings.terminal.font = Some(font.to_string());
        settings.terminal.font_size = size.parse::<f32>().ok().map(|s| s.round() as u16);
    }
    let unlimited = profile
        .get("Unlimited Scrollback")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let lines = profile
        .get("Scrollback Lines")
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok());
    if unlimited || lines.is_some_and(|n| n > MAX_SCROLLBACK) {
        report.capped += 1;
        settings.terminal.scrollback = Some(MAX_SCROLLBACK);
    } else {
        settings.terminal.scrollback = lines.filter(|&n| n > 0);
    }
    settings.terminal.term_type = text(profile, "Terminal Type")
        .filter(|t| !t.is_empty() && *t != crate::DEFAULT_TERM_TYPE)
        .map(str::to_string);
    let folder = profile
        .get("Tags")
        .and_then(Value::as_array)
        .and_then(|tags| tags.iter().find_map(Value::as_str))
        .map(|tag| {
            tag.split('/')
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .map(clean_name)
                .collect()
        })
        .unwrap_or_default();
    Some(Imported {
        folder,
        name: clean_name(name),
        settings,
    })
}

/// The profiles in `bytes`, as sessions.
pub fn parse(bytes: &[u8]) -> Result<Report, String> {
    let mut report = Report::default();
    for profile in profiles(bytes)? {
        if let Some(imported) = convert(&profile, &mut report) {
            report.sessions.push(imported);
        }
    }
    Ok(report.finish())
}

pub fn parse_file(path: &Path) -> Result<Report, String> {
    parse(&read(path)?)
}

/// How many profiles in the file at `path` run `ssh`.
pub fn count(path: &Path) -> usize {
    read(path)
        .ok()
        .and_then(|b| profiles(&b).ok())
        .map_or(0, |list| {
            list.iter().filter(|p| ssh_command(p).is_some()).count()
        })
}

/// Whether the start of a file looks like iTerm2's profiles.
pub fn looks_like(head: &str) -> bool {
    head.contains("\"Profiles\"") && head.contains("\"Guid\"")
}

/// iTerm2's preferences, where its profiles are (macOS).
pub fn preferences() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join("Library/Preferences/com.googlecode.iterm2.plist"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fictional profiles in the layout of iTerm2's export (most of its
    /// many keys left out).
    const JSON: &str = r#"{
"Profiles": [
{
  "Name" : "Default",
  "Guid" : "00000000-0000-0000-0000-000000000001",
  "Custom Command" : "No",
  "Command" : "",
  "Tags" : []
},
{
  "Name" : "teste1",
  "Guid" : "00000000-0000-0000-0000-000000000002",
  "Custom Command" : "Yes",
  "Command" : "ssh przm-test@192.0.2.10",
  "Normal Font" : "Monaco 12",
  "Scrollback Lines" : 1000,
  "Terminal Type" : "xterm-256color",
  "Tags" : ["teste"]
},
{
  "Name" : "teste2",
  "Guid" : "00000000-0000-0000-0000-000000000003",
  "Custom Command" : "SSH",
  "Command" : "-p 2222 przm-test@192.0.2.11",
  "Unlimited Scrollback" : true,
  "Terminal Type" : "vt100",
  "Tags" : ["lab/north", "other"]
},
{
  "Name" : "monitor",
  "Guid" : "00000000-0000-0000-0000-000000000004",
  "Custom Command" : "Yes",
  "Command" : "htop"
}
]
}"#;

    #[test]
    fn ssh_profiles_become_sessions_in_their_first_tag() {
        let report = parse(JSON.as_bytes()).unwrap();
        assert_eq!(report.sessions.len(), 2);
        let one = &report.sessions[0];
        assert_eq!(one.name, "teste1");
        assert_eq!(one.folder, ["teste"]);
        assert_eq!(one.settings.host.as_deref(), Some("192.0.2.10"));
        assert_eq!(one.settings.username.as_deref(), Some("przm-test"));
        assert_eq!(one.settings.terminal.font.as_deref(), Some("Monaco"));
        assert_eq!(one.settings.terminal.font_size, Some(12));
        assert_eq!(one.settings.terminal.scrollback, Some(1000));
        assert_eq!(one.settings.terminal.term_type, None);
        let two = &report.sessions[1];
        assert_eq!(two.folder, ["lab", "north"]);
        assert_eq!(two.settings.port, Some(2222));
        assert_eq!(two.settings.terminal.scrollback, Some(MAX_SCROLLBACK));
        assert_eq!(two.settings.terminal.term_type.as_deref(), Some("vt100"));
        assert!(report.skipped.is_empty(), "{:?}", report.skipped);
    }

    #[test]
    fn the_preferences_hold_the_same_profiles() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("com.googlecode.iterm2.plist");
        let profiles: Value = serde_json::from_str(JSON).unwrap();
        let mut dict = plist::Dictionary::new();
        let list: Vec<plist::Value> = profiles["Profiles"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| {
                let mut d = plist::Dictionary::new();
                for (k, v) in p.as_object().unwrap() {
                    let v = match v {
                        Value::String(s) => plist::Value::String(s.clone()),
                        Value::Number(n) => plist::Value::Integer(n.as_i64().unwrap().into()),
                        Value::Bool(b) => plist::Value::Boolean(*b),
                        Value::Array(a) => plist::Value::Array(
                            a.iter()
                                .map(|t| plist::Value::String(t.as_str().unwrap().into()))
                                .collect(),
                        ),
                        _ => continue,
                    };
                    d.insert(k.clone(), v);
                }
                plist::Value::Dictionary(d)
            })
            .collect();
        dict.insert("New Bookmarks".into(), plist::Value::Array(list));
        plist::Value::Dictionary(dict)
            .to_file_binary(&path)
            .unwrap();
        assert_eq!(count(&path), 2);
        assert_eq!(parse_file(&path).unwrap().sessions.len(), 2);
        assert!(looks_like(JSON));
    }
}
