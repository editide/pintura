use indexmap::IndexMap;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, UNIX_EPOCH};

use pintura_model::files::{Files, GitTree, Temporary, full_path, real_path};
use pintura_model::model::{NumberFormat, iso_date};
use pintura_model::reference::Reference;
use pintura_model::yaml::PlainNumber;

/// A line as `libreta --lines` reads it: every period its folder has, in natural direction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookLine {
    pub name: String,
    pub label: String,
    pub units: Option<String>,
    pub columns: Vec<String>,
    pub exact: Vec<Option<String>>,
    pub display: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookColumn {
    pub name: String,
    pub label: String,
}

/// A row of a Libreta view: a line with its values, or a `header` or `spacer` with none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookRow {
    pub name: Option<String>,
    pub label: Option<String>,
    pub kind: String,
    pub style: Option<String>,
    pub indent: i32,
    pub exact: Option<Vec<Option<String>>>,
    pub display: Option<Vec<String>>,
    pub cells: Option<Vec<BookCell>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BookCell {
    pub line: String,
    pub column: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookView {
    pub id: String,
    pub columns: Vec<BookColumn>,
    pub rows: Vec<BookRow>,
}

/// The book's page at a traced cell, and how many of its open pages selected the cell.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibretaPage {
    pub url: String,
    pub pages: i32,
}

/// A book that can't be read: Libreta missing, or failing on the book.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct BookError(pub String);

/// Reads Libreta books for the loader, which asks for a book's lines once per load and a view once per table.
pub trait BookReader: Send + Sync {
    fn lines(&self, root: &str) -> Result<IndexMap<String, BookLine>, BookError>;
    fn view(&self, root: &str, id: &str) -> Result<BookView, BookError>;
    fn page(&self, root: &str) -> Result<String, BookError>;

    /// A reader for one load, which may take each book as it first finds it rather than checking it again.
    fn open_session(&self) -> Option<Box<dyn BookReader + '_>> {
        None
    }

    /// A reader of the books as a revision's tree holds them.
    fn at_tree<'a>(&'a self, _tree: &'a GitTree) -> Option<Box<dyn BookReader + 'a>> {
        None
    }
}

impl<R: BookReader + ?Sized> BookReader for Arc<R> {
    fn lines(&self, root: &str) -> Result<IndexMap<String, BookLine>, BookError> {
        (**self).lines(root)
    }

    fn view(&self, root: &str, id: &str) -> Result<BookView, BookError> {
        (**self).view(root, id)
    }

    fn page(&self, root: &str) -> Result<String, BookError> {
        (**self).page(root)
    }

    fn open_session(&self) -> Option<Box<dyn BookReader + '_>> {
        (**self).open_session()
    }

    fn at_tree<'a>(&'a self, tree: &'a GitTree) -> Option<Box<dyn BookReader + 'a>> {
        (**self).at_tree(tree)
    }
}

#[derive(Clone)]
enum CachedAnswer {
    Lines(Arc<IndexMap<String, BookLine>>),
    View(Arc<BookView>),
    Page(Arc<String>),
}

/// Runs the Libreta CLI, `PINTURA_LIBRETA` or `libreta` on the path, and keeps each answer, in
/// memory and on disk, until a file in the book changes.
pub struct LibretaReader {
    answers: Mutex<HashMap<String, (String, CachedAnswer)>>,
    executable: String,
    run_timeout: Duration,
    kept: PathBuf,
    build: OnceLock<String>,
}

const OPEN_TIMEOUT: Duration = Duration::from_secs(30);

