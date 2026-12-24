//! Other programs' exports that are ZIP archives (Xshell's `.xts`, ZOC's
//! `.zcfg`): their files' names, and the few files wanted, each read up to
//! a size. Nothing is unpacked to disk.

use std::io::Read;
use std::path::Path;

use crate::securecrt::windows_1252;

pub(crate) struct Archive {
    zip: zip::ZipArchive<std::fs::File>,
}

impl Archive {
    pub(crate) fn open(path: &Path) -> Result<Archive, String> {
        let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let zip = zip::ZipArchive::new(file).map_err(|e| {
            format!(
                "{}: not an archive this program wrote ({e})",
                path.display()
            )
        })?;
        Ok(Archive { zip })
    }

    /// The files' names (not the folders'), with their position: UTF-8
    /// when they are, else Windows-1252 (Windows' own for Western
    /// languages, which archives from Windows programs use). `/` between
    /// folders.
    pub(crate) fn names(&mut self) -> Vec<(usize, String)> {
        (0..self.zip.len())
            .filter_map(|i| {
                let file = self.zip.by_index_raw(i).ok()?;
                if file.is_dir() {
                    return None;
                }
                let raw = file.name_raw();
                let name = match std::str::from_utf8(raw) {
                    Ok(name) => name.to_string(),
                    Err(_) => windows_1252(raw),
                };
                Some((i, name.replace('\\', "/")))
            })
            .collect()
    }

    /// The file at `index`, refused when larger than `max` bytes.
    pub(crate) fn read(&mut self, index: usize, max: u64) -> Result<Vec<u8>, String> {
        let file = self.zip.by_index(index).map_err(|e| e.to_string())?;
        if file.size() > max {
            return Err(format!("a file larger than {max} bytes"));
        }
        let mut bytes = Vec::new();
        file.take(max + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() as u64 > max {
            return Err("larger than it says".into());
        }
        Ok(bytes)
    }
}

/// An archive with these files, for tests.
#[cfg(test)]
pub(crate) fn write_test_archive(path: &Path, files: &[(&str, &[u8])]) {
    use std::io::Write;
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (name, bytes) in files {
        zip.start_file(*name, options).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap();
}
