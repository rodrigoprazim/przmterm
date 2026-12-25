//! A Royal TSX (macOS) or Royal TS (Windows) document, `.rtsz`: XML (as it
//! is saved, or compressed), with folders and connections linked by
//! `ParentID`. Terminal connections (`RoyalSSHConnection`: SSH, or Telnet
//! when `IsTelnetConnection`) become sessions in their folders; the
//! document's own `Connections` folder is not one, and what is in the
//! trash is left out. A document locked with a password cannot be read.

use std::collections::HashMap;
use std::path::Path;

use przmterm_core::Protocol;

use crate::SessionSettings;
use crate::securecrt::{Imported, Report, clean_name, decode_text};

/// The most a document (or what it unpacks to) is read.
const MAX_SIZE: u64 = 64 * 1024 * 1024;

/// The document's XML, unpacked when compressed (ZIP or gzip).
fn xml(path: &Path) -> Result<String, String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(MAX_SIZE).read_to_end(&mut bytes))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if bytes.starts_with(b"PK") {
        let mut archive = crate::archive::Archive::open(path)?;
        let (index, _) = archive
            .names()
            .into_iter()
            .next()
            .ok_or("the document is empty")?;
        bytes = archive.read(index, MAX_SIZE)?;
    } else if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut out = Vec::new();
        flate2::read::GzDecoder::new(bytes.as_slice())
            .take(MAX_SIZE)
            .read_to_end(&mut out)
            .map_err(|e| format!("the document could not be unpacked: {e}"))?;
        bytes = out;
    }
    Ok(decode_text(&bytes))
}

/// An object of the document: its kind (the element's name) and fields.
struct Object {
    kind: String,
    fields: HashMap<String, String>,
}

impl Object {
    fn get(&self, key: &str) -> Option<&str> {
        self.fields
            .get(key)
            .map(|v| v.trim())
            .filter(|v| !v.is_empty())
    }

    fn is(&self, key: &str) -> bool {
        self.get(key)
            .is_some_and(|v| v.eq_ignore_ascii_case("true"))
    }
}

fn objects(xml: &str) -> Result<Vec<Object>, String> {
    let xml = xml.trim_start_matches('\u{feff}');
    let doc = roxmltree::Document::parse(xml).map_err(|e| format!("not valid XML: {e}"))?;
    let root = doc.root_element();
    if !root.tag_name().name().starts_with("RTS") {
        return Err("not a Royal TS document".into());
    }
    Ok(root
        .children()
        .filter(roxmltree::Node::is_element)
        .map(|node| Object {
            kind: node.tag_name().name().to_string(),
            fields: node
                .children()
                .filter(roxmltree::Node::is_element)
                .map(|f| {
                    (
                        f.tag_name().name().to_string(),
                        f.text().unwrap_or("").to_string(),
                    )
                })
                .collect(),
        })
        .collect())
}

/// The document read: objects by ID.
struct Document {
    objects: Vec<Object>,
    by_id: HashMap<String, usize>,
}

impl Document {
    fn new(objects: Vec<Object>) -> Self {
        let by_id = objects
            .iter()
            .enumerate()
            .filter_map(|(i, o)| o.get("ID").map(|id| (id.to_string(), i)))
            .collect();
        Document { objects, by_id }
    }

    fn parent(&self, object: &Object) -> Option<&Object> {
        object
            .get("ParentID")
            .and_then(|id| self.by_id.get(id))
            .map(|&i| &self.objects[i])
    }

    /// The folders from the document down to `object`; `None` when it is
    /// in the trash.
    fn folders(&self, object: &Object) -> Option<Vec<String>> {
        let mut names = Vec::new();
        let mut at = self.parent(object);
        let mut steps = 0;
        while let Some(o) = at {
            steps += 1;
            if steps > 64 {
                break;
            }
            match o.kind.as_str() {
                "RoyalTrash" => return None,
                "RoyalFolder" => {
                    let top = self.parent(o).is_some_and(|p| p.kind == "RoyalDocument");
                    let name = o.get("Name").unwrap_or("");
                    // The document's own Connections folder.
                    if !(top && name == "Connections") {
                        names.push(clean_name(name));
                    }
                }
                _ => {}
            }
            at = self.parent(o);
        }
        names.reverse();
        Some(names)
    }

    /// The user name: the connection's, or (when it takes the parent's)
    /// the nearest folder's that has its own.
    fn username(&self, object: &Object) -> Option<String> {
        let mut at = Some(object);
        for _ in 0..64 {
            let o = at?;
            if !o.is("CredentialFromParent") {
                return o.get("CredentialUsername").map(str::to_string);
            }
            at = self.parent(o);
        }
        None
    }
}

/// What kind of connection an element is, for the reason it is left out.
fn kind_name(kind: &str) -> String {
    kind.trim_start_matches("Royal")
        .trim_end_matches("Connection")
        .to_string()
}

fn convert(doc: &Document, report: &mut Report) {
    for object in &doc.objects {
        if !object.kind.ends_with("Connection") {
            continue;
        }
        let Some(folder) = doc.folders(object) else {
            continue;
        };
        if object.is("IsConnectionTemplate") {
            continue;
        }
        let name = object.get("Name").unwrap_or("Connection").to_string();
        if object.kind != "RoyalSSHConnection" {
            report.skipped.push((
                name,
                format!("{} connections are not supported", kind_name(&object.kind)),
            ));
            continue;
        }
        if object.is("IsSerialPortConnection") {
            report
                .skipped
                .push((name, "serial connections are not read yet".into()));
            continue;
        }
        let telnet = object.is("IsTelnetConnection");
        let default_port = if telnet { 23 } else { 22 };
        let mut s = SessionSettings {
            protocol: telnet.then_some(Protocol::Telnet),
            host: object.get("URI").map(str::to_string),
            port: object
                .get("Port")
                .and_then(|p| p.parse::<u16>().ok())
                .filter(|&p| p != default_port && p != 0),
            username: doc.username(object),
            description: object.get("Description").map(str::to_string),
            ..SessionSettings::default()
        };
        if !telnet {
            s.identity_file = object
                .get("PrivateKeyPath")
                .or_else(|| object.get("CredentialKeyFile"))
                .map(crate::sshconfig::expand_home);
        }
        if object.get("CredentialPassword").is_some() {
            report.passwords += 1;
        }
        report.sessions.push(Imported {
            folder,
            name: clean_name(&name),
            settings: s,
        });
    }
}