impl LibretaReader {
    pub fn shared() -> &'static Self {
        static SHARED: OnceLock<LibretaReader> = OnceLock::new();
        SHARED.get_or_init(|| Self::new(None, None, None))
    }

    pub fn new(
        executable: Option<String>,
        run_timeout: Option<Duration>,
        kept: Option<PathBuf>,
    ) -> Self {
        let executable = executable
            .or_else(|| env::var("PINTURA_LIBRETA").ok().filter(|s| !s.is_empty()))
            .unwrap_or_else(|| "libreta".to_string());
        Self {
            answers: Mutex::new(HashMap::new()),
            executable,
            run_timeout: run_timeout.unwrap_or_else(|| Duration::from_secs(120)),
            kept: kept.unwrap_or_else(|| Temporary::folder(&["answers"])),
            build: OnceLock::new(),
        }
    }

    fn build_id(&self) -> &str {
        self.build.get_or_init(|| Self::compute_build(&self.executable))
    }

    fn compute_build(executable: &str) -> String {
        let candidate = if Path::new(executable).is_absolute() {
            Some(PathBuf::from(executable))
        } else {
            env::var("PATH").ok().and_then(|path_var| {
                env::split_paths(&path_var)
                    .map(|folder| folder.join(executable))
                    .find(|p| p.is_file())
            })
        };
        let Some(path) = candidate.filter(|p| p.is_file()) else {
            return executable.to_string();
        };
        let mut resolved = real_path(&path);
        let assembly = resolved.with_extension("dll");
        if assembly.is_file() {
            resolved = assembly;
        }
        let Ok(meta) = fs::metadata(&resolved) else {
            return executable.to_string();
        };
        let ticks = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        format!("{}\t{}\t{ticks}", resolved.display(), meta.len())
    }

    fn lines_with_stamp(
        &self,
        root: &str,
        stamp: &str,
    ) -> Result<IndexMap<String, BookLine>, BookError> {
        let ans = self.cached(
            root,
            stamp,
            "lines",
            || self.run(root, &["--lines", "--json"]),
            |output| Ok(CachedAnswer::Lines(Arc::new(Self::parse_lines(output)?))),
        )?;
        match ans {
            CachedAnswer::Lines(map) => Ok((*map).clone()),
            _ => unreachable!(),
        }
    }

    fn view_with_stamp(&self, root: &str, id: &str, stamp: &str) -> Result<BookView, BookError> {
        Self::require_view(id)?;
        let ans = self.cached(
            root,
            stamp,
            &format!("view {id}"),
            || self.run(root, &["--view", id, "--json"]),
            |output| Ok(CachedAnswer::View(Arc::new(Self::parse_view(output)?))),
        )?;
        match ans {
            CachedAnswer::View(view) => Ok((*view).clone()),
            _ => unreachable!(),
        }
    }

    fn page_with_stamp(&self, root: &str, stamp: &str) -> Result<String, BookError> {
        let ans = self.cached(
            root,
            stamp,
            "page",
            || self.export(root, &[]),
            |page| Ok(CachedAnswer::Page(Arc::new(page.to_string()))),
        )?;
        match ans {
            CachedAnswer::Page(page) => Ok((*page).clone()),
            _ => unreachable!(),
        }
    }

    fn export(&self, root: &str, options: &[&str]) -> Result<String, BookError> {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        let file = Temporary::folder(&["books", &format!("{}-{seq}.html", std::process::id())]);
        if let Some(parent) = file.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let file_str = file.to_string_lossy().into_owned();
        let mut args = vec!["--export", &file_str];
        args.extend_from_slice(options);
        let res = self.run(root, &args);
        let read = res.and_then(|_| {
            fs::read_to_string(&file).map_err(|err| BookError(format!("Libreta: {err}")))
        });
        let _ = fs::remove_file(&file);
        read
    }

    fn parse_lines(output: &str) -> Result<IndexMap<String, BookLine>, BookError> {
        let raw: Vec<LineAnswer> = Self::answer(output)?;
        let mut map = IndexMap::new();
        for line in raw {
            if line.error.is_some() {
                continue;
            }
            let label = line.label.unwrap_or_else(|| line.name.clone());
            map.insert(
                line.name.clone(),
                BookLine {
                    name: line.name,
                    label,
                    units: line.units,
                    columns: line.columns.unwrap_or_default(),
                    exact: line.exact.unwrap_or_default(),
                    display: line.display.unwrap_or_default(),
                },
            );
        }
        Ok(map)
    }

    fn parse_view(output: &str) -> Result<BookView, BookError> {
        let view: ViewAnswer = Self::answer(output)?;
        Ok(BookView {
            id: view.id,
            columns: view
                .columns
                .into_iter()
                .map(|c| BookColumn {
                    name: c.name,
                    label: c.label,
                })
                .collect(),
            rows: view
                .rows
                .into_iter()
                .map(|row| BookRow {
                    name: row.name,
                    label: row.label,
                    kind: row.kind,
                    style: row.style,
                    indent: row.indent.unwrap_or(0),
                    exact: Self::signed(row.exact, row.contra.as_deref()),
                    display: row.display,
                    cells: row.cells,
                })
                .collect(),
        })
    }

    fn require_view(id: &str) -> Result<(), BookError> {
        if !Self::argument(id) {
            return Err(BookError(format!("{id} isn't a view Libreta can show")));
        }
        Ok(())
    }

    /// Has the book's open pages select a cell, and answers the page's address at it.
    pub fn open(&self, root: &str, line: &str, column: &str) -> Result<LibretaPage, BookError> {
        if !Self::argument(line) || !Self::argument(column) {
            return Err(BookError(format!(
                "{line} in {column} isn't a cell Libreta can open"
            )));
        }
        let mut cmd = Command::new(&self.executable);
        cmd.args([root, "--cell", line, column, "--no-open", "--json"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = self.start(cmd)?;
        let stdout = child.stdout.take().expect("piped stdout");
        let stderr = child.stderr.take().expect("piped stderr");

        let (tx, rx) = std::sync::mpsc::channel::<Option<Result<LibretaPage, BookError>>>();
        std::thread::spawn(move || {
            let reader = BufReader::new(stdout);
            let mut sent = false;
            for line_res in reader.lines() {
                match line_res {
                    Ok(text) => {
                        if !sent && text.starts_with('{') {
                            sent = true;
                            let parsed = Self::answer::<LibretaPage>(&text);
                            let _ = tx.send(Some(parsed));
                        } else {
                            println!("{text}");
                        }
                    }
                    Err(_) => break,
                }
            }
            if !sent {
                let _ = tx.send(None);
            }
        });

        let err_handle = std::thread::spawn(move || {
            let reader = BufReader::new(stderr);
            let mut reason = String::new();
            for line_res in reader.lines() {
                if let Ok(text) = line_res {
                    eprintln!("{text}");
                    if !reason.is_empty() {
                        reason.push('\n');
                    }
                    reason.push_str(&text);
                }
            }
            reason
        });

        match rx.recv_timeout(OPEN_TIMEOUT) {
            Ok(Some(res)) => res,
            Ok(None) => {
                let status = child.wait();
                let exit_code = status.ok().and_then(|s| s.code()).unwrap_or(-1);
                let problem = err_handle.join().unwrap_or_default().trim().to_string();
                if problem.starts_with("Unknown option '--no-open'") {
                    return Err(BookError(
                        "this Libreta is too old to open a cell in a tab Pintura holds; update it"
                            .to_string(),
                    ));
                }
                Err(BookError(format!(
                    "Libreta couldn't open {line} in {column}{}",
                    if !problem.is_empty() {
                        format!(": {problem}")
                    } else {
                        format!("; it exited {exit_code}")
                    }
                )))
            }
            Err(_) => Err(BookError(format!(
                "Libreta didn't answer for {line} in {column} within {} s",
                OPEN_TIMEOUT.as_secs()
            ))),
        }
    }

    fn answer<T: for<'de> Deserialize<'de>>(output: &str) -> Result<T, BookError> {
        serde_json::from_str::<T>(output).map_err(|err| {
            BookError(format!(
                "Libreta answered with what Pintura can't read ({err}); update one or the other"
            ))
        })
    }

    fn argument(name: &str) -> bool {
        !name.is_empty() && !name.starts_with('-') && !name.chars().any(char::is_control)
    }

    fn cached<F, P>(
        &self,
        root: &str,
        stamp: &str,
        question: &str,
        ask: F,
        parse: P,
    ) -> Result<CachedAnswer, BookError>
    where
        F: FnOnce() -> Result<String, BookError>,
        P: FnOnce(&str) -> Result<CachedAnswer, BookError>,
    {
        let entry = format!("{root}\n{question}");
        {
            let guard = self.answers.lock().unwrap();
            if let Some((cached_stamp, answer)) = guard.get(&entry) {
                if cached_stamp == stamp {
                    return Ok(answer.clone());
                }
            }
        }
        let file = self.kept.join(Self::hash(&format!("{entry}\n")));
        let header = Self::hash(&format!("{}\n{stamp}", self.build_id()));
        let mut text: Option<String> = None;
        if let Ok(saved) = fs::read_to_string(&file) {
            if let Some(rest) = saved.strip_prefix(&format!("{header}\n")) {
                text = Some(rest.to_string());
            }
        }
        let text = match text {
            Some(t) => t,
            None => {
                let asked = ask()?;
                let _ = fs::create_dir_all(&self.kept);
                let _ = Files::replace_text(&file, &format!("{header}\n{asked}"));
                asked
            }
        };
        let answer = parse(&text)?;
        {
            let mut guard = self.answers.lock().unwrap();
            guard.insert(entry, (stamp.to_string(), answer.clone()));
        }
        Ok(answer)
    }

    fn kept<F, P>(
        &self,
        book: Option<String>,
        question: &str,
        ask: F,
        parse: P,
    ) -> Result<CachedAnswer, BookError>
    where
        F: FnOnce() -> Result<String, BookError>,
        P: FnOnce(&str) -> Result<CachedAnswer, BookError>,
    {
        let Some(book) = book else {
            let text = ask()?;
            return parse(&text);
        };
        let entry = format!("{}\n{book}\n{question}", self.build_id());
        {
            let guard = self.answers.lock().unwrap();
            if let Some((_, answer)) = guard.get(&entry) {
                return Ok(answer.clone());
            }
        }
        let file = self.kept.join(Self::hash(&entry));
        let text = match fs::read_to_string(&file) {
            Ok(saved) => saved,
            Err(_) => {
                let asked = ask()?;
                let _ = fs::create_dir_all(&self.kept);
                let _ = Files::replace_text(&file, &asked);
                asked
            }
        };
        let answer = parse(&text)?;
        {
            let mut guard = self.answers.lock().unwrap();
            if guard.len() >= 256 {
                guard.clear();
            }
            guard.insert(entry, (String::new(), answer.clone()));
        }
        Ok(answer)
    }

    fn hash(text: &str) -> String {
        let digest = Sha256::digest(text.as_bytes());
        let mut hex = String::with_capacity(32);
        for byte in &digest[..16] {
            use std::fmt::Write;
            let _ = write!(hex, "{byte:02X}");
        }
        hex
    }

    fn stamp(&self, root: &str) -> String {
        let mut text = String::new();
        for path in Self::book_files(Path::new(root)) {
            if let Ok(meta) = fs::metadata(&path) {
                let ticks = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_nanos())
                    .unwrap_or(0);
                text.push_str(&path);
                text.push('\t');
                text.push_str(&meta.len().to_string());
                text.push('\t');
                text.push_str(&ticks.to_string());
                text.push('\n');
            }
        }
        let digest = Sha256::digest(text.as_bytes());
        let mut hex = String::with_capacity(64);
        for byte in digest {
            use std::fmt::Write;
            let _ = write!(hex, "{byte:02X}");
        }
        hex
    }

    fn book_files(root: &Path) -> Vec<String> {
        fn read_dir(folder: &Path, paths: &mut Vec<String>) {
            let Ok(entries) = fs::read_dir(folder) else {
                return;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() {
                    paths.push(full_path(&path).to_string_lossy().into_owned());
                } else if path.is_dir() {
                    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    if name != ".git" && !path.join("presentation.yaml").is_file() {
                        read_dir(&path, paths);
                    }
                }
            }
        }

        let mut paths = Vec::new();
        read_dir(root, &mut paths);
        let mut folder = full_path(root).parent().map(Path::to_path_buf);
        while let Some(dir) = folder {
            let formats = dir.join("formats.yaml");
            if formats.is_file() {
                paths.push(formats.to_string_lossy().into_owned());
            }
            let marker = dir.join(".git");
            if marker.is_dir() || marker.is_file() {
                break;
            }
            folder = dir.parent().map(Path::to_path_buf);
        }
        paths.sort();
        paths
    }

    fn run(&self, root: &str, arguments: &[&str]) -> Result<String, BookError> {
        let mut cmd = Command::new(&self.executable);
        cmd.arg(root)
            .args(arguments)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = self.start(cmd)?;
        let mut stdout = child.stdout.take().expect("piped stdout");
        let mut stderr = child.stderr.take().expect("piped stderr");

        let stdout_handle = std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = stdout.read_to_end(&mut buf);
            String::from_utf8_lossy(&buf).into_owned()
        });
        let stderr_handle = std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = stderr.read_to_end(&mut buf);
            String::from_utf8_lossy(&buf).into_owned()
        });

        let deadline = Instant::now() + self.run_timeout;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => {
                    if Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(BookError(format!(
                            "Libreta didn't answer within {:.0} s",
                            self.run_timeout.as_secs_f64()
                        )));
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(err) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(BookError(format!("Libreta: {err}")));
                }
            }
        };

        let output = stdout_handle.join().unwrap_or_default();
        let error = stderr_handle.join().unwrap_or_default();

        if output.trim_start().starts_with('[') || (status.code() == Some(0) && !output.is_empty())
        {
            return Ok(output);
        }
        let problem = error.trim();
        if problem.starts_with("Unknown option '--at'") {
            return Err(BookError(
                "this Libreta is too old to read a book at a revision; update it".to_string(),
            ));
        }
        let exit_code = status.code().unwrap_or(-1);
        Err(BookError(if !problem.is_empty() {
            format!("Libreta: {problem}")
        } else {
            format!("Libreta exited {exit_code}")
        }))
    }

    fn start(&self, mut cmd: Command) -> Result<Child, BookError> {
        const TEXT_FILE_BUSY: i32 = 26;
        for attempt in 1..=20 {
            match cmd.spawn() {
                Ok(child) => return Ok(child),
                Err(err)
                    if err.raw_os_error() == Some(TEXT_FILE_BUSY)
                        && !cfg!(windows)
                        && attempt < 20 =>
                {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(_) => {
                    let install = if cfg!(windows) {
                        "irm https://raw.githubusercontent.com/editide/libreta/main/install.ps1 | iex"
                    } else {
                        "curl -fsSL https://raw.githubusercontent.com/editide/libreta/main/install.sh | sh"
                    };
                    return Err(BookError(format!(
                        "reading a book needs Libreta, and there is no {} on the path; install it with `{install}`, or point PINTURA_LIBRETA at it",
                        self.executable
                    )));
                }
            }
        }
        unreachable!()
    }

    /// Exact values as the view shows them, negating each cell Libreta marks contra.
    pub fn signed(
        exact: Option<Vec<Option<String>>>,
        contra: Option<&[bool]>,
    ) -> Option<Vec<Option<String>>> {
        let Some(exact) = exact else {
            return None;
        };
        let Some(contra) = contra else {
            return Some(exact);
        };
        Some(
            exact
                .into_iter()
                .enumerate()
                .map(|(col, value)| match value {
                    Some(v) if contra.get(col).copied().unwrap_or(false) && v != "0" => {
                        if let Some(rest) = v.strip_prefix('-') {
                            Some(rest.to_string())
                        } else {
                            Some(format!("-{v}"))
                        }
                    }
                    other => other,
                })
                .collect(),
        )
    }
    pub fn session(&self) -> Box<dyn BookReader + '_> {
        Box::new(BookSession {
            reader: self,
            stamps: Mutex::new(HashMap::new()),
        })
    }

    pub fn at<'a>(&'a self, tree: &'a GitTree) -> Box<dyn BookReader + 'a> {
        Box::new(AtRevision { reader: self, tree })
    }
}

