//! The scripts folder (`<config>/scripts`): its scripts (`.rhai` files), in
//! folders of any depth like the sessions, read as a tree, and the changes
//! the script manager makes to them. Folders are made, renamed, moved and
//! deleted with the same functions as session folders
//! ([`crate::create_folder`], [`crate::rename_folder`],
//! [`crate::move_folder`], [`crate::delete_folder`]).
//!
//! Buttons and logon scripts name a script by its path under the scripts
//! folder (its *reference*), such as `Nokia/ont-status.rhai`.
//!
//! Colours of scripts and folders are kept in [`COLORS_FILE`] in the
//! scripts folder, by reference (a folder's ends with `/`), so the scripts
//! stay plain Rhai.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{SCRIPTS_DIR, SessionError, validate_name};

/// File extension of scripts.
pub const EXTENSION: &str = "rhai";
/// The colours of scripts and their folders, in the scripts folder.
pub const COLORS_FILE: &str = ".colors.toml";

/// A folder of scripts, and the folders in it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScriptFolder {
    /// Empty for the scripts folder itself.
    pub name: String,
    pub dir: PathBuf,
    /// Folder names from the scripts folder to this one.
    pub trail: Vec<String>,
    /// Its colour (`#rrggbb`), if it has one.
    pub color: Option<String>,
    /// By name, ignoring case.
    pub folders: Vec<ScriptFolder>,
    /// By name, ignoring case.
    pub scripts: Vec<ScriptFile>,
}

/// One script file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptFile {
    /// The file name without `.rhai`.
    pub name: String,
    pub path: PathBuf,
    /// How buttons and sessions name it: its path under the scripts folder,
    /// with `/` between folders.
    pub reference: String,
    /// Its colour (`#rrggbb`), if it has one: its icon's.
    pub color: Option<String>,
}

impl ScriptFolder {
    /// Every script in this folder and below.
    pub fn all_scripts(&self) -> Vec<&ScriptFile> {
        let mut out: Vec<&ScriptFile> = self.scripts.iter().collect();
        for f in &self.folders {
            out.extend(f.all_scripts());
        }
        out
    }

    /// The folder at `dir`, this one or one below it.
    pub fn find_dir(&self, dir: &Path) -> Option<&ScriptFolder> {
        if self.dir == dir {
            return Some(self);
        }
        self.folders.iter().find_map(|f| f.find_dir(dir))
    }
}

/// The scripts folder in `config_dir`.
pub fn scripts_dir(config_dir: &Path) -> PathBuf {
    config_dir.join(SCRIPTS_DIR)
}

/// Reads the scripts in `config_dir` as a tree; an empty one when there is
/// no scripts folder yet. Hidden files and folders are left out.
pub fn script_tree(config_dir: &Path) -> ScriptFolder {
    let root = scripts_dir(config_dir);
    let colors = read_colors(&root);
    read_folder(&root, &root, Vec::new(), &colors)
}

fn read_folder(
    root: &Path,
    dir: &Path,
    trail: Vec<String>,
    colors: &BTreeMap<String, String>,
) -> ScriptFolder {
    let mut folder = ScriptFolder {
        name: trail.last().cloned().unwrap_or_default(),
        dir: dir.to_path_buf(),
        color: colors.get(&folder_reference(&trail)).cloned(),
        trail: trail.clone(),
        ..ScriptFolder::default()
    };
    let Ok(entries) = fs::read_dir(dir) else {
        return folder;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            let mut below = trail.clone();
            below.push(name);
            folder.folders.push(read_folder(root, &path, below, colors));
        } else if path.extension().is_some_and(|e| e == EXTENSION) {
            let stem = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let reference = reference_of(root, &path);
            folder.scripts.push(ScriptFile {
                name: stem,
                color: colors.get(&reference).cloned(),
                reference,
                path,
            });
        }
    }
    folder
        .folders
        .sort_by_key(|f| (f.name.to_lowercase(), f.name.clone()));
    folder
        .scripts
        .sort_by_key(|s| (s.name.to_lowercase(), s.name.clone()));
    folder
}

/// How `path` is named by buttons and sessions: its path under `root` (the
/// scripts folder) with `/` between folders, or the whole path when it is
/// elsewhere.
pub fn reference_of(root: &Path, path: &Path) -> String {
    match path.strip_prefix(root) {
        Ok(rel) => rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/"),
        Err(_) => path.display().to_string(),
    }
}

/// The key of a folder in [`COLORS_FILE`]: its trail, ending with `/`.
fn folder_reference(trail: &[String]) -> String {
    format!("{}/", trail.join("/"))
}

#[derive(Default, Serialize, Deserialize)]
struct Colors {
    #[serde(default)]
    colors: BTreeMap<String, String>,
}

/// The colours in the scripts folder `root`, by reference.
fn read_colors(root: &Path) -> BTreeMap<String, String> {
    fs::read_to_string(root.join(COLORS_FILE))
        .ok()
        .and_then(|t| toml::from_str::<Colors>(&t).ok())
        .map(|c| c.colors)
        .unwrap_or_default()
}