pub fn parse_xml(xml: &str) -> Result<Report, String> {
    let doc = Document::new(objects(xml)?);
    let mut report = Report::default();
    convert(&doc, &mut report);
    Ok(report.finish())
}

pub fn parse_file(path: &Path) -> Result<Report, String> {
    parse_xml(&xml(path)?)
}

/// How many connections the document at `path` has (any kind, outside the
/// trash).
pub fn count(path: &Path) -> usize {
    parse_file(path).map_or(0, |r| r.sessions.len() + r.skipped.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fictional document in the layout Royal TSX saves (most fields
    /// left out).
    const DOC: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<RTSZDocument>
  <RoyalDocument><ID>doc</ID><Name>przm-teste</Name></RoyalDocument>
  <RoyalTrash><ID>trash</ID><Name>Trashcan</Name><ParentID>doc</ParentID></RoyalTrash>
  <RoyalFolder><ID>conn</ID><Name>Connections</Name><ParentID>doc</ParentID></RoyalFolder>
  <RoyalFolder>
    <ID>lab</ID><Name>Lab</Name><ParentID>conn</ParentID>
    <CredentialUsername>lab-user</CredentialUsername>
  </RoyalFolder>
  <RoyalFolder><ID>north</ID><Name>North</Name><ParentID>lab</ParentID>
    <CredentialFromParent>True</CredentialFromParent></RoyalFolder>
  <RoyalSSHConnection>
    <ID>a</ID><Name>teste1</Name><ParentID>lab</ParentID>
    <URI>192.0.2.10</URI><Port>22</Port>
    <IsTelnetConnection>False</IsTelnetConnection>
    <CredentialFromParent>False</CredentialFromParent>
    <CredentialUsername>przm-test</CredentialUsername>
    <CredentialPassword />
    <Description>Core switch</Description>
  </RoyalSSHConnection>
  <RoyalSSHConnection>
    <ID>b</ID><Name>teste2</Name><ParentID>north</ParentID>
    <URI>192.0.2.11</URI><Port>2222</Port>
    <CredentialFromParent>True</CredentialFromParent>
    <PrivateKeyPath>~/.ssh/id_test</PrivateKeyPath>
  </RoyalSSHConnection>
  <RoyalSSHConnection>
    <ID>c</ID><Name>old-router</Name><ParentID>conn</ParentID>
    <URI>192.0.2.12</URI><Port>23</Port>
    <IsTelnetConnection>True</IsTelnetConnection>
    <CredentialPassword>c2VjcmV0</CredentialPassword>
  </RoyalSSHConnection>
  <RoyalSSHConnection>
    <ID>d</ID><Name>deleted</Name><ParentID>trash</ParentID><URI>192.0.2.13</URI>
  </RoyalSSHConnection>
  <RoyalRDSConnection><ID>e</ID><Name>desktop</Name><ParentID>conn</ParentID></RoyalRDSConnection>
  <RoyalFolder><ID>cred</ID><Name>Credentials</Name><ParentID>doc</ParentID></RoyalFolder>
</RTSZDocument>"#;

    #[test]
    fn terminal_connections_become_sessions_in_their_folders() {
        let report = parse_xml(DOC).unwrap();
        let names: Vec<&str> = report.sessions.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["teste1", "teste2", "old-router"]);
        let one = &report.sessions[0];
        assert_eq!(one.folder, ["Lab"]);
        assert_eq!(one.settings.host.as_deref(), Some("192.0.2.10"));
        assert_eq!(one.settings.port, None);
        assert_eq!(one.settings.username.as_deref(), Some("przm-test"));
        assert_eq!(one.settings.description.as_deref(), Some("Core switch"));
        let two = &report.sessions[1];
        assert_eq!(two.folder, ["Lab", "North"]);
        assert_eq!(two.settings.port, Some(2222));
        // From the parent: North takes Lab's.
        assert_eq!(two.settings.username.as_deref(), Some("lab-user"));
        assert!(
            two.settings
                .identity_file
                .as_deref()
                .unwrap()
                .ends_with("id_test")
        );
        let three = &report.sessions[2];
        assert!(three.folder.is_empty());
        assert_eq!(three.settings.protocol, Some(Protocol::Telnet));
        assert_eq!(three.settings.port, None);
        assert_eq!(report.skipped.len(), 1);
        assert!(report.skipped[0].1.contains("RDS"));
        assert!(report.notes.join(" ").contains("1 saved password"));
    }

    #[test]
    fn a_compressed_document_is_unpacked() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("doc.rtsz");
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gz.write_all(DOC.as_bytes()).unwrap();
        std::fs::write(&path, gz.finish().unwrap()).unwrap();
        assert_eq!(count(&path), 4);
        let zip = dir.path().join("zipped.rtsz");
        crate::archive::write_test_archive(&zip, &[("doc.rtsx", DOC.as_bytes())]);
        assert_eq!(parse_file(&zip).unwrap().sessions.len(), 3);
    }
}
