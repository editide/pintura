use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use pintura_model::Files;

use crate::patcher::{PatchError, keep_line_endings};

const UTF8_BOM: [u8; 3] = [0xEF, 0xBB, 0xBF];

/// Serializes writes to a presentation's files so concurrent edits, moves,
/// comments, and picks never interleave on the same file.
pub fn files_gate() -> &'static Mutex<()> {
    static GATE: OnceLock<Mutex<()>> = OnceLock::new();
    GATE.get_or_init(|| Mutex::new(()))
}

/// One multi-file write that remembers each file's bytes before it touched them,
/// refuses to overwrite a file that changed on disk since it was read, and puts
/// back only the files still holding what it wrote.
#[derive(Debug, Default)]
pub struct FileTransaction {
    originals: HashMap<PathBuf, Option<Vec<u8>>>,
    written: HashMap<PathBuf, Option<Vec<u8>>>,
    /// Each touched file's text before the transaction, without any UTF-8 BOM,
    /// or `None` when it didn't exist.
    pub before: HashMap<PathBuf, Option<String>>,
}

impl FileTransaction {
    pub fn new() -> Self {
        Self::default()
    }

    /// Reads `path` and remembers its original bytes the first time it is seen.
    pub fn read(&mut self, path: &Path) -> Result<Option<String>, std::io::Error> {
        let bytes = read_bytes(path)?;
        let text = decode(bytes.as_deref());
        let key = path.to_path_buf();
        self.originals.entry(key.clone()).or_insert(bytes);
        self.before.entry(key).or_insert_with(|| text.clone());
        Ok(text)
    }

    /// Remembers `path` as it stands now, so a later rollback puts it back.
    pub fn track(&mut self, path: &Path) -> Result<(), std::io::Error> {
        if !self.originals.contains_key(path) {
            self.read(path)?;
        }
        Ok(())
    }

    /// Writes `text` to `path`, or deletes it when `None`, preserving its BOM
    /// and CRLF line endings. Refuses if the file changed on disk since this
    /// transaction last read or wrote it.
    pub fn write(
        &mut self,
        path: &Path,
        text: Option<&str>,
        conflict: &str,
    ) -> Result<(), PatchError> {
        self.track(path)
            .map_err(|err| PatchError::new(err.to_string(), false))?;
        let key = path.to_path_buf();
        let expected = self
            .written
            .get(&key)
            .unwrap_or_else(|| self.originals.get(&key).expect("tracked"));
        let current = read_bytes(path).map_err(|err| PatchError::new(err.to_string(), false))?;
        if current != *expected {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            return Err(PatchError::conflict(format!(
                "{name} changed while {conflict} was written"
            )));
        }
        let Some(text) = text else {
            if path.exists() {
                fs::remove_file(path).map_err(|err| PatchError::new(err.to_string(), false))?;
            }
            self.written.insert(key, None);
            return Ok(());
        };
        let body_text = match self.before.get(&key).and_then(|b| b.as_deref()) {
            Some(before) => keep_line_endings(before, text),
            None => text.to_string(),
        };
        let marked = self
            .originals
            .get(&key)
            .and_then(|o| o.as_deref())
            .is_some_and(|b| b.starts_with(&UTF8_BOM));
        let mut bytes = Vec::with_capacity(body_text.len() + if marked { 3 } else { 0 });
        if marked {
            bytes.extend_from_slice(&UTF8_BOM);
        }
        bytes.extend_from_slice(body_text.as_bytes());
        if current.as_deref() != Some(bytes.as_slice()) {
            Files::replace_bytes(path, &bytes)
                .map_err(|err| PatchError::new(err.to_string(), false))?;
        }
        self.written.insert(key, Some(bytes));
        Ok(())
    }

    /// Puts every touched file back as it was before the transaction, skipping
    /// any file that changed on disk after this transaction wrote it.
    pub fn restore(&self) {
        for (path, original) in &self.originals {
            let Ok(current) = read_bytes(path) else {
                continue;
            };
            if current == *original {
                continue;
            }
            let Some(ours) = self.written.get(path) else {
                continue;
            };
            if current != *ours {
                continue;
            }
            match original {
                None => {
                    let _ = fs::remove_file(path);
                }
                Some(bytes) => {
                    let _ = Files::replace_bytes(path, bytes);
                }
            }
        }
    }
}

fn read_bytes(path: &Path) -> Result<Option<Vec<u8>>, std::io::Error> {
    if !path.exists() {
        return Ok(None);
    }
    fs::read(path).map(Some)
}

fn decode(bytes: Option<&[u8]>) -> Option<String> {
    let bytes = bytes?;
    let stripped = bytes.strip_prefix(&UTF8_BOM).unwrap_or(bytes);
    Some(String::from_utf8_lossy(stripped).into_owned())
}
