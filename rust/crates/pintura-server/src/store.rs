use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, RwLock, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use chrono::Local;
use notify::event::ModifyKind;
use notify::{Config, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use pintura_loader::{BookReader, PresentationLoader};
use pintura_model::{DiskFiles, FileSystem, Presentation, Revisions, json};
use pintura_scene::{DeckPayload, PayloadBuilder, SlideScene, ThemeView, ThemeViewPayload};
use tokio::sync::watch;

const RELOAD_DELAY: Duration = Duration::from_millis(120);
const SOURCE_EXTENSIONS: [&str; 8] = [
    "yaml", "csv", "png", "jpg", "jpeg", "gif", "svg", "webp",
];

#[derive(Clone)]
struct Snapshot {
    deck: DeckPayload,
    deck_json: String,
    media: HashSet<String>,
    presentation: Option<Arc<Presentation>>,
    theme: Option<ThemeViewPayload>,
}

fn empty_deck() -> DeckPayload {
    DeckPayload {
        name: String::new(),
        size: vec![960.0, 540.0],
        version: 0,
        error: None,
        sections: Vec::new(),
        slides: Vec::new(),
        variants: Vec::new(),
        picks: Vec::new(),
        resolved: Vec::new(),
        comments: Vec::new(),
        fonts: Vec::new(),
    }
}

struct WatchersState {
    disposed: bool,
    watchers: Vec<RecommendedWatcher>,
    source_watchers: HashMap<PathBuf, RecommendedWatcher>,
}

struct DebounceState {
    disposed: bool,
    deadline: Option<Instant>,
}

struct DebounceControl {
    state: Mutex<DebounceState>,
    cv: Condvar,
}

/// Holds the page's payload and rebuilds it when the presentation or its theme changes on disk.
/// A load error keeps the last good slides, so the page shows the error without losing its place.
pub struct PresentationStore {
    root: PathBuf,
    assets: PathBuf,
    log: Arc<Mutex<dyn Write + Send + Sync>>,
    books: Option<Arc<dyn BookReader>>,
    ready_tx: watch::Sender<bool>,
    ready_rx: watch::Receiver<bool>,
    events_tx: watch::Sender<(i64, i64, i64)>,
    gate: Mutex<WatchersState>,
    rebuild_mutex: Mutex<()>,
    snapshot: RwLock<Snapshot>,
    drawn: Mutex<Option<String>>,
    // Seeded from the clock, so a page that outlived a restart sees a new version and reloads.
    version: AtomicI64,
    asset_version: AtomicI64,
    head_version: AtomicI64,
    change_version: AtomicI64,
    dirty: AtomicBool,
    debounce: Arc<DebounceControl>,
    debounce_thread: Mutex<Option<JoinHandle<()>>>,
    self_weak: OnceLock<Weak<Self>>,
}

impl PresentationStore {
    pub fn new(
        root: impl Into<PathBuf>,
        assets: impl Into<PathBuf>,
        log: Arc<Mutex<dyn Write + Send + Sync>>,
        books: Option<Arc<dyn BookReader>>,
        background: bool,
    ) -> Arc<Self> {
        let initial_deck = empty_deck();
        let initial_json = json::to_string(&initial_deck).unwrap_or_else(|_| "{}".to_string());
        let initial_version = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as i64;
        let (ready_tx, ready_rx) = watch::channel(false);
        let (events_tx, _) = watch::channel((initial_version, 0, 0));

        let store = Arc::new(Self {
            root: root.into(),
            assets: assets.into(),
            log,
            books,
            ready_tx,
            ready_rx,
            events_tx,
            gate: Mutex::new(WatchersState {
                disposed: false,
                watchers: Vec::new(),
                source_watchers: HashMap::new(),
            }),
            rebuild_mutex: Mutex::new(()),
            snapshot: RwLock::new(Snapshot {
                deck: initial_deck,
                deck_json: initial_json,
                media: HashSet::new(),
                presentation: None,
                theme: None,
            }),
            drawn: Mutex::new(None),
            version: AtomicI64::new(initial_version),
            asset_version: AtomicI64::new(0),
            head_version: AtomicI64::new(0),
            change_version: AtomicI64::new(0),
            dirty: AtomicBool::new(true),
            debounce: Arc::new(DebounceControl {
                state: Mutex::new(DebounceState {
                    disposed: false,
                    deadline: None,
                }),
                cv: Condvar::new(),
            }),
            debounce_thread: Mutex::new(None),
            self_weak: OnceLock::new(),
        });
        let _ = store.self_weak.set(Arc::downgrade(&store));

        let weak = Arc::downgrade(&store);
        let debounce_clone = Arc::clone(&store.debounce);
        let handle = std::thread::Builder::new()
            .name("pintura-store-debounce".to_string())
            .spawn(move || Self::debounce_loop(weak, debounce_clone))
            .expect("spawn store debounce thread");
        *store.debounce_thread.lock().unwrap() = Some(handle);

        if !background {
            store.rebuild();
        }
        store.watch_assets();
        store.watch_git();
        if background {
            let bg = Arc::clone(&store);
            std::thread::Builder::new()
                .name("pintura-store-init".to_string())
                .spawn(move || bg.rebuild())
                .expect("spawn store initial load thread");
        }
        store
    }

    pub fn stdout_log() -> Arc<Mutex<dyn Write + Send + Sync>> {
        Arc::new(Mutex::new(std::io::stdout()))
    }

    pub fn null_log() -> Arc<Mutex<dyn Write + Send + Sync>> {
        Arc::new(Mutex::new(std::io::sink()))
    }

    pub async fn ready(&self) {
        let mut rx = self.ready_rx.clone();
        let _ = rx.wait_for(|&r| r).await;
    }

    pub fn is_ready(&self) -> bool {
        *self.ready_rx.borrow()
    }

    pub fn subscribe_events(&self) -> watch::Receiver<(i64, i64, i64)> {
        self.events_tx.subscribe()
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn assets(&self) -> &Path {
        &self.assets
    }

    pub fn books(&self) -> Option<Arc<dyn BookReader>> {
        self.books.clone()
    }

    pub fn deck(&self) -> DeckPayload {
        self.snapshot
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .deck
            .clone()
    }

    /// The current `Deck` already serialized for `/api/presentation`.
    pub fn deck_json(&self) -> String {
        self.snapshot
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .deck_json
            .clone()
    }

    pub fn version(&self) -> i64 {
        self.version.load(Ordering::SeqCst)
    }

    /// The model behind `Deck`, for the inspector; `None` until a load succeeds.
    pub fn presentation(&self) -> Option<Arc<Presentation>> {
        self.snapshot
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .presentation
            .clone()
    }

    /// What the theme view draws; `None` until a load succeeds.
    pub fn theme(&self) -> Option<ThemeViewPayload> {
        self.snapshot
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .theme
            .clone()
    }

    /// Bumped when the page's own files change; the browser reloads itself in response.
    pub fn asset_version(&self) -> i64 {
        self.asset_version.load(Ordering::SeqCst)
    }

    /// Bumped when a branch or HEAD moves, by a commit or a checkout, which changes what the page compares
    /// against though no slide changed.
    pub fn head_version(&self) -> i64 {
        self.head_version.load(Ordering::SeqCst)
    }

    /// Bumped on every file change or reload, even when what the page draws doesn't change, so git status
    /// caches don't stay stale.
    pub fn change_version(&self) -> i64 {
        self.change_version.load(Ordering::SeqCst)
    }

    /// Reloads now rather than after the watcher's debounce. The version moves only if what the page draws
    /// changed, so an open tab doesn't redraw for nothing.
    pub fn refresh(&self) {
        self.rebuild();
    }

    /// Reloads only when a watcher saw a change since the last build.
    pub fn refresh_if_dirty(&self) {
        if self.dirty.load(Ordering::SeqCst) {
            self.rebuild();
        }
    }

    /// Only pictures the presentation places and fonts its theme ships may be requested.
    pub fn try_get_media(&self, path: &str) -> Option<&'static str> {
        let content_type = Self::served_type(path)?;
        let has_media = self
            .snapshot
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .media
            .contains(path);
        if has_media && Path::new(path).is_file() {
            Some(content_type)
        } else {
            None
        }
    }

    /// A picture's type, or a font's, which the page loads but no slide may place.
    pub fn served_type(path: &str) -> Option<&'static str> {
        PayloadBuilder::served_type(path)
    }

    /// Every picture the layouts, the slides and the variants of open picks place, and every font the theme
    /// ships.
    pub fn media(presentation: &Presentation) -> HashSet<String> {
        PayloadBuilder::presentation_media(presentation)
    }

    pub fn media_url(files: &dyn FileSystem, path: &str, fill: Option<&str>) -> String {
        PayloadBuilder::media_url(files, path, fill)
    }

    pub fn media_url_disk(path: &str, fill: Option<&str>) -> String {
        PayloadBuilder::media_url(&DiskFiles, path, fill)
    }

    pub fn dispose(&self) {
        {
            let mut gate = self.gate.lock().unwrap_or_else(|e| e.into_inner());
            gate.disposed = true;
            gate.watchers.clear();
            gate.source_watchers.clear();
        }
        {
            let mut deb = self.debounce.state.lock().unwrap_or_else(|e| e.into_inner());
            deb.disposed = true;
            deb.deadline = None;
            self.debounce.cv.notify_all();
        }
        let handle = self
            .debounce_thread
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(h) = handle {
            if h.thread().id() != std::thread::current().id() {
                let _ = h.join();
            }
        }
        // Dispose can race a callback that already entered rebuild.
        let _rebuild = self.rebuild_mutex.lock().unwrap_or_else(|e| e.into_inner());
    }

    fn notify_events(&self) {
        let tuple = (
            self.version(),
            self.asset_version(),
            self.head_version(),
        );
        let _ = self.events_tx.send(tuple);
    }

    fn watch_assets(self: &Arc<Self>) {
        if !self.assets.is_dir() {
            return;
        }
        let weak = Arc::downgrade(self);
        let watcher = RecommendedWatcher::new(
            move |res: notify::Result<Event>| {
                let Some(store) = weak.upgrade() else {
                    return;
                };
                match res {
                    Ok(ev) if matches!(ev.kind, EventKind::Access(_)) => {}
                    Ok(_) | Err(_) => {
                        store.asset_version.fetch_add(1, Ordering::SeqCst);
                        store.notify_events();
                    }
                }
            },
            Config::default(),
        );
        if let Ok(mut w) = watcher {
            if w.watch(&self.assets, RecursiveMode::Recursive).is_ok() {
                let mut gate = self.gate.lock().unwrap_or_else(|e| e.into_inner());
                if !gate.disposed {
                    gate.watchers.push(w);
                }
            }
        }
    }

    /// Watches HEAD, packed-refs, and the refs folder rather than all of git's folder, whose objects churn.
    fn watch_git(self: &Arc<Self>) {
        for folder in Revisions::git_folders(&self.root) {
            let folder_path = PathBuf::from(&folder);
            if !folder_path.is_dir() {
                continue;
            }
            let weak = Arc::downgrade(self);
            if let Ok(mut w) = RecommendedWatcher::new(
                move |res: notify::Result<Event>| {
                    let Some(store) = weak.upgrade() else {
                        return;
                    };
                    if let Ok(ev) = res {
                        if matches!(ev.kind, EventKind::Access(_)) {
                            return;
                        }
                        let is_head_or_packed = ev.paths.iter().any(|p| {
                            matches!(
                                p.file_name().and_then(|n| n.to_str()),
                                Some("HEAD") | Some("packed-refs")
                            )
                        });
                        if is_head_or_packed {
                            store.head_version.fetch_add(1, Ordering::SeqCst);
                            store.notify_events();
                        }
                    }
                },
                Config::default(),
            ) {
                if w.watch(&folder_path, RecursiveMode::NonRecursive).is_ok() {
                    let mut gate = self.gate.lock().unwrap_or_else(|e| e.into_inner());
                    if !gate.disposed {
                        gate.watchers.push(w);
                    }
                }
            }

            let refs = folder_path.join("refs");
            if refs.is_dir() {
                let weak_refs = Arc::downgrade(self);
                if let Ok(mut w) = RecommendedWatcher::new(
                    move |res: notify::Result<Event>| {
                        let Some(store) = weak_refs.upgrade() else {
                            return;
                        };
                        if let Ok(ev) = res {
                            if matches!(ev.kind, EventKind::Access(_)) {
                                return;
                            }
                            store.head_version.fetch_add(1, Ordering::SeqCst);
                            store.notify_events();
                        }
                    },
                    Config::default(),
                ) {
                    if w.watch(&refs, RecursiveMode::Recursive).is_ok() {
                        let mut gate = self.gate.lock().unwrap_or_else(|e| e.into_inner());
                        if !gate.disposed {
                            gate.watchers.push(w);
                        }
                    }
                }
            }
        }
    }

    /// Watches the presentation and whichever theme and books it names, which can change with any save.
    fn refresh_source_watchers(&self, folders: &[PathBuf]) {
        let mut wanted = HashSet::new();
        for folder in folders {
            if folder.is_dir() {
                for linked in Self::linked(folder) {
                    wanted.insert(linked);
                }
            }
        }
        let mut gate = self.gate.lock().unwrap_or_else(|e| e.into_inner());
        if gate.disposed {
            return;
        }
        gate.source_watchers.retain(|k, _| wanted.contains(k));
        for folder in wanted {
            if gate.source_watchers.contains_key(&folder) {
                continue;
            }
            let Some(weak) = self.self_weak.get().cloned() else {
                continue;
            };
            if let Ok(mut w) = RecommendedWatcher::new(
                move |res: notify::Result<Event>| {
                    let Some(store) = weak.upgrade() else {
                        return;
                    };
                    match res {
                        Ok(ev) => store.on_changed(ev),
                        Err(_) => store.schedule_reload(),
                    }
                },
                Config::default(),
            ) {
                if w.watch(&folder, RecursiveMode::Recursive).is_ok() {
                    gate.source_watchers.insert(folder, w);
                }
            }
        }
    }

    /// The folder and the target of every linked folder inside it, which a watcher doesn't follow though
    /// the loader and Libreta do.
    fn linked(folder: &Path) -> Vec<PathBuf> {
        let mut folders = vec![folder.to_path_buf()];
        let mut visited = HashSet::new();
        if let Ok(canon) = fs::canonicalize(folder) {
            visited.insert(canon);
        }
        Self::walk_linked(folder, &mut folders, &mut visited);
        folders
    }

    fn walk_linked(dir: &Path, out: &mut Vec<PathBuf>, visited: &mut HashSet<PathBuf>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                if let Ok(target) = fs::canonicalize(&path) {
                    if target.is_dir() {
                        out.push(target);
                    }
                }
            } else if meta.is_dir() {
                if let Ok(canon) = fs::canonicalize(&path) {
                    if visited.insert(canon) {
                        Self::walk_linked(&path, out, visited);
                    }
                }
            }
        }
    }

    fn on_changed(&self, event: Event) {
        if matches!(event.kind, EventKind::Access(_)) {
            return;
        }
        self.change_version.fetch_add(1, Ordering::SeqCst);
        let is_delete_or_rename = matches!(
            event.kind,
            EventKind::Remove(_)
                | EventKind::Modify(ModifyKind::Name(_))
                | EventKind::Any
                | EventKind::Other
        );
        let is_source = is_delete_or_rename
            || event.paths.iter().any(|p| {
                p.is_dir()
                    || p.extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|ext| {
                            SOURCE_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str())
                        })
            });
        if is_source {
            self.schedule_reload();
        }
    }

    fn schedule_reload(&self) {
        self.dirty.store(true, Ordering::SeqCst);
        let mut deb = self.debounce.state.lock().unwrap_or_else(|e| e.into_inner());
        if deb.disposed {
            return;
        }
        deb.deadline = Some(Instant::now() + RELOAD_DELAY);
        self.debounce.cv.notify_all();
    }

    fn debounce_loop(weak: Weak<Self>, control: Arc<DebounceControl>) {
        loop {
            let should_rebuild: bool;
            {
                let mut deb = control.state.lock().unwrap_or_else(|e| e.into_inner());
                loop {
                    if deb.disposed {
                        return;
                    }
                    match deb.deadline {
                        None => {
                            deb = control.cv.wait(deb).unwrap_or_else(|e| e.into_inner());
                        }
                        Some(dl) => {
                            let now = Instant::now();
                            if now >= dl {
                                deb.deadline = None;
                                should_rebuild = true;
                                break;
                            }
                            let (next, _) = control
                                .cv
                                .wait_timeout(deb, dl - now)
                                .unwrap_or_else(|e| e.into_inner());
                            deb = next;
                        }
                    }
                }
            }
            if should_rebuild {
                let Some(store) = weak.upgrade() else {
                    break;
                };
                store.rebuild();
            }
        }
    }

    fn rebuild(&self) {
        let _guard = self.rebuild_mutex.lock().unwrap_or_else(|e| e.into_inner());
        self.load();
        let _ = self.ready_tx.send(true);
    }

    fn load(&self) {
        {
            let gate = self.gate.lock().unwrap_or_else(|e| e.into_inner());
            if gate.disposed {
                return;
            }
        }
        self.dirty.store(false, Ordering::SeqCst);
        self.change_version.fetch_add(1, Ordering::SeqCst);
        let next = self.version() + 1;

        let books_ref = self.books.as_deref();
        let presentation = match PresentationLoader::load(&self.root, None, books_ref, None) {
            Ok(p) => Arc::new(p),
            Err(err) => {
                let message = err.to_string();
                let mut folders = vec![self.root.clone()];
                folders.extend(self.theme_folders());
                self.refresh_source_watchers(&folders);

                let unchanged = {
                    let prev = self.snapshot.read().unwrap_or_else(|e| e.into_inner());
                    prev.deck.error.as_deref() == Some(message.as_str())
                };
                if unchanged {
                    return;
                }
                {
                    let mut snap = self.snapshot.write().unwrap_or_else(|e| e.into_inner());
                    let mut errored = snap.deck.clone();
                    errored.version = next;
                    errored.error = Some(message.clone());
                    let errored_json =
                        json::to_string(&errored).unwrap_or_else(|_| "{}".to_string());
                    snap.deck = errored;
                    snap.deck_json = errored_json;
                }
                self.version.store(next, Ordering::SeqCst);
                self.notify_events();
                self.write_log(&format!("  error     {}  {message}", Local::now().format("%H:%M:%S")));
                return;
            }
        };

        let mut scenes: HashMap<String, SlideScene> = HashMap::new();
        let mut deck = PayloadBuilder::build(
            &presentation,
            next,
            |path, fill| Self::media_url_disk(path, fill),
            Some(&mut scenes),
        );
        let theme = ThemeView::build(
            &presentation,
            |path, fill| Self::media_url_disk(path, fill),
            Some(&mut scenes),
        );
        let deck_json = json::to_string(&deck).unwrap_or_else(|_| "{}".to_string());
        deck.version = 0;
        let drawn_json = format!(
            "{}{}",
            json::to_string(&deck).unwrap_or_default(),
            json::to_string(&theme).unwrap_or_default()
        );
        deck.version = next;

        let mut folders = vec![self.root.clone(), PathBuf::from(&presentation.theme.root)];
        folders.extend(
            presentation
                .books
                .values()
                .map(|book| PathBuf::from(&book.root)),
        );
        self.refresh_source_watchers(&folders);

        let media = Self::media(&presentation);
        let no_previous_error = self
            .snapshot
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .deck
            .error
            .is_none();

        let mut drawn_guard = self.drawn.lock().unwrap_or_else(|e| e.into_inner());
        if drawn_guard.as_deref() == Some(drawn_json.as_str()) && no_previous_error {
            // Lines can move without the drawing changing, and the inspector reports them.
            let mut snap = self.snapshot.write().unwrap_or_else(|e| e.into_inner());
            snap.presentation = Some(presentation);
            snap.theme = Some(theme);
            return;
        }
        *drawn_guard = Some(drawn_json);
        drop(drawn_guard);

        let slide_errors: Vec<String> = deck
            .slides
            .iter()
            .filter_map(|s| s.error.clone())
            .collect();
        let slide_count = deck.slides.len();

        {
            let mut snap = self.snapshot.write().unwrap_or_else(|e| e.into_inner());
            *snap = Snapshot {
                deck,
                deck_json,
                media,
                presentation: Some(presentation),
                theme: Some(theme),
            };
        }
        self.version.store(next, Ordering::SeqCst);
        self.notify_events();

        let now = Local::now().format("%H:%M:%S");
        for err in slide_errors {
            self.write_log(&format!("  error     {now}  {err}"));
        }
        self.write_log(&format!("  reloaded  {now}  {slide_count} slides"));
    }

    // A presentation that fails to load still names its theme and books often enough to keep watching them.
    fn theme_folders(&self) -> Vec<PathBuf> {
        let gate = self.gate.lock().unwrap_or_else(|e| e.into_inner());
        gate.source_watchers
            .keys()
            .filter(|folder| *folder != &self.root)
            .cloned()
            .collect()
    }

    fn write_log(&self, line: &str) {
        if let Ok(mut w) = self.log.lock() {
            let _ = writeln!(w, "{line}");
        }
    }
}

