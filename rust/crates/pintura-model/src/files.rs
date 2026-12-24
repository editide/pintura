use std::collections::HashMap;
use std::env;
use std::fs::{self, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::UNIX_EPOCH;

use crate::yaml::{YamlNode, parse_raw_yaml};
use serde::{Deserialize, Serialize};

/// Lexically normalizes `path` relative to the current working directory without resolving symlinks.
pub fn full_path(path: &Path) -> PathBuf {
    let base = env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
    full_path_from(path, &base)
}

/// Lexically normalizes `path` against `base` without resolving symlinks.
pub fn full_path_from(path: &Path, base: &Path) -> PathBuf {
    let combined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    };
    lexical_normalize(&combined)
}

pub fn lexical_normalize(path: &Path) -> PathBuf {
    let mut stack: Vec<Component<'_>> = Vec::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => match stack.last() {
                Some(Component::Normal(_)) => {
                    stack.pop();
                }
                Some(Component::RootDir) | Some(Component::Prefix(_)) => {}
                _ => stack.push(Component::ParentDir),
            },
            Component::Prefix(_) => {
                stack.clear();
                stack.push(comp);
            }
            Component::RootDir => {
                // A Windows drive comes before its root, as in `C:\`.
                if !matches!(stack[..], [Component::Prefix(_)]) {
                    stack.clear();
                }
                stack.push(comp);
            }
            Component::Normal(_) => stack.push(comp),
        }
    }
    if stack.is_empty() {
        PathBuf::from(".")
    } else {
        stack.iter().collect()
    }
}

/// Purely lexical relative path from `base` to `target` using `/` separators.
pub fn relative_path(base: &Path, target: &Path) -> String {
    let base_norm = lexical_normalize(base);
    let target_norm = lexical_normalize(target);

    let base_comps: Vec<Component<'_>> = base_norm.components().collect();
    let target_comps: Vec<Component<'_>> = target_norm.components().collect();

    if base_comps.first() != target_comps.first()
        && matches!(
            (base_comps.first(), target_comps.first()),
            (Some(Component::RootDir | Component::Prefix(_)), _)
                | (_, Some(Component::RootDir | Component::Prefix(_)))
        )
    {
        return target_norm.to_string_lossy().replace('\\', "/");
    }

    let mut common = 0usize;
    while common < base_comps.len()
        && common < target_comps.len()
        && base_comps[common] == target_comps[common]
    {
        common += 1;
    }

    let mut parts: Vec<String> = Vec::new();
    for comp in &base_comps[common..] {
        if matches!(comp, Component::Normal(_)) {
            parts.push("..".to_string());
        }
    }
    for comp in &target_comps[common..] {
        if let Component::Normal(s) = comp {
            parts.push(s.to_string_lossy().into_owned());
        } else if let Component::ParentDir = comp {
            parts.push("..".to_string());
        }
    }

    if parts.is_empty() {
        ".".to_string()
    } else {
        parts.join("/")
    }
}

/// Resolves symlinks component by component with a depth cap of 40, matching `Loader.cs:Real`.
pub fn real_path(path: &Path) -> PathBuf {
    real_path_depth(path, 0)
}

fn real_path_depth(path: &Path, depth: usize) -> PathBuf {
    let full = full_path(path);
    let mut current = PathBuf::new();
    for comp in full.components() {
        match comp {
            Component::Prefix(p) => current.push(p.as_os_str()),
            Component::RootDir => current.push(Component::RootDir.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                current.pop();
            }
            Component::Normal(part) => {
                current.push(part);
                if depth < 40 {
                    if let Ok(meta) = fs::symlink_metadata(&current) {
                        if meta.file_type().is_symlink() {
                            if let Ok(target) = fs::read_link(&current) {
                                let parent = current.parent().unwrap_or_else(|| Path::new("/"));
                                let joined = if target.is_absolute() {
                                    target
                                } else {
                                    parent.join(target)
                                };
                                current = real_path_depth(&joined, depth + 1);
                            }
                        }
                    }
                }
            }
        }
    }
    current
}

/// Whether `path` lies inside `folder` once symlinks on either are followed.
pub fn within(path: &Path, folder: &Path) -> bool {
    let real = real_path(path);
    let inside = real_path(folder);
    real != inside && real.starts_with(&inside)
}

pub fn glob_match(pattern: &str, name: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let s: Vec<char> = name.chars().collect();
    let (mut pi, mut si) = (0usize, 0usize);
    let mut star_pi: Option<usize> = None;
    let mut star_si = 0usize;

    while si < s.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == s[si]) {
            pi += 1;
            si += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_pi = Some(pi);
            star_si = si;
            pi += 1;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_si += 1;
            si = star_si;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

pub fn decode_utf8_text(bytes: &[u8]) -> io::Result<String> {
    let stripped = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    String::from_utf8(stripped.to_vec())
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))
}

