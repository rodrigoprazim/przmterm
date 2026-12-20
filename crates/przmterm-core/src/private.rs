//! Files and folders only their owner can open: logs with terminal output,
//! backups, the restored vault. On macOS and Linux files get mode `0600`
//! and folders `0700`; on Windows they keep the permissions of the folder
//! they are made in (a user's own folders are already theirs alone).

use std::fs::{File, OpenOptions};
use std::io;
use std::path::Path;

/// Opens `options` on `path` as a file of its owner's alone; one that was
/// there already is made so too.
fn open(mut options: OpenOptions, path: &Path) -> io::Result<File> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(path)?;
    tighten(path);
    Ok(file)
}

/// Creates (or empties) `path`, for its owner alone.
pub fn create(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    open(options, path)
}

/// Opens `path` to add to its end, made if it is not there, for its owner
/// alone.
pub fn append(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.create(true).append(true);
    open(options, path)
}

/// Writes `contents` to `path`, for its owner alone.
pub fn write(path: &Path, contents: impl AsRef<[u8]>) -> io::Result<()> {
    use std::io::Write;
    create(path)?.write_all(contents.as_ref())
}

/// Takes group and others' access away from the file `path` (Unix).
pub fn tighten(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = std::fs::metadata(path)
            && meta.permissions().mode() & 0o077 != 0
        {
            let mode = meta.permissions().mode() & !0o077;
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode));
        }
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// Makes the folder `dir` and those above it; when `dir` itself is new, it
/// is its owner's alone. A folder that was there keeps its permissions (it
/// may be shared on purpose).
pub fn create_dir(dir: &Path) -> io::Result<()> {
    if dir.is_dir() {
        return Ok(());
    }
    std::fs::create_dir_all(dir)?;
    tighten(dir);
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn mode(path: &Path) -> u32 {
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn files_and_new_folders_are_the_owners_alone() {
        let dir = tempfile::tempdir().unwrap();
        let logs = dir.path().join("a/logs");
        create_dir(&logs).unwrap();
        assert_eq!(mode(&logs), 0o700);

        let log = logs.join("s.log");
        append(&log).unwrap();
        assert_eq!(mode(&log), 0o600);

        // A file that was open to everyone is closed.
        let old = dir.path().join("old.txt");
        std::fs::write(&old, "x").unwrap();
        std::fs::set_permissions(&old, std::fs::Permissions::from_mode(0o644)).unwrap();
        write(&old, "y").unwrap();
        assert_eq!(mode(&old), 0o600);
        assert_eq!(std::fs::read_to_string(&old).unwrap(), "y");

        // A folder that was there keeps its permissions.
        let shared = dir.path().join("shared");
        std::fs::create_dir(&shared).unwrap();
        std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(0o755)).unwrap();
        create_dir(&shared).unwrap();
        assert_eq!(mode(&shared), 0o755);
    }
}
