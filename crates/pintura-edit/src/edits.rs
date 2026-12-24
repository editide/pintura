use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use pintura_model::files::{Files, GitObjects, Revisions, VersionScope};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Entry {
    alone: bool,
    left: String,
}

fn gate() -> &'static Mutex<()> {
    static GATE: OnceLock<Mutex<()>> = OnceLock::new();
    GATE.get_or_init(|| Mutex::new(()))
}

pub struct PageEdits;

impl PageEdits {
    pub fn wrote(root: &Path, path: &Path, before: Option<&str>) {
        let Some(info) = Revisions::try_locate(root) else {
            return;
        };
        let Ok(scope) = Revisions::scope(root) else {
            return;
        };
        let file = Self::repository_path(&scope, root, path);
        let _guard = gate().lock().unwrap_or_else(|e| e.into_inner());
        let mut entries = Self::load(&scope, Path::new(&info.git_dir));
        let before_blob = Self::blob(before);
        let alone = match entries.get(&file) {
            Some(entry) => entry.alone && entry.left == before_blob,
            None => before_blob == Self::saved(&scope, &file),
        };
        let after = fs::read_to_string(path).ok();
        entries.insert(
            file,
            Entry {
                alone,
                left: Self::blob(after.as_deref()),
            },
        );
        let _ = Self::store(&scope, Path::new(&info.git_dir), &entries);
    }

    pub fn read(
        scope: &VersionScope,
        root: &Path,
        changed: &HashSet<String>,
    ) -> HashMap<String, bool> {
        let git_dir = Revisions::try_locate(root)
            .map(|i| PathBuf::from(i.git_dir))
            .unwrap_or_else(|| Path::new(&scope.top).join(".git"));
        let _guard = gate().lock().unwrap_or_else(|e| e.into_inner());
        let mut entries = Self::load(scope, &git_dir);
        let gone: Vec<String> = entries
            .keys()
            .filter(|f| !changed.contains(*f))
            .cloned()
            .collect();
        if !gone.is_empty() {
            for f in gone {
                entries.remove(&f);
            }
            let _ = Self::store(scope, &git_dir, &entries);
        }
        entries
            .into_iter()
            .map(|(file, entry)| {
                let path = Path::new(&scope.top).join(&file);
                let current = fs::read_to_string(&path).ok();
                let mixed = !entry.alone || entry.left != Self::blob(current.as_deref());
                (file, mixed)
            })
            .collect()
    }

    pub fn forget<I, S>(scope: &VersionScope, root: &Path, files: I)
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let git_dir = Revisions::try_locate(root)
            .map(|i| PathBuf::from(i.git_dir))
            .unwrap_or_else(|| Path::new(&scope.top).join(".git"));
        let _guard = gate().lock().unwrap_or_else(|e| e.into_inner());
        let mut entries = Self::load(scope, &git_dir);
        for f in files {
            entries.remove(f.as_ref());
        }
        let _ = Self::store(scope, &git_dir, &entries);
    }

    fn repository_path(scope: &VersionScope, root: &Path, path: &Path) -> String {
        let rel = pathdiff(root, path);
        let joined = if scope.presentation == "." {
            rel
        } else {
            Path::new(&scope.presentation).join(rel)
        };
        normalize_rel(&joined)
    }

    fn saved(scope: &VersionScope, file: &str) -> String {
        let Some(head) = Revisions::head(Path::new(&scope.top)) else {
            return String::new();
        };
        GitObjects::for_repo(Path::new(&scope.top))
            .try_read(&format!("{head}:{file}"))
            .ok()
            .flatten()
            .map(|(hash, _)| hash)
            .unwrap_or_default()
    }

    pub fn blob(text: Option<&str>) -> String {
        let Some(text) = text else {
            return String::new();
        };
        let body = text.as_bytes();
        let header = format!("blob {}\0", body.len());
        let mut data = Vec::with_capacity(header.len() + body.len());
        data.extend_from_slice(header.as_bytes());
        data.extend_from_slice(body);
        sha1_hex(&data)
    }

    fn load(scope: &VersionScope, git_dir: &Path) -> HashMap<String, Entry> {
        let file = Self::record_path(scope, git_dir);
        let Ok(text) = fs::read_to_string(&file) else {
            return HashMap::new();
        };
        serde_json::from_str(&text).unwrap_or_default()
    }

    fn store(
        scope: &VersionScope,
        git_dir: &Path,
        entries: &HashMap<String, Entry>,
    ) -> std::io::Result<()> {
        let file = Self::record_path(scope, git_dir);
        if entries.is_empty() {
            if file.exists() {
                let _ = fs::remove_file(&file);
            }
            return Ok(());
        }
        if let Some(parent) = file.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string(entries).unwrap_or_else(|_| "{}".to_string());
        Files::replace_text(&file, &json)
    }

    fn record_path(scope: &VersionScope, git_dir: &Path) -> PathBuf {
        let digest = Sha256::digest(scope.presentation.as_bytes());
        let hex: String = digest.iter().take(6).map(|b| format!("{b:02x}")).collect();
        git_dir.join("pintura").join("edits").join(format!("{hex}.json"))
    }
}

fn pathdiff(base: &Path, target: &Path) -> PathBuf {
    let base_abs = abs_lexical(base);
    let target_abs = abs_lexical(target);
    let base_parts: Vec<Component<'_>> = base_abs.components().collect();
    let target_parts: Vec<Component<'_>> = target_abs.components().collect();
    let mut common = 0usize;
    while common < base_parts.len()
        && common < target_parts.len()
        && base_parts[common] == target_parts[common]
    {
        common += 1;
    }
    let mut out = PathBuf::new();
    for _ in common..base_parts.len() {
        out.push("..");
    }
    for part in &target_parts[common..] {
        out.push(part.as_os_str());
    }
    out
}

fn abs_lexical(path: &Path) -> PathBuf {
    let full = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().unwrap_or_default().join(path)
    };
    let mut out = PathBuf::new();
    for comp in full.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn normalize_rel(path: &Path) -> String {
    let mut stack: Vec<String> = Vec::new();
    for comp in path.components() {
        match comp {
            Component::CurDir | Component::RootDir | Component::Prefix(_) => {}
            Component::ParentDir => {
                stack.pop();
            }
            Component::Normal(s) => stack.push(s.to_string_lossy().into_owned()),
        }
    }
    stack.join("/")
}

fn sha1_hex(data: &[u8]) -> String {
    let mut h0: u32 = 0x67452301;
    let mut h1: u32 = 0xEFCDAB89;
    let mut h2: u32 = 0x98BADCFE;
    let mut h3: u32 = 0x10325476;
    let mut h4: u32 = 0xC3D2E1F0;

    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }

        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }

        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    format!("{h0:08x}{h1:08x}{h2:08x}{h3:08x}{h4:08x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blob_hash_matches_git_hash_object() {
        // `printf 'hello\n' | git hash-object --stdin` == ce013625030ba8dba906f756967f9e9ca394464a
        assert_eq!(
            PageEdits::blob(Some("hello\n")),
            "ce013625030ba8dba906f756967f9e9ca394464a"
        );
        assert_eq!(PageEdits::blob(None), "");
    }
}