/// Where a presentation's files are read from: the disk, or a commit's tree.
pub trait FileSystem: Send + Sync {
    fn is_disk(&self) -> bool {
        false
    }

    fn exists(&self, path: &Path) -> bool;

    fn directory_exists(&self, path: &Path) -> bool;

    fn read_all_bytes(&self, path: &Path) -> io::Result<Vec<u8>>;

    fn read_all_text(&self, path: &Path) -> io::Result<String> {
        let bytes = self.read_all_bytes(path)?;
        decode_utf8_text(&bytes)
    }

    fn files(&self, folder: &Path, pattern: &str) -> Vec<String>;

    fn stamp(&self, path: &Path) -> String;

    fn git_tree(&self) -> Option<&GitTree> {
        None
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct DiskFiles;

impl FileSystem for DiskFiles {
    fn is_disk(&self) -> bool {
        true
    }

    fn exists(&self, path: &Path) -> bool {
        path.is_file()
    }

    fn directory_exists(&self, path: &Path) -> bool {
        path.is_dir()
    }

    fn read_all_bytes(&self, path: &Path) -> io::Result<Vec<u8>> {
        fs::read(path)
    }

    fn files(&self, folder: &Path, pattern: &str) -> Vec<String> {
        let Ok(entries) = fs::read_dir(folder) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() {
                if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    if glob_match(pattern, name) {
                        out.push(path.to_string_lossy().into_owned());
                    }
                }
            }
        }
        out
    }

    fn stamp(&self, path: &Path) -> String {
        let Ok(meta) = fs::metadata(path) else {
            return "0".to_string();
        };
        if !meta.is_file() {
            return "0".to_string();
        }
        let nanos = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        format!("{nanos:x}-{:x}", meta.len())
    }
}

/// Atomic file replacement utilities.
pub struct Files;

impl Files {
    pub fn replace_bytes(path: &Path, contents: &[u8]) -> io::Result<()> {
        let target = if let Ok(meta) = fs::symlink_metadata(path) {
            if meta.file_type().is_symlink() {
                fs::canonicalize(path).unwrap_or_else(|_| full_path(path))
            } else {
                full_path(path)
            }
        } else {
            full_path(path)
        };

        if Self::is_read_only(&target) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!("Access to the path '{}' is denied.", target.display()),
            ));
        }

        // A file that can't be swapped, as on Windows while another program holds it open, or in a folder that takes no
        // new files, is written in place. A failure writing the new contents, such as a full disk, would fail in place
        // too, after cutting the file short, so it is returned instead.
        if !Self::swap(&target, contents)? {
            let mut file = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .open(&target)?;
            file.write_all(contents)?;
            file.sync_all()?;
        }
        Ok(())
    }

    pub fn replace_text(path: &Path, text: &str) -> io::Result<()> {
        Self::replace_bytes(path, text.as_bytes())
    }

    fn is_read_only(target: &Path) -> bool {
        if !target.exists() {
            return false;
        }
        match OpenOptions::new().write(true).open(target) {
            Ok(_) => false,
            Err(err) => err.kind() == io::ErrorKind::PermissionDenied,
        }
    }

    fn swap(target: &Path, contents: &[u8]) -> io::Result<bool> {
        let parent = target.parent().unwrap_or_else(|| Path::new("."));
        let name = target
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file");
        let pid = std::process::id();
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp = parent.join(format!(".{name}.{pid}.{seq}.tmp"));

        let mut file = match OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(f) => f,
            Err(err) if err.kind() == io::ErrorKind::PermissionDenied => return Ok(false),
            Err(err) => return Err(err),
        };

        let swapped = (|| -> io::Result<bool> {
            file.write_all(contents)?;
            file.sync_all()?;
            drop(file);
            #[cfg(unix)]
            if let Ok(meta) = fs::metadata(target) {
                let _ = fs::set_permissions(&tmp, meta.permissions());
            }
            Ok(Self::rename(&tmp, target))
        })();

        if !matches!(swapped, Ok(true)) {
            let _ = fs::remove_file(&tmp);
        }
        swapped
    }

    /// Retries, since a virus scanner or a sync client holds a file open only for a moment.
    fn rename(from: &Path, to: &Path) -> bool {
        const ATTEMPTS: u64 = 3;
        for attempt in 1..=ATTEMPTS {
            if fs::rename(from, to).is_ok() {
                return true;
            }
            if attempt < ATTEMPTS {
                std::thread::sleep(std::time::Duration::from_millis(25 * attempt));
            }
        }
        false
    }
}

