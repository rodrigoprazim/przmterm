//! Opening a backup or an export from the file manager: on Windows and
//! Linux a double click on a `.przm` file starts PrzmTerm with the file
//! as its argument, and the app shows it in *Restore backup* or *Import
//! sessions*, where nothing happens until the user says so.
//!
//! A copy already running takes the file instead of a second copy, which
//! would write the same settings: the first copy holds a lock on
//! `<config>/instance.lock` for as long as it runs; a later copy that finds
//! it held leaves the file's path in `<config>/open-request` and quits, and
//! the first one picks it up within half a second.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use przmterm_session::bundle::EXTENSION;

const LOCK_FILE: &str = "instance.lock";
const REQUEST_FILE: &str = "open-request";

/// The `.przm` file among the program's arguments, if one exists.
pub fn file_argument(args: impl Iterator<Item = std::ffi::OsString>) -> Option<PathBuf> {
    args.map(PathBuf::from).find(|p| is_bundle(p))
}

fn is_bundle(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION))
        && path.is_file()
}

/// The lock of the copy that runs first, held until it quits.
pub struct Instance {
    _lock: File,
}

pub enum Start {
    /// This copy runs: with the lock when it is the first one (or none when
    /// there is no settings folder, or another copy runs and there is no
    /// file to hand over).
    Run(Option<Instance>),
    /// Another copy took the file: this one quits.
    HandedOver,
}

/// Takes the lock, or hands `file` to the copy that holds it.
pub fn start(config_dir: Option<&Path>, file: Option<&Path>) -> Start {
    let Some(dir) = config_dir else {
        return Start::Run(None);
    };
    if std::fs::create_dir_all(dir).is_err() {
        return Start::Run(None);
    }
    let Ok(lock) = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(dir.join(LOCK_FILE))
    else {
        return Start::Run(None);
    };
    match lock.try_lock() {
        Ok(()) => {
            // A request left by a copy that ran while this one was not.
            let _ = std::fs::remove_file(dir.join(REQUEST_FILE));
            Start::Run(Some(Instance { _lock: lock }))
        }
        Err(TryLockError::WouldBlock) => match file {
            Some(file) if hand_over(dir, file).is_ok() => Start::HandedOver,
            _ => Start::Run(None),
        },
        Err(TryLockError::Error(e)) => {
            tracing::warn!("instance lock: {e}");
            Start::Run(None)
        }
    }
}

/// Leaves `file`'s path for the running copy, written whole before it can
/// be read (a new file renamed into place).
fn hand_over(dir: &Path, file: &Path) -> std::io::Result<()> {
    let file = std::path::absolute(file)?;
    let part = dir.join(format!("{REQUEST_FILE}.part"));
    std::fs::write(&part, file.to_string_lossy().as_bytes())?;
    std::fs::rename(&part, dir.join(REQUEST_FILE))
}

/// Watches for files handed over by later copies; `wake` is called with
/// each, so the app looks at the returned channel.
pub fn watch(dir: PathBuf, wake: impl Fn() + Send + 'static) -> Receiver<PathBuf> {
    let (tx, rx) = channel();
    std::thread::Builder::new()
        .name("open-requests".into())
        .spawn(move || {
            let request = dir.join(REQUEST_FILE);
            loop {
                std::thread::sleep(Duration::from_millis(400));
                let Ok(text) = std::fs::read_to_string(&request) else {
                    continue;
                };
                let _ = std::fs::remove_file(&request);
                let path = PathBuf::from(text.trim());
                // Only a backup or an export, and only to show it.
                if is_bundle(&path) {
                    if tx.send(path).is_err() {
                        return;
                    }
                    wake();
                }
            }
        })
        .ok();
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_backup_among_the_arguments() {
        let tmp = tempfile::tempdir().unwrap();
        let backup = tmp.path().join("przmterm-backup-20261206.PRZM");
        std::fs::write(&backup, "x").unwrap();
        let args = ["--debug", "notes.txt", backup.to_str().unwrap()];
        assert_eq!(
            file_argument(args.iter().map(Into::into)),
            Some(backup.clone())
        );
        let missing = tmp.path().join("gone.przm");
        assert_eq!(file_argument([missing.into_os_string()].into_iter()), None);
    }

    #[test]
    fn a_second_copy_hands_the_file_to_the_first() {
        let tmp = tempfile::tempdir().unwrap();
        let config = tmp.path().join("config");
        let backup = tmp.path().join("old.przm");
        std::fs::write(&backup, "x").unwrap();

        let Start::Run(Some(first)) = start(Some(&config), None) else {
            panic!("the first copy takes the lock");
        };
        let (woke_tx, woke) = channel();
        let requests = watch(config.clone(), move || {
            let _ = woke_tx.send(());
        });
        // Another copy without a file runs on, without the lock.
        assert!(matches!(start(Some(&config), None), Start::Run(None)));
        // One with a file hands it over and quits.
        assert!(matches!(
            start(Some(&config), Some(&backup)),
            Start::HandedOver
        ));
        let got = requests.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(got, std::path::absolute(&backup).unwrap());
        woke.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(!config.join(REQUEST_FILE).exists(), "taken");

        // Once the first copy quits, the next one is first.
        drop(first);
        assert!(matches!(start(Some(&config), None), Start::Run(Some(_))));
    }
}