impl BookReader for LibretaReader {
    fn lines(&self, root: &str) -> Result<IndexMap<String, BookLine>, BookError> {
        let stamp = self.stamp(root);
        self.lines_with_stamp(root, &stamp)
    }

    fn view(&self, root: &str, id: &str) -> Result<BookView, BookError> {
        let stamp = self.stamp(root);
        self.view_with_stamp(root, id, &stamp)
    }

    fn page(&self, root: &str) -> Result<String, BookError> {
        let stamp = self.stamp(root);
        self.page_with_stamp(root, &stamp)
    }

    fn open_session(&self) -> Option<Box<dyn BookReader + '_>> {
        Some(self.session())
    }

    fn at_tree<'a>(&'a self, tree: &'a GitTree) -> Option<Box<dyn BookReader + 'a>> {
        Some(self.at(tree))
    }
}

struct BookSession<'a> {
    reader: &'a LibretaReader,
    stamps: Mutex<HashMap<String, String>>,
}

impl BookSession<'_> {
    fn stamp_for(&self, root: &str) -> String {
        {
            let guard = self.stamps.lock().unwrap();
            if let Some(s) = guard.get(root) {
                return s.clone();
            }
        }
        let s = self.reader.stamp(root);
        let mut guard = self.stamps.lock().unwrap();
        guard.entry(root.to_string()).or_insert(s).clone()
    }
}