/// Where Pintura keeps what it can make again: reads of decks, drawn pictures, exports, and Libreta's answers.
pub struct Temporary;

impl Temporary {
    pub fn folder(parts: &[&str]) -> PathBuf {
        let root = if let Ok(chosen) = env::var("PINTURA_CACHE") {
            if !chosen.is_empty() {
                PathBuf::from(chosen)
            } else {
                Self::default_root()
            }
        } else {
            Self::default_root()
        };

        #[cfg(target_os = "linux")]
        let _ = Self::restrict(&root);

        let mut out = root;
        for part in parts {
            out = out.join(part);
        }
        out
    }

    fn default_root() -> PathBuf {
        if cfg!(target_os = "linux") {
            let base = env::var("XDG_CACHE_HOME")
                .ok()
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| {
                    let home = env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
                    PathBuf::from(home).join(".cache")
                });
            base.join("pintura")
        } else {
            env::temp_dir().join("pintura")
        }
    }

    #[cfg(unix)]
    pub fn restrict(root: &Path) -> io::Result<()> {
        if !root.exists() {
            fs::create_dir_all(root)?;
        }
        let perms = fs::Permissions::from_mode(0o700);
        if fs::metadata(root)?.permissions().mode() & 0o777 != 0o700 {
            fs::set_permissions(root, perms)?;
        }
        Ok(())
    }

    #[cfg(not(unix))]
    pub fn restrict(root: &Path) -> io::Result<()> {
        if !root.exists() {
            fs::create_dir_all(root)?;
        }
        Ok(())
    }
}

/// A commit's tree, listed once and read without checking anything out.
#[derive(Debug)]
pub struct GitTree {
    pub top: String,
    pub commit: String,
    blobs: HashMap<String, String>,
    trees: HashMap<String, String>,
    files: HashMap<String, Vec<String>>,
}

impl GitTree {
    pub fn open(top: &Path, commit: &str) -> io::Result<Self> {
        let top_str = full_path(top).to_string_lossy().into_owned();
        let (exit, listing, error) =
            Revisions::run(top, &["ls-tree", "-r", "-t", "-z", "--full-tree", commit])?;
        if exit != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("git ls-tree failed: {}", error.trim()),
            ));
        }

        let mut blobs = HashMap::new();
        let mut trees = HashMap::new();
        let mut files: HashMap<String, Vec<String>> = HashMap::new();

        for entry in listing.split('\0').filter(|s| !s.is_empty()) {
            let Some(tab) = entry.find('\t') else {
                continue;
            };
            let fields: Vec<&str> = entry[..tab].split(' ').collect();
            if fields.len() < 3 {
                continue;
            }
            let rel = &entry[tab + 1..];
            let full = full_path_from(Path::new(rel), Path::new(&top_str))
                .to_string_lossy()
                .into_owned();
            if fields[1] == "blob" {
                let folder = Path::new(&full)
                    .parent()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default();
                files.entry(folder).or_default().push(full.clone());
                blobs.insert(full, fields[2].to_string());
            } else if fields[1] == "tree" {
                trees.insert(full, fields[2].to_string());
            }
        }

        Ok(Self {
            top: top_str,
            commit: commit.to_string(),
            blobs,
            trees,
            files,
        })
    }

    pub fn book_key(&self, root: &Path) -> Option<String> {
        let root_norm = trim_end_sep(&full_path(root));
        let tree = self.trees.get(&root_norm)?;
        let mut key = String::from(tree);
        let mut current = Path::new(&root_norm).parent();
        while let Some(folder) = current {
            let folder_str = folder.to_string_lossy();
            if folder_str.len() < self.top.len() {
                break;
            }
            let formats_path = folder.join("formats.yaml").to_string_lossy().into_owned();
            let blob = self
                .blobs
                .get(&formats_path)
                .map(|s| s.as_str())
                .unwrap_or("-");
            key.push(' ');
            key.push_str(blob);
            current = folder.parent();
        }
        Some(key)
    }
}

impl FileSystem for GitTree {
    fn exists(&self, path: &Path) -> bool {
        let full = full_path(path).to_string_lossy().into_owned();
        self.blobs.contains_key(&full)
    }

    fn directory_exists(&self, path: &Path) -> bool {
        let norm = trim_end_sep(&full_path(path));
        self.trees.contains_key(&norm) || norm == self.top
    }