impl Drop for PresentationStore {
    fn drop(&mut self) {
        self.dispose();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;

    fn workspace_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf()
    }

    fn copy_dir_all(src: &Path, dst: &Path) -> std::io::Result<()> {
        fs::create_dir_all(dst)?;
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            let ty = entry.file_type()?;
            if ty.is_dir() {
                copy_dir_all(&entry.path(), &dst.join(entry.file_name()))?;
            } else {
                fs::copy(entry.path(), dst.join(entry.file_name()))?;
            }
        }
        Ok(())
    }

    #[test]
    fn synchronous_load_populates_deck_theme_and_media() {
        let ws = workspace_root();
        let example = ws.join("presentations/example");
        let wwwroot = ws.join("src/Pintura/wwwroot");
        let log_buf = Arc::new(Mutex::new(Vec::<u8>::new()));
        let log: Arc<Mutex<dyn Write + Send + Sync>> = log_buf.clone();
        let store = PresentationStore::new(&example, &wwwroot, log, None, false);

        assert!(store.is_ready());
        assert!(store.presentation().is_some());
        assert!(store.theme().is_some());
        let deck = store.deck();
        assert!(deck.error.is_none());
        assert_eq!(deck.slides.len(), 6);
        assert!(store.deck_json().contains("\"name\":"));

        let log_str = String::from_utf8(log_buf.lock().unwrap().clone()).unwrap();
        assert!(log_str.contains("reloaded"));
        assert!(log_str.contains("6 slides"));
    }

    #[test]
    fn load_error_keeps_previous_good_slides_and_dedups_error_version() {
        let ws = workspace_root();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let tmp = env::temp_dir().join(format!(
            "pintura-store-test-{}-{nanos}",
            std::process::id()
        ));
        let deck_dir = tmp.join("deck");
        let theme_dir = tmp.join("theme");
        let wwwroot = tmp.join("wwwroot");
        fs::create_dir_all(&wwwroot).unwrap();
        copy_dir_all(&ws.join("presentations/example"), &deck_dir).unwrap();
        copy_dir_all(&ws.join("themes/acme"), &theme_dir).unwrap();
        let manifest_path = deck_dir.join("presentation.yaml");
        let orig_manifest = fs::read_to_string(&manifest_path).unwrap();
        let patched_manifest = orig_manifest.replace("../../themes/acme", "../theme");
        fs::write(&manifest_path, &patched_manifest).unwrap();

        let store = PresentationStore::new(&deck_dir, &wwwroot, PresentationStore::null_log(), None, false);
        let good_version = store.version();
        assert_eq!(store.deck().slides.len(), 6);
        assert!(store.deck().error.is_none());

        // Break presentation.yaml -> keeps previous 6 slides, sets error, bumps version once.
        fs::write(&manifest_path, "name: [unclosed").unwrap();
        store.refresh();
        let err_version = store.version();
        assert!(err_version > good_version);
        let errored = store.deck();
        assert!(errored.error.is_some());
        assert_eq!(errored.slides.len(), 6);

        // Same error again -> does not bump version again.
        store.refresh();
        assert_eq!(store.version(), err_version);

        // Restore -> error clears and version bumps.
        fs::write(&manifest_path, &patched_manifest).unwrap();
        store.refresh();
        assert!(store.version() > err_version);
        assert!(store.deck().error.is_none());

        // Unchanged refresh -> version does not bump.
        let v_before = store.version();
        store.refresh();
        assert_eq!(store.version(), v_before);

        drop(store);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn background_load_signals_ready() {
        let ws = workspace_root();
        let example = ws.join("presentations/example");
        let wwwroot = ws.join("src/Pintura/wwwroot");
        let store = PresentationStore::new(&example, &wwwroot, PresentationStore::null_log(), None, true);
        store.ready().await;
        assert!(store.is_ready());
        assert!(store.presentation().is_some());
    }

    #[test]
    fn comment_deserializes_without_id_and_patcher_rewrite_does_not_deadlock_under_files_gate() {
        let c: pintura_model::Comment =
            serde_json::from_str(r#"{"slide":"s1","at":[10,20],"text":"hello"}"#).unwrap();
        assert_eq!(c.id, "");
        assert_eq!(c.slide, "s1");
        assert_eq!(c.at, vec![10.0, 20.0]);
        assert_eq!(c.text, "hello");

        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let tmp = env::temp_dir().join(format!(
            "pintura-patcher-gate-test-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&tmp).unwrap();
        let file = tmp.join("slide.yaml");
        fs::write(&file, "layout: title\ntitle: Before\n").unwrap();

        let _guard = pintura_edit::files_gate().lock().unwrap();
        let mut tx = pintura_edit::FileTransaction::new();
        let edit = pintura_edit::ValueEdit {
            path: "title".to_string(),
            source: Some("Before".to_string()),
            paragraphs: Some(vec!["After".to_string()]),
            ..Default::default()
        };
        let ctx = pintura_model::MarkupContext::for_presentation(
            &pintura_model::Presentation::default(),
        );
        let undo = pintura_edit::Patcher::apply_to_file(
            &file,
            &[edit],
            &ctx,
            Some(&mut tx),
        )
        .unwrap();
        assert_eq!(undo.len(), 1);
        assert!(fs::read_to_string(&file).unwrap().contains("After"));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn blank_line_edit_updates_presentation_without_bumping_drawn_version() {
        let ws = workspace_root();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let tmp = env::temp_dir().join(format!(
            "pintura-store-drawn-test-{}-{nanos}",
            std::process::id()
        ));
        let deck_dir = tmp.join("deck");
        let theme_dir = tmp.join("theme");
        let wwwroot = tmp.join("wwwroot");
        fs::create_dir_all(&wwwroot).unwrap();
        copy_dir_all(&ws.join("presentations/example"), &deck_dir).unwrap();
        copy_dir_all(&ws.join("themes/acme"), &theme_dir).unwrap();
        let manifest_path = deck_dir.join("presentation.yaml");
        let orig_manifest = fs::read_to_string(&manifest_path).unwrap();
        fs::write(
            &manifest_path,
            orig_manifest.replace("../../themes/acme", "../theme"),
        )
        .unwrap();

        let store = PresentationStore::new(
            &deck_dir,
            &wwwroot,
            PresentationStore::null_log(),
            None,
            false,
        );
        let initial_version = store.version();
        let slide_id = store.deck().slides[0].id.clone();
        let slide_path = deck_dir.join("slides").join(format!("{slide_id}.yaml"));
        let orig_slide = fs::read_to_string(&slide_path).unwrap();

        // Prepending a blank line shifts YAML line numbers without changing anything drawn.
        fs::write(&slide_path, format!("\n{orig_slide}")).unwrap();
        store.refresh();
        assert_eq!(store.version(), initial_version);
        let pres = store.presentation().unwrap();
        let moved_slide = pres.slides.iter().find(|s| s.id == slide_id).unwrap();
        assert_eq!(moved_slide.origin.line, 2);

        drop(store);
        let _ = fs::remove_dir_all(&tmp);
    }
}
