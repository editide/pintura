use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Once;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use pintura_model::files::Temporary;
use sha2::{Digest, Sha256};

const UNUSED: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// Keeps each picture's encoding on disk by a hash of its bytes and of the build that encoded it, so exporting again
/// encodes only the pictures that changed, and a build whose encoder changed encodes afresh. An entry unused for a
/// month is deleted.
pub struct PictureCache {
    folder: PathBuf,
    build: Vec<u8>,
    pruned: Once,
}

impl PictureCache {
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self::for_build(folder, crate::webp::SOURCE)
    }

    pub fn for_build(folder: impl Into<PathBuf>, build: &[u8]) -> Self {
        Self {
            folder: folder.into(),
            build: Sha256::digest(build).to_vec(),
            pruned: Once::new(),
        }
    }

    pub fn user() -> Self {
        Self::new(Temporary::folder(&["pictures"]))
    }

    /// What `encode` returns for `picture`, `None` included, from the cache when it holds the answer. `encoding`
    /// tells apart the encodings one build makes of the same picture.
    pub fn get(
        &self,
        picture: &[u8],
        encoding: &str,
        encode: impl FnOnce() -> Option<Vec<u8>>,
    ) -> Option<Vec<u8>> {
        // A cache that can't be pruned still answers; the next export tries again.
        self.pruned.call_once(|| {
            let _ = self.prune();
        });
        let mut hash = Sha256::new();
        hash.update(&self.build);
        hash.update(encoding.as_bytes());
        hash.update(b"\n");
        hash.update(picture);
        let name: String = hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
        let entry = self.folder.join(name);
        // A file holds an encoding; an empty one records that there is none.
        if let Ok(cached) = fs::read(&entry) {
            let _ = OpenOptions::new()
                .append(true)
                .open(&entry)
                .and_then(|file| file.set_modified(SystemTime::now()));
            return (!cached.is_empty()).then_some(cached);
        }
        let encoded = encode();
        store(&entry, encoded.as_deref().unwrap_or_default());
        encoded
    }

    fn prune(&self) -> io::Result<()> {
        fs::create_dir_all(&self.folder)?;
        let cutoff = SystemTime::now() - UNUSED;
        for entry in fs::read_dir(&self.folder)? {
            let entry = entry?;
            let metadata = entry.metadata()?;
            if metadata.is_file() && metadata.modified()? < cutoff {
                fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }
}

/// Writes beside the entry and moves it into place, so an export running at the same time never reads half of one.
/// A cache that can't be written costs only the next export's time.
fn store(entry: &Path, encoded: &[u8]) {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let partial = entry.with_extension(format!(
        "{}-{}.partial",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    if fs::write(&partial, encoded).and_then(|()| fs::rename(&partial, entry)).is_err() {
        let _ = fs::remove_file(&partial);
    }
}