    fn read_all_bytes(&self, path: &Path) -> io::Result<Vec<u8>> {
        let full = full_path(path).to_string_lossy().into_owned();
        let Some(blob) = self.blobs.get(&full) else {
            let short = &self.commit[..self.commit.len().min(7)];
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("no {full} at {short}"),
            ));
        };
        GitObjects::for_repo(Path::new(&self.top)).read(blob)
    }

    fn files(&self, folder: &Path, pattern: &str) -> Vec<String> {
        let norm = trim_end_sep(&full_path(folder));
        let Some(list) = self.files.get(&norm) else {
            return Vec::new();
        };
        let mut out: Vec<String> = list
            .iter()
            .filter(|p| {
                Path::new(p.as_str())
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| glob_match(pattern, n))
                    .unwrap_or(false)
            })
            .cloned()
            .collect();
        out.sort();
        out
    }

    fn stamp(&self, path: &Path) -> String {
        let full = full_path(path).to_string_lossy().into_owned();
        self.blobs
            .get(&full)
            .cloned()
            .unwrap_or_else(|| "0".to_string())
    }

    fn git_tree(&self) -> Option<&GitTree> {
        Some(self)
    }
}

fn trim_end_sep(path: &Path) -> String {
    let s = path.to_string_lossy();
    if s == "/" {
        "/".to_string()
    } else {
        s.trim_end_matches(['/', '\\']).to_string()
    }
}

/// Shared `git cat-file --batch` reader per repository.
pub struct GitObjects {
    top: String,
    process: Mutex<Option<Child>>,
}

static REPOSITORIES: OnceLock<Mutex<HashMap<String, Arc<GitObjects>>>> = OnceLock::new();

impl GitObjects {
    pub fn for_repo(top: &Path) -> Arc<Self> {
        let key = full_path(top).to_string_lossy().into_owned();
        let repos = REPOSITORIES.get_or_init(|| Mutex::new(HashMap::new()));
        let mut guard = repos.lock().unwrap();
        guard
            .entry(key.clone())
            .or_insert_with(|| {
                Arc::new(Self {
                    top: key,
                    process: Mutex::new(None),
                })
            })
            .clone()
    }

    pub fn close(folder: &Path) {
        let norm = trim_end_sep(&full_path(folder));
        Revisions::forget(folder);
        let repos = REPOSITORIES.get_or_init(|| Mutex::new(HashMap::new()));
        let mut guard = repos.lock().unwrap();
        let keys: Vec<String> = guard
            .keys()
            .filter(|k| {
                let full = trim_end_sep(&full_path(Path::new(k)));
                Path::new(&full).starts_with(&norm)
            })
            .cloned()
            .collect();
        for key in keys {
            if let Some(obj) = guard.remove(&key) {
                obj.stop();
            }
        }
    }

    fn stop(&self) {
        let mut guard = self.process.lock().unwrap();
        if let Some(mut child) = guard.take() {
            drop(child.stdin.take());
            let _ = child.wait();
        }
    }