fn write_colors(root: &Path, colors: BTreeMap<String, String>) -> Result<(), SessionError> {
    let path = root.join(COLORS_FILE);
    let io = |source| SessionError::Io {
        path: path.clone(),
        source,
    };
    if colors.is_empty() {
        return match fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(io(e)),
            _ => Ok(()),
        };
    }
    fs::create_dir_all(root).map_err(io)?;
    let text = toml::to_string(&Colors { colors }).unwrap_or_default();
    fs::write(&path, text).map_err(io)
}

/// Gives the script or folder at `path` (under the scripts folder `root`)
/// a colour, or none.
pub fn set_color(root: &Path, path: &Path, color: Option<&str>) -> Result<(), SessionError> {
    let key = key_of(root, path);
    let mut colors = read_colors(root);
    match color {
        Some(c) => colors.insert(key, c.to_string()),
        None => colors.remove(&key),
    };
    write_colors(root, colors)
}

fn key_of(root: &Path, path: &Path) -> String {
    let reference = reference_of(root, path);
    if path.is_dir() {
        format!("{reference}/")
    } else {
        reference
    }
}

/// The colours follow a script or folder moved or renamed from `old` to
/// `new` (both under `root`); `new` must exist already.
pub fn colors_moved(root: &Path, old: &Path, new: &Path) -> Result<(), SessionError> {
    let folder = new.is_dir();
    let old_key = if folder {
        format!("{}/", reference_of(root, old))
    } else {
        reference_of(root, old)
    };
    let new_key = key_of(root, new);
    let colors = read_colors(root);
    let moved: BTreeMap<String, String> = colors
        .iter()
        .map(|(k, v)| {
            let k = match k.strip_prefix(&old_key) {
                Some(rest) if folder || rest.is_empty() => format!("{new_key}{rest}"),
                _ => k.clone(),
            };
            (k, v.clone())
        })
        .collect();
    if moved != colors {
        write_colors(root, moved)?;
    }
    Ok(())
}

/// Forgets the colours of a script or folder deleted at `path`.
pub fn colors_deleted(root: &Path, path: &Path, folder: bool) -> Result<(), SessionError> {
    let key = if folder {
        format!("{}/", reference_of(root, path))
    } else {
        reference_of(root, path)
    };
    let colors = read_colors(root);
    let kept: BTreeMap<String, String> = colors
        .iter()
        .filter(|(k, _)| !(**k == key || folder && k.starts_with(&key)))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    if kept != colors {
        write_colors(root, kept)?;
    }
    Ok(())
}

/// Whether two references name the same script: `\` and `/` alike, and
/// the `.rhai` left out or not.
pub fn same_script(a: &str, b: &str) -> bool {
    fn plain(r: &str) -> String {
        let r = r.trim().replace('\\', "/");
        r.strip_suffix(".rhai").map(str::to_string).unwrap_or(r)
    }
    !a.trim().is_empty() && plain(a) == plain(b)
}

/// Writes the script `name` into `folder_dir` and returns its path. With
/// `replacing`, the script that was edited: it is renamed (or moved) when
/// the name or folder changed. A name taken by another script is refused.
pub fn write_script(
    folder_dir: &Path,
    name: &str,
    source: &str,
    replacing: Option<&Path>,
) -> Result<PathBuf, SessionError> {
    let name = name.trim();
    let name = name.strip_suffix(".rhai").unwrap_or(name);
    let target = folder_dir.join(format!("{name}.{EXTENSION}"));
    validate_name(name).map_err(|reason| SessionError::Invalid {
        path: target.clone(),
        reason,
    })?;
    let same_file = replacing.is_some_and(|old| old == target || is_case_change(old, &target));
    if target.exists() && !same_file {
        return Err(SessionError::Invalid {
            path: target,
            reason: "a script with this name is already in that folder".into(),
        });
    }
    let io = |path: &Path| {
        let path = path.to_path_buf();
        move |source| SessionError::Io { path, source }
    };
    fs::create_dir_all(folder_dir).map_err(io(folder_dir))?;
    match replacing {
        Some(old) if old != target && old.exists() => {
            // Renamed first, so a failure keeps the script where it was.
            fs::rename(old, &target).map_err(io(old))?;
        }
        _ => {}
    }
    fs::write(&target, source).map_err(io(&target))?;
    Ok(target)
}