impl BookReader for BookSession<'_> {
    fn lines(&self, root: &str) -> Result<IndexMap<String, BookLine>, BookError> {
        let stamp = self.stamp_for(root);
        self.reader.lines_with_stamp(root, &stamp)
    }

    fn view(&self, root: &str, id: &str) -> Result<BookView, BookError> {
        let stamp = self.stamp_for(root);
        self.reader.view_with_stamp(root, id, &stamp)
    }

    fn page(&self, root: &str) -> Result<String, BookError> {
        let stamp = self.stamp_for(root);
        self.reader.page_with_stamp(root, &stamp)
    }
}

struct AtRevision<'a> {
    reader: &'a LibretaReader,
    tree: &'a GitTree,
}

impl BookReader for AtRevision<'_> {
    fn lines(&self, root: &str) -> Result<IndexMap<String, BookLine>, BookError> {
        let commit = self.tree.commit.as_str();
        let ans = self.reader.kept(
            self.tree.book_key(Path::new(root)),
            "lines",
            || self.reader.run(root, &["--lines", "--json", "--at", commit]),
            |output| {
                Ok(CachedAnswer::Lines(Arc::new(LibretaReader::parse_lines(
                    output,
                )?)))
            },
        )?;
        match ans {
            CachedAnswer::Lines(map) => Ok((*map).clone()),
            _ => unreachable!(),
        }
    }

    fn view(&self, root: &str, id: &str) -> Result<BookView, BookError> {
        LibretaReader::require_view(id)?;
        let commit = self.tree.commit.as_str();
        let ans = self.reader.kept(
            self.tree.book_key(Path::new(root)),
            &format!("view {id}"),
            || {
                self.reader
                    .run(root, &["--view", id, "--json", "--at", commit])
            },
            |output| {
                Ok(CachedAnswer::View(Arc::new(LibretaReader::parse_view(
                    output,
                )?)))
            },
        )?;
        match ans {
            CachedAnswer::View(view) => Ok((*view).clone()),
            _ => unreachable!(),
        }
    }

    fn page(&self, root: &str) -> Result<String, BookError> {
        let commit = self.tree.commit.as_str();
        let ans = self.reader.kept(
            self.tree.book_key(Path::new(root)),
            "page",
            || self.reader.export(root, &["--at", commit]),
            |page| Ok(CachedAnswer::Page(Arc::new(page.to_string()))),
        )?;
        match ans {
            CachedAnswer::Page(page) => Ok((*page).clone()),
            _ => unreachable!(),
        }
    }
}