    pub fn read(&self, blob: &str) -> io::Result<Vec<u8>> {
        self.try_read(blob)?.map(|(_, content)| content).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("git couldn't read the object {blob}"),
            )
        })
    }

    pub fn try_read(&self, spec: &str) -> io::Result<Option<(String, Vec<u8>)>> {
        let mut guard = self.process.lock().unwrap();
        let needs_spawn = match guard.as_mut() {
            None => true,
            Some(child) => matches!(child.try_wait(), Ok(Some(_)) | Err(_)),
        };
        if needs_spawn {
            if let Some(mut old) = guard.take() {
                let _ = old.kill();
                let _ = old.wait();
            }
            let child = Command::new("git")
                .args(["cat-file", "--batch"])
                .current_dir(&self.top)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()?;
            *guard = Some(child);
        }

        let child = guard.as_mut().unwrap();
        {
            let stdin = child
                .stdin
                .as_mut()
                .ok_or_else(|| io::Error::new(io::ErrorKind::BrokenPipe, "git cat-file stdin closed"))?;
            writeln!(stdin, "{spec}")?;
            stdin.flush()?;
        }

        let stdout = child
            .stdout
            .as_mut()
            .ok_or_else(|| io::Error::new(io::ErrorKind::BrokenPipe, "git cat-file stdout closed"))?;
        let mut reader = BufReader::new(stdout);
        let mut header_line = String::new();
        let n = reader.read_line(&mut header_line)?;
        if n == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "git cat-file stopped answering",
            ));
        }
        let parts: Vec<&str> = header_line.trim_end_matches(['\r', '\n']).split(' ').collect();
        if parts.len() == 3 {
            if let Ok(size) = parts[2].parse::<usize>() {
                let mut buf = vec![0u8; size];
                reader.read_exact(&mut buf)?;
                let mut nl = [0u8; 1];
                reader.read_exact(&mut nl)?;
                if parts[1] == "blob" {
                    return Ok(Some((parts[0].to_string(), buf)));
                }
            }
        }
        Ok(None)
    }

    pub fn try_read_text(&self, spec: &str) -> io::Result<Option<String>> {
        match self.try_read(spec)? {
            Some((_, bytes)) => Ok(Some(decode_utf8_text(&bytes)?)),
            None => Ok(None),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeckVersion {
    pub number: i32,
    pub commit: String,
    pub date: String,
    pub subject: String,
    pub author: String,
    pub mine: bool,
    pub tags: Vec<String>,
    #[serde(default)]
    pub by_hand: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionScope {
    pub top: String,
    pub presentation: String,
    pub saved: Vec<String>,
    pub books: Vec<String>,
}

impl VersionScope {
    pub fn comment_file(&self) -> String {
        self.in_presentation("comments.yaml")
    }

    pub fn resolved_file(&self) -> String {
        self.in_presentation("comments-resolved.yaml")
    }

    pub fn pick_file(&self) -> String {
        self.in_presentation("picks.yaml")
    }

    pub fn resolved_pick_file(&self) -> String {
        self.in_presentation("picks-resolved.yaml")
    }

    pub fn manifest(&self) -> String {
        self.in_presentation("presentation.yaml")
    }

    pub fn slides(&self) -> String {
        self.in_presentation("slides")
    }

    pub fn comments_excludes(&self) -> [String; 2] {
        [
            format!(":(exclude){}", self.comment_file()),
            format!(":(exclude){}", self.resolved_file()),
        ]
    }

    pub fn slide(&self, path: &str) -> Option<String> {
        let folder = self.in_presentation("slides/");
        if path.starts_with(&folder)
            && path.ends_with(".yaml")
            && !path[folder.len()..].contains('/')
        {
            Some(path[folder.len()..path.len() - ".yaml".len()].to_string())
        } else {
            None
        }
    }

    fn in_presentation(&self, name: &str) -> String {
        if self.presentation == "." {
            name.to_string()
        } else {
            format!("{}/{name}", self.presentation)
        }
    }
}

#[derive(Debug, Clone)]
pub struct RepoInfo {
    pub top: String,
    pub spelled: String,
    pub presentation: String,
    pub git_dir: String,
}

static REPO_CACHE: OnceLock<Mutex<HashMap<String, RepoInfo>>> = OnceLock::new();
static SCOPE_CACHE: OnceLock<Mutex<HashMap<String, (String, VersionScope)>>> = OnceLock::new();

pub struct Revisions;

impl Revisions {
    pub const SAVED_FROM: &'static str = "Saved-from";

    const LOG_FORMAT: &'static str =
        "%H%x1f%aI%x1f%an%x1f%ae%x1f%D%x1f%s%x1f%(trailers:key=Saved-from,valueonly)%x1e";
    pub fn tree(root: &Path, revision: &str) -> io::Result<GitTree> {
        let full = full_path(root);
        let info = Self::try_locate(&full).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{} is not in a git repository", full.display()),
            )
        })?;
        let commit = Self::commit(&full, revision)?;
        GitTree::open(Path::new(&info.spelled), &commit)
    }

    pub fn try_locate(root: &Path) -> Option<RepoInfo> {
        let root_str = full_path(root).to_string_lossy().into_owned();
        let cache = REPO_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        let cached = cache.lock().unwrap().get(&root_str).cloned();
        if let Some(cached) = cached {
            if Path::new(&cached.git_dir).is_dir() {
                return Some(cached);
            }
            cache.lock().unwrap().remove(&root_str);
        }

        let (exit, output, _) = Self::run(
            root,
            &["rev-parse", "--show-toplevel", "--show-prefix", "--absolute-git-dir"],
        )
        .ok()?;
        if exit != 0 {
            return None;
        }
        let lines: Vec<&str> = output.split('\n').collect();
        if lines.len() < 3 {
            return None;
        }
        let top = full_path(Path::new(lines[0].trim()))
            .to_string_lossy()
            .into_owned();
        let presentation = lines[1].trim().trim_end_matches('/').to_string();
        let git_dir = full_path(Path::new(lines[2].trim()))
            .to_string_lossy()
            .into_owned();

        let mut spelled = PathBuf::from(&root_str);
        for _ in presentation.split('/').filter(|s| !s.is_empty()) {
            if let Some(parent) = spelled.parent() {
                spelled = parent.to_path_buf();
            }
        }
        let info = RepoInfo {
            top,
            spelled: spelled.to_string_lossy().into_owned(),
            presentation: if presentation.is_empty() {
                ".".to_string()
            } else {
                presentation
            },
            git_dir,
        };
        cache.lock().unwrap().insert(root_str, info.clone());
        Some(info)
    }

    pub fn inside(root: &Path) -> bool {
        Self::try_locate(root).is_some()
    }

    pub fn head(top: &Path) -> Option<String> {
        let (exit, output, _) = Self::run(top, &["rev-parse", "--verify", "--quiet", "HEAD"]).ok()?;
        if exit == 0 {
            Some(output.trim().to_string())
        } else {
            None
        }
    }

    pub fn identity(folder: &Path) -> (String, String) {
        let mut name = String::new();
        let mut email = String::new();
        let Ok((exit, output, _)) = Self::run(folder, &["config", "--get-regexp", r"^user\.(name|email)$"]) else {
            return (name, email);
        };
        if exit != 0 {
            return (name, email);
        }
        for line in output.split('\n').filter(|s| !s.is_empty()) {
            let Some(space) = line.find(' ') else {
                continue;
            };
            let key = &line[..space];
            let value = line[space + 1..].trim();
            if key.eq_ignore_ascii_case("user.name") {
                name = value.to_string();
            } else if key.eq_ignore_ascii_case("user.email") {
                email = value.to_string();
            }
        }
        (name, email)
    }

    pub fn forget(folder: &Path) {
        let norm = trim_end_sep(&full_path(folder));
        let cache = REPO_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        let mut guard = cache.lock().unwrap();
        guard.retain(|k, _| {
            let full = trim_end_sep(&full_path(Path::new(k)));
            !Path::new(&full).starts_with(&norm)
        });
        let scache = SCOPE_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        let mut sguard = scache.lock().unwrap();
        sguard.retain(|k, _| {
            let full = trim_end_sep(&full_path(Path::new(k)));
            !Path::new(&full).starts_with(&norm)
        });
    }

    pub fn scope(root: &Path) -> io::Result<VersionScope> {
        let full_root = full_path(root);
        let root_str = full_root.to_string_lossy().into_owned();
        let info = Self::try_locate(&full_root).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{} is not in a git repository", full_root.display()),
            )
        })?;
        let manifest_path = full_root.join("presentation.yaml");
        let stamp = DiskFiles.stamp(&manifest_path);
        let scache = SCOPE_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        if let Some((cached_stamp, cached_scope)) = scache.lock().unwrap().get(&root_str).cloned() {
            if cached_stamp == stamp && cached_scope.top == info.top {
                return Ok(cached_scope);
            }
        }
        let manifest = fs::read_to_string(&manifest_path)?;
        let linked = Self::linked(&full_root, Path::new(&info.spelled), &manifest, "HEAD")?;
        let mut saved = vec![info.presentation.clone()];
        let mut books = Vec::new();
        for (book_id, rel) in linked {
            if book_id.is_none() {
                saved.push(rel);
            } else {
                books.push(rel);
            }
        }
        let scope = VersionScope {
            top: info.top,
            presentation: info.presentation,
            saved,
            books,
        };
        scache
            .lock()
            .unwrap()
            .insert(root_str, (stamp, scope.clone()));
        Ok(scope)
    }

    fn linked(
        root: &Path,
        spelled: &Path,
        manifest: &str,
        revision: &str,
    ) -> io::Result<Vec<(Option<String>, String)>> {
        let mut out = Vec::new();
        let Ok(YamlNode::Mapping { children, .. }) = parse_raw_yaml(manifest) else {
            return Ok(out);
        };
        if let Some(YamlNode::Scalar { value: theme, .. }) = yaml_child(&children, "theme") {
            let theme_path = relative_path(spelled, &full_path_from(Path::new(theme), root));
            if theme_path.starts_with("..") {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("the theme at {theme} is outside the repository, so {revision} can't be compared"),
                ));
            }
            out.push((None, theme_path));
        }
        if let Some(YamlNode::Sequence { children: books, .. }) = yaml_child(&children, "books") {
            for item in books {
                if let YamlNode::Mapping { children: bm, .. } = item {
                    let path = match yaml_child(bm, "path") {
                        Some(YamlNode::Scalar { value, .. }) if !value.is_empty() => value.as_str(),
                        _ => continue,
                    };
                    let id = match yaml_child(bm, "id") {
                        Some(YamlNode::Scalar { value, .. }) if !value.is_empty() => value.as_str(),
                        _ => path,
                    };
                    let book_path = relative_path(spelled, &full_path_from(Path::new(path), root));
                    if book_path.starts_with("..") {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            format!("the book {id} at {path} is outside the repository, so {revision} can't be compared"),
                        ));
                    }
                    out.push((Some(id.to_string()), book_path));
                }
            }
        }
        Ok(out)
    }

    pub fn versions(root: &Path, limit: usize) -> Vec<DeckVersion> {
        let Ok(scope) = Self::scope(root) else {
            return Vec::new();
        };
        let limit_arg = format!("-n{limit}");
        let fmt_arg = format!("--format={}", Self::LOG_FORMAT);
        let excludes = scope.comments_excludes();
        let mut args: Vec<&str> = vec!["log", "--first-parent", &limit_arg, &fmt_arg, "HEAD", "--"];
        for p in &scope.saved {
            args.push(p);
        }
        for p in &scope.books {
            args.push(p);
        }
        for e in &excludes {
            args.push(e);
        }
        let Ok((exit, output, _)) = Self::run(Path::new(&scope.top), &args) else {
            return Vec::new();
        };
        if exit != 0 {
            return Vec::new();
        }
        let count = Self::count(&scope, "HEAD");
        let email = Self::run(Path::new(&scope.top), &["config", "user.email"])
            .map(|(_, o, _)| o.trim().to_string())
            .unwrap_or_default();
        output
            .split('\x1e')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .enumerate()
            .map(|(idx, record)| Self::parse_version(count - idx as i32, record, &email))
            .collect()
    }

    pub fn count(scope: &VersionScope, commit: &str) -> i32 {
        let excludes = scope.comments_excludes();
        let mut args: Vec<&str> = vec!["rev-list", "--count", "--first-parent", commit, "--"];
        for p in &scope.saved {
            args.push(p);
        }
        for p in &scope.books {
            args.push(p);
        }
        for e in &excludes {
            args.push(e);
        }
        let Ok((exit, output, _)) = Self::run(Path::new(&scope.top), &args) else {
            return 0;
        };
        if exit == 0 {
            output.trim().parse::<i32>().unwrap_or(0)
        } else {
            0
        }
    }

    pub fn changed_files(scope: &VersionScope, from: &str, to: &str) -> io::Result<Vec<String>> {
        let excludes = scope.comments_excludes();
        let mut args: Vec<&str> = vec!["diff", "--name-only", "--no-renames", from, to, "--"];
        for p in &scope.saved {
            args.push(p);
        }
        for p in &scope.books {
            args.push(p);
        }
        for e in &excludes {
            args.push(e);
        }
        let (exit, output, error) = Self::run(Path::new(&scope.top), &args)?;
        if exit != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                error.trim().to_string(),
            ));
        }
        Ok(output
            .split('\n')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect())
    }

    pub fn renamed(root: &Path, from: &str, to: &str) -> io::Result<HashMap<String, String>> {
        let scope = Self::scope(root)?;
        let top = Path::new(&scope.top);
        let slides = scope.slides();
        let chained = Self::run(top, &["merge-base", "--is-ancestor", from, to])
            .is_ok_and(|(exit, _, _)| exit == 0);
        let range = format!("{from}..{to}");
        let (exit, output, error) = if chained {
            Self::run(
                top,
                &[
                    "-c",
                    "core.quotepath=off",
                    "log",
                    "--first-parent",
                    "--format=%x1e",
                    "-M",
                    "--diff-filter=R",
                    "--name-status",
                    &range,
                    "--",
                    &slides,
                ],
            )?
        } else {
            Self::run(
                top,
                &[
                    "-c",
                    "core.quotepath=off",
                    "diff",
                    "-M",
                    "--diff-filter=R",
                    "--name-status",
                    from,
                    to,
                    "--",
                    &slides,
                ],
            )?
        };
        if exit != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                error.trim().to_string(),
            ));
        }
        let mut ends: HashMap<String, String> = HashMap::new();
        for commit_chunk in output.split('\x1e') {
            let mut step: Vec<(String, String)> = Vec::new();
            for line in commit_chunk.split('\n').filter(|s| !s.is_empty()) {
                let fields: Vec<&str> = line.split('\t').collect();
                if fields.len() == 3 && fields[0].starts_with('R') {
                    if let (Some(old), Some(renamed)) =
                        (scope.slide(fields[1]), scope.slide(fields[2]))
                    {
                        let end = ends.remove(&renamed).unwrap_or(renamed);
                        step.push((old, end));
                    }
                }
            }
            for (old, end) in step {
                ends.insert(old, end);
            }
        }
        Ok(ends
            .into_iter()
            .filter(|(k, v)| k != v)
            .map(|(k, v)| (v, k))
            .collect())
    }

    pub fn describe(root: &Path, commit: &str) -> io::Result<DeckVersion> {
        let scope = Self::scope(root)?;
        let fmt_arg = format!("--format={}", Self::LOG_FORMAT);
        let (exit, output, _) =
            Self::run(Path::new(&scope.top), &["log", "-1", &fmt_arg, commit, "--"])?;
        if exit != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("no revision '{commit}'"),
            ));
        }
        let email = Self::run(Path::new(&scope.top), &["config", "user.email"])
            .map(|(_, o, _)| o.trim().to_string())
            .unwrap_or_default();
        Ok(Self::parse_version(
            Self::count(&scope, commit),
            output.trim().trim_end_matches('\x1e'),
            &email,
        ))
    }

    fn parse_version(number: i32, record: &str, email: &str) -> DeckVersion {
        let fields: Vec<&str> = record.split('\x1f').collect();
        let get = |i: usize| fields.get(i).copied().unwrap_or("");
        let tags: Vec<String> = get(4)
            .split(", ")
            .filter_map(|r| r.strip_prefix("tag: ").map(str::to_string))
            .collect();
        DeckVersion {
            number,
            commit: get(0).to_string(),
            date: get(1).to_string(),
            subject: get(5).to_string(),
            author: get(2).to_string(),
            mine: !email.is_empty() && get(3).eq_ignore_ascii_case(email),
            tags,
            by_hand: !get(6).trim().is_empty(),
        }
    }

    pub fn commit(folder: &Path, revision: &str) -> io::Result<String> {
        let top = match Self::try_locate(folder) {
            Some(info) => PathBuf::from(info.top),
            None => Self::top_level(folder)?,
        };
        let (exit, output, _) = Self::run(
            &top,
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                "--end-of-options",
                &format!("{revision}^{{commit}}"),
            ],
        )?;
        if exit != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("no revision '{revision}'"),
            ));
        }
        Ok(output.trim().to_string())
    }

    pub fn git_folders(folder: &Path) -> Vec<String> {
        let Ok((exit, output, _)) = Self::run(
            folder,
            &["rev-parse", "--absolute-git-dir", "--git-common-dir"],
        ) else {
            return Vec::new();
        };
        if exit != 0 {
            return Vec::new();
        }
        let mut out = Vec::new();
        for line in output.split('\n').map(str::trim).filter(|s| !s.is_empty()) {
            let path = full_path_from(Path::new(line), folder)
                .to_string_lossy()
                .into_owned();
            if !out.contains(&path) {
                out.push(path);
            }
        }
        out
    }

    pub fn top_level(folder: &Path) -> io::Result<PathBuf> {
        let (exit, output, _) = Self::run(folder, &["rev-parse", "--show-toplevel"])?;
        if exit != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{} is not in a git repository", folder.display()),
            ));
        }
        Ok(full_path(Path::new(output.trim())))
    }

    pub fn file_values(node: &YamlNode) -> Vec<String> {
        match node {
            YamlNode::Sequence { children, .. } => {
                children.iter().flat_map(Self::file_values).collect()
            }
            YamlNode::Mapping { children, .. } => {
                let mut out = Vec::new();
                for (k, v) in children {
                    if let YamlNode::Scalar { value: key, .. } = k {
                        if (key == "picture" || key == "data")
                            && matches!(v, YamlNode::Scalar { value, .. } if !value.is_empty())
                        {
                            if let YamlNode::Scalar { value, .. } = v {
                                out.push(value.clone());
                                continue;
                            }
                        }
                    }
                    out.extend(Self::file_values(v));
                }
                out
            }
            YamlNode::Scalar { .. } => Vec::new(),
        }
    }

    pub fn run(folder: &Path, arguments: &[&str]) -> io::Result<(i32, String, String)> {
        let output = Command::new("git")
            .args(arguments)
            .current_dir(folder)
            .output()
            .map_err(|err| {
                if err.kind() == io::ErrorKind::NotFound {
                    io::Error::new(
                        io::ErrorKind::InvalidData,
                        "comparing revisions needs git on the PATH",
                    )
                } else {
                    err
                }
            })?;
        let code = output.status.code().unwrap_or(-1);
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        Ok((code, stdout, stderr))
    }
}

fn yaml_child<'a>(children: &'a [(YamlNode, YamlNode)], key: &str) -> Option<&'a YamlNode> {
    children.iter().find_map(|(k, v)| match k {
        YamlNode::Scalar { value, .. } if value == key => Some(v),
        _ => None,
    })
}