/// Moves the script at `path` into `folder_dir`; returns its new path.
pub fn move_script(path: &Path, folder_dir: &Path) -> Result<PathBuf, SessionError> {
    let file_name = path.file_name().ok_or_else(|| SessionError::Invalid {
        path: path.to_path_buf(),
        reason: "not a script file".into(),
    })?;
    let target = folder_dir.join(file_name);
    if target == path {
        return Ok(target);
    }
    if target.exists() {
        return Err(SessionError::Invalid {
            path: target,
            reason: "a script with this name is already in that folder".into(),
        });
    }
    fs::rename(path, &target).map_err(|source| SessionError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(target)
}

/// Deletes the script at `path`.
pub fn delete_script(path: &Path) -> Result<(), SessionError> {
    fs::remove_file(path).map_err(|source| SessionError::Io {
        path: path.to_path_buf(),
        source,
    })
}

/// `old` and `new` differ only in letter case (one file on macOS and
/// Windows).
fn is_case_change(old: &Path, new: &Path) -> bool {
    old != new && old.to_string_lossy().to_lowercase() == new.to_string_lossy().to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(folder: &ScriptFolder) -> Vec<String> {
        folder
            .all_scripts()
            .iter()
            .map(|s| s.reference.clone())
            .collect()
    }

    #[test]
    fn scripts_in_folders_as_a_tree() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(script_tree(tmp.path()).all_scripts().len(), 0);
        let root = scripts_dir(tmp.path());
        fs::create_dir_all(root.join("Nokia/OLT")).unwrap();
        fs::create_dir_all(root.join(".hidden")).unwrap();
        fs::write(root.join("b.rhai"), "").unwrap();
        fs::write(root.join("A.rhai"), "").unwrap();
        fs::write(root.join("notes.txt"), "").unwrap();
        fs::write(root.join("Nokia/OLT/ont.rhai"), "").unwrap();
        let tree = script_tree(tmp.path());
        assert_eq!(names(&tree), ["A.rhai", "b.rhai", "Nokia/OLT/ont.rhai"]);
        let olt = &tree.folders[0].folders[0];
        assert_eq!(olt.trail, ["Nokia", "OLT"]);
        assert_eq!(tree.find_dir(&root.join("Nokia/OLT")), Some(olt));
        assert!(same_script("Nokia\\OLT\\ont.rhai", "Nokia/OLT/ont"));
        assert!(!same_script("", ""));
    }

    #[test]
    fn writing_renaming_moving_and_deleting() {
        let tmp = tempfile::tempdir().unwrap();
        let root = scripts_dir(tmp.path());
        let a = write_script(&root, "show", "log(1);", None).unwrap();
        assert_eq!(a, root.join("show.rhai"));
        // A name taken is refused, for a new script and a renamed one.
        assert!(write_script(&root, "show.rhai", "", None).is_err());
        let b = write_script(&root, "other", "", None).unwrap();
        assert!(write_script(&root, "show", "", Some(&b)).is_err());
        assert!(write_script(&root, "bad/name", "", None).is_err());
        // Saved again in place, then renamed into a folder.
        write_script(&root, "show", "log(2);", Some(&a)).unwrap();
        let moved = write_script(&root.join("Cisco"), "show-run", "log(3);", Some(&a)).unwrap();
        assert!(!a.exists());
        assert_eq!(fs::read_to_string(&moved).unwrap(), "log(3);");
        let back = move_script(&moved, &root).unwrap();
        assert_eq!(back, root.join("show-run.rhai"));
        assert!(move_script(&b, &root).is_ok());
        fs::write(root.join("Cisco/other.rhai"), "").unwrap();
        assert!(move_script(&b, &root.join("Cisco")).is_err());
        delete_script(&back).unwrap();
        assert_eq!(
            names(&script_tree(tmp.path())),
            ["other.rhai", "Cisco/other.rhai"]
        );
    }

    #[test]
    fn colours_follow_their_scripts_and_folders() {
        let tmp = tempfile::tempdir().unwrap();
        let root = scripts_dir(tmp.path());
        let a = write_script(&root.join("Nokia"), "ont", "", None).unwrap();
        let b = write_script(&root, "show", "", None).unwrap();
        set_color(&root, &a, Some("#e8a33d")).unwrap();
        set_color(&root, &root.join("Nokia"), Some("#0f766e")).unwrap();
        set_color(&root, &b, Some("#b91c1c")).unwrap();
        let tree = script_tree(tmp.path());
        assert_eq!(tree.folders[0].color.as_deref(), Some("#0f766e"));
        assert_eq!(tree.folders[0].scripts[0].color.as_deref(), Some("#e8a33d"));
        // The folder is renamed: its colour and its script's follow.
        let renamed = crate::rename_folder(&root.join("Nokia"), "OLT").unwrap();
        colors_moved(&root, &root.join("Nokia"), &renamed).unwrap();
        let tree = script_tree(tmp.path());
        assert_eq!(tree.folders[0].name, "OLT");
        assert_eq!(tree.folders[0].color.as_deref(), Some("#0f766e"));
        assert_eq!(tree.folders[0].scripts[0].color.as_deref(), Some("#e8a33d"));
        // A script moved; one deleted; colours taken off.
        let moved = move_script(&b, &renamed).unwrap();
        colors_moved(&root, &b, &moved).unwrap();
        let tree = script_tree(tmp.path());
        assert_eq!(
            tree.folders[0]
                .scripts
                .iter()
                .map(|s| s.color.clone())
                .collect::<Vec<_>>(),
            [Some("#e8a33d".to_string()), Some("#b91c1c".to_string())]
        );
        delete_script(&moved).unwrap();
        colors_deleted(&root, &moved, false).unwrap();
        set_color(&root, &renamed.join("ont.rhai"), None).unwrap();
        set_color(&root, &renamed, None).unwrap();
        assert!(!root.join(COLORS_FILE).exists());
    }
}