#[derive(Deserialize)]
struct LineAnswer {
    name: String,
    error: Option<String>,
    label: Option<String>,
    units: Option<String>,
    columns: Option<Vec<String>>,
    exact: Option<Vec<Option<String>>>,
    display: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct ViewAnswer {
    id: String,
    columns: Vec<ColumnAnswer>,
    rows: Vec<RowAnswer>,
}

#[derive(Deserialize)]
struct ColumnAnswer {
    name: String,
    label: String,
}

#[derive(Deserialize)]
struct RowAnswer {
    name: Option<String>,
    label: Option<String>,
    kind: String,
    style: Option<String>,
    indent: Option<i32>,
    exact: Option<Vec<Option<String>>>,
    display: Option<Vec<String>>,
    contra: Option<Vec<bool>>,
    cells: Option<Vec<BookCell>>,
}

/// What the reference shows: its format's spelling of the exact number or date, or Libreta's own.
pub fn spell_reference(
    line: &BookLine,
    column: usize,
    format: Option<&NumberFormat>,
) -> Option<String> {
    let Some(format) = format else {
        return line.display.get(column).cloned();
    };
    let exact = line.exact.get(column).and_then(|v| v.as_deref());
    if format.date.is_some() {
        return iso_date(exact.unwrap_or("")).map(|date| format.spell_date(date));
    }
    exact
        .and_then(PlainNumber::try_parse)
        .map(|value| format.spell(value))
}

pub trait ReferenceExt {
    fn spell(line: &BookLine, column: usize, format: Option<&NumberFormat>) -> Option<String>;
}

impl ReferenceExt for Reference {
    fn spell(line: &BookLine, column: usize, format: Option<&NumberFormat>) -> Option<String> {
        spell_reference(line, column, format)
    }
}
