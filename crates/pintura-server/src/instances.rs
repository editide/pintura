use std::env;
use std::fs;
use std::io;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, UNIX_EPOCH};

use pintura_model::{Temporary, full_path};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::watch;

/// A running server. A headless one serves only `--screenshot` and `--check`. Either is borrowed
/// to draw only by the build that started it, since it loads slides with that build's code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ServerInstance {
    pub process_id: u32,
    pub root: String,
    pub port: u16,
    #[serde(default)]
    pub headless: bool,
    #[serde(default)]
    pub build: Option<String>,
    #[serde(default)]
    pub started: Option<i64>,
}

impl ServerInstance {
    pub fn new(
        process_id: u32,
        root: impl Into<String>,
        port: u16,
        headless: bool,
        build: Option<String>,
        started: Option<i64>,
    ) -> Self {
        Self {
            process_id,
            root: root.into(),
            port,
            headless,
            build,
            started,
        }
    }

    pub fn url(&self) -> String {
        if self.headless {
            format!("http://127.0.0.1:{}", self.port)
        } else {
            format!("http://localhost:{}", self.port)
        }
    }

    pub fn current_build() -> String {
        let mut hasher = Sha256::new();
        if let Ok(exe) = env::current_exe() {
            hasher.update(exe.to_string_lossy().as_bytes());
            if let Ok(meta) = fs::metadata(&exe) {
                hasher.update(meta.len().to_le_bytes());
                if let Ok(mtime) = meta.modified() {
                    if let Ok(dur) = mtime.duration_since(UNIX_EPOCH) {
                        hasher.update(dur.as_nanos().to_le_bytes());
                    }
                }
            }
        } else {
            hasher.update(env!("CARGO_PKG_VERSION").as_bytes());
        }
        let digest = hasher.finalize();
        hex_lower(&digest[..16])
    }
}

/// One file per running server, so a second launch of the same presentation reuses the first rather than
/// starting another on the next port. A server killed without cleanup leaves its file for the next lookup to prune.
#[derive(Debug, Clone)]
pub struct InstanceRegistry {
    folder: PathBuf,
}

impl InstanceRegistry {
    const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);

    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self {
            folder: folder.into(),
        }
    }

    pub fn default_registry() -> Self {
        Self::new(Temporary::folder(&["instances"]))
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn register(&self, instance: &ServerInstance) -> io::Result<()> {
        fs::create_dir_all(&self.folder)?;
        let path = self.record_path(instance.process_id);
        let pending = self
            .folder
            .join(format!("{}.json.tmp", instance.process_id));
        let json = serde_json::to_string(instance)
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
        fs::write(&pending, json)?;
        fs::rename(&pending, &path)?;
        Ok(())
    }

    pub fn unregister(&self, instance: &ServerInstance) {
        let _ = fs::remove_file(self.record_path(instance.process_id));
    }

    /// Lock file path serializing headless server startup for `root`.
    pub fn lock_path(&self, root: &Path) -> io::Result<PathBuf> {
        fs::create_dir_all(&self.folder)?;
        let normalized = normalize_root(root);
        let key = if cfg!(target_os = "linux") {
            normalized
        } else {
            normalized.to_lowercase()
        };
        let digest = Sha256::digest(key.as_bytes());
        let hash = hex_lower(&digest[..8]);
        Ok(self.folder.join(format!("lock-{hash}.lock")))
    }

    pub fn find(&self, root: &Path, headless: bool) -> Option<ServerInstance> {
        if !self.folder.is_dir() {
            return None;
        }
        let wanted = normalize_root(root);
        let entries = fs::read_dir(&self.folder).ok()?;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") || !path.is_file() {
                continue;
            }
            let Some(instance) = Self::read(&path) else {
                let _ = fs::remove_file(&path);
                continue;
            };
            if !Self::answers(&instance) {
                let _ = fs::remove_file(&path);
                continue;
            }
            if instance.headless == headless
                && same_path(&normalize_root(Path::new(&instance.root)), &wanted)
            {
                return Some(instance);
            }
        }
        None
    }

    /// The server the process registered, once it answers.
    pub fn find_by_pid(&self, process_id: u32) -> Option<ServerInstance> {
        let path = self.record_path(process_id);
        if !path.is_file() {
            return None;
        }
        let instance = Self::read(&path)?;
        if Self::answers(&instance) {
            Some(instance)
        } else {
            None
        }
    }

    fn record_path(&self, process_id: u32) -> PathBuf {
        self.folder.join(format!("{process_id}.json"))
    }

    fn read(path: &Path) -> Option<ServerInstance> {
        let text = fs::read_to_string(path).ok()?;
        serde_json::from_str(&text).ok()
    }

    // Both, because a dead server's process id or port can be reused by an unrelated program.
    fn answers(instance: &ServerInstance) -> bool {
        if !process_alive(instance.process_id) {
            return false;
        }
        let addr = SocketAddr::from(([127, 0, 0, 1], instance.port));
        TcpStream::connect_timeout(&addr, Self::CONNECT_TIMEOUT).is_ok()
    }
}

fn normalize_root(root: &Path) -> String {
    let s = full_path(root).to_string_lossy().into_owned();
    if s == "/" {
        s
    } else {
        s.trim_end_matches(['/', '\\']).to_string()
    }
}

fn same_path(a: &str, b: &str) -> bool {
    if cfg!(target_os = "linux") {
        a == b
    } else {
        a.eq_ignore_ascii_case(b)
    }
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }
    out
}

#[cfg(unix)]
fn process_alive(pid: u32) -> bool {
    if pid == 0 || pid > i32::MAX as u32 {
        return false;
    }
    let stat_path = format!("/proc/{pid}/stat");
    if let Ok(stat) = fs::read_to_string(&stat_path) {
        if let Some(paren) = stat.rfind(')') {
            let state = stat[paren + 1..].trim_start().chars().next();
            if matches!(state, Some('Z') | Some('X') | Some('x')) {
                return false;
            }
        }
    }
    let rc = unsafe { libc::kill(pid as libc::pid_t, 0) };
    if rc == 0 {
        return true;
    }
    io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

#[cfg(windows)]
fn process_alive(pid: u32) -> bool {
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const ERROR_ACCESS_DENIED: i32 = 5;
    const STILL_ACTIVE: u32 = 259;
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
        fn GetExitCodeProcess(process: isize, code: *mut u32) -> i32;
        fn CloseHandle(handle: isize) -> i32;
    }
    if pid == 0 {
        return false;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle == 0 {
            return io::Error::last_os_error().raw_os_error() == Some(ERROR_ACCESS_DENIED);
        }
        // An exited process can still be opened while another holds a handle to it.
        let mut code = 0;
        let read = GetExitCodeProcess(handle, &mut code);
        CloseHandle(handle);
        read != 0 && code == STILL_ACTIVE
    }
}

#[cfg(target_os = "linux")]
pub fn process_start_ticks(pid: u32) -> Option<i64> {
    const UNIX_EPOCH_TICKS: i128 = 621_355_968_000_000_000;
    if pid == 0 || pid > i32::MAX as u32 {
        return None;
    }
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let paren = stat.rfind(')')?;
    let starttime: u128 = stat[paren + 1..]
        .split_whitespace()
        .nth(19)?
        .parse()
        .ok()?;
    let proc_stat = fs::read_to_string("/proc/stat").ok()?;
    let btime: u128 = proc_stat
        .lines()
        .find_map(|line| line.strip_prefix("btime "))?
        .trim()
        .parse()
        .ok()?;
    let clk_tck = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    if clk_tck <= 0 {
        return None;
    }
    let ticks = UNIX_EPOCH_TICKS
        + (btime as i128) * 10_000_000
        + ((starttime as i128) * 10_000_000) / (clk_tck as i128);
    Some(ticks as i64)
}

#[cfg(target_os = "macos")]
pub fn process_start_ticks(pid: u32) -> Option<i64> {
    const UNIX_EPOCH_TICKS: i128 = 621_355_968_000_000_000;
    if pid == 0 || pid > i32::MAX as u32 {
        return None;
    }
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
    let ret = unsafe {
        libc::proc_pidinfo(
            pid as libc::c_int,
            libc::PROC_PIDTBSDINFO,
            0,
            (&mut info as *mut libc::proc_bsdinfo).cast::<libc::c_void>(),
            size,
        )
    };
    if ret != size {
        return None;
    }
    let ticks = UNIX_EPOCH_TICKS
        + (info.pbi_start_tvsec as i128) * 10_000_000
        + (info.pbi_start_tvusec as i128) * 10;
    Some(ticks as i64)
}

#[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
pub fn process_start_ticks(_pid: u32) -> Option<i64> {
    None
}

#[cfg(windows)]
pub fn process_start_ticks(pid: u32) -> Option<i64> {
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const WINDOWS_TO_DOTNET_TICKS: i64 = 504_911_232_000_000_000;
    #[repr(C)]
    #[derive(Default)]
    struct FileTime {
        low: u32,
        high: u32,
    }
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
        fn GetProcessTimes(
            process: isize,
            creation: *mut FileTime,
            exit: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
        fn CloseHandle(handle: isize) -> i32;
    }
    if pid == 0 {
        return None;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle == 0 {
            return None;
        }
        let mut creation = FileTime::default();
        let mut exit = FileTime::default();
        let mut kernel = FileTime::default();
        let mut user = FileTime::default();
        let ok = GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user);
        CloseHandle(handle);
        if ok == 0 {
            return None;
        }
        let raw = ((creation.high as u64) << 32) | (creation.low as u64);
        Some((raw as i64).saturating_add(WINDOWS_TO_DOTNET_TICKS))
    }
}

struct ViewerState {
    count: usize,
    retired: bool,
    disposed: bool,
    stopped: bool,
    deadline: Option<Instant>,
}

struct ViewersInner {
    grace: Duration,
    state: Mutex<ViewerState>,
    cv: Condvar,
    stop_cb: Box<dyn Fn() + Send + Sync>,
    stop_tx: watch::Sender<bool>,
}

impl ViewersInner {
    fn trigger_stop(&self) {
        let _ = self.stop_tx.send(true);
        (self.stop_cb)();
    }

    fn disconnect(&self) {
        let fire = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.count = st.count.saturating_sub(1);
            if st.count == 0 && !st.disposed && !st.stopped {
                if st.retired {
                    st.stopped = true;
                    st.deadline = None;
                    self.cv.notify_all();
                    true
                } else {
                    st.deadline = Some(Instant::now() + self.grace);
                    self.cv.notify_all();
                    false
                }
            } else {
                false
            }
        };
        if fire {
            self.trigger_stop();
        }
    }
}

/// Counts the pages holding the event stream open and stops the server once the last has been gone for the
/// grace period, which a page reload reconnects well within. Nothing counts down until a first page connects.
pub struct Viewers {
    inner: Arc<ViewersInner>,
    stop_rx: watch::Receiver<bool>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl Viewers {
    pub fn new<F>(grace: Duration, stop: F) -> Arc<Self>
    where
        F: Fn() + Send + Sync + 'static,
    {
        let (stop_tx, stop_rx) = watch::channel(false);
        let inner = Arc::new(ViewersInner {
            grace,
            state: Mutex::new(ViewerState {
                count: 0,
                retired: false,
                disposed: false,
                stopped: false,
                deadline: None,
            }),
            cv: Condvar::new(),
            stop_cb: Box::new(stop),
            stop_tx,
        });
        let weak: Weak<ViewersInner> = Arc::downgrade(&inner);
        let handle = std::thread::Builder::new()
            .name("pintura-viewers".to_string())
            .spawn(move || Self::timer_loop(weak))
            .expect("spawn viewers timer thread");
        Arc::new(Self {
            inner,
            stop_rx,
            worker: Mutex::new(Some(handle)),
        })
    }

    pub fn with_grace(grace: Duration) -> Arc<Self> {
        Self::new(grace, || {})
    }

    /// Counts down now rather than from a first page, for a server whose caller opens the page itself and
    /// may never do so.
    pub fn expect(&self) {
        let mut st = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        if st.count == 0 && !st.disposed && !st.stopped {
            st.deadline = Some(Instant::now() + self.inner.grace);
            self.inner.cv.notify_all();
        }
    }

    /// Stops immediately when idle, or as soon as the last active connection finishes.
    pub fn retire(&self) {
        let fire = {
            let mut st = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            st.retired = true;
            if st.count == 0 && !st.disposed && !st.stopped {
                st.deadline = None;
                st.stopped = true;
                self.inner.cv.notify_all();
                true
            } else {
                false
            }
        };
        if fire {
            self.inner.trigger_stop();
        }
    }

    pub fn connect(&self) -> ViewerGuard {
        {
            let mut st = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            st.count += 1;
            if !st.disposed {
                st.deadline = None;
                self.inner.cv.notify_all();
            }
        }
        ViewerGuard {
            inner: Arc::clone(&self.inner),
            active: AtomicBool::new(true),
        }
    }

    pub async fn stopped(&self) {
        let mut rx = self.stop_rx.clone();
        let _ = rx.wait_for(|&stopped| stopped).await;
    }

    pub fn is_stopped(&self) -> bool {
        *self.stop_rx.borrow()
    }

    pub fn count(&self) -> usize {
        self.inner
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .count
    }

    pub fn dispose(&self) {
        {
            let mut st = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            st.disposed = true;
            st.deadline = None;
            self.inner.cv.notify_all();
        }
        let handle = self
            .worker
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(h) = handle {
            if h.thread().id() != std::thread::current().id() {
                let _ = h.join();
            }
        }
    }

    fn timer_loop(weak: Weak<ViewersInner>) {
        loop {
            let Some(inner) = weak.upgrade() else {
                break;
            };
            let mut fire = false;
            {
                let mut st = inner.state.lock().unwrap_or_else(|e| e.into_inner());
                loop {
                    if st.disposed || st.stopped {
                        return;
                    }
                    match st.deadline {
                        None => {
                            st = inner.cv.wait(st).unwrap_or_else(|e| e.into_inner());
                        }
                        Some(dl) => {
                            let now = Instant::now();
                            if now >= dl {
                                st.deadline = None;
                                if st.count == 0 && !st.disposed && !st.stopped {
                                    st.stopped = true;
                                    fire = true;
                                }
                                break;
                            }
                            let (next, _) = inner
                                .cv
                                .wait_timeout(st, dl - now)
                                .unwrap_or_else(|e| e.into_inner());
                            st = next;
                        }
                    }
                }
            }
            if fire {
                inner.trigger_stop();
                break;
            }
        }
    }
}

impl Drop for Viewers {
    fn drop(&mut self) {
        self.dispose();
    }
}

pub struct ViewerGuard {
    inner: Arc<ViewersInner>,
    active: AtomicBool,
}

impl Drop for ViewerGuard {
    fn drop(&mut self) {
        if self.active.swap(false, Ordering::AcqRel) {
            self.inner.disconnect();
        }
    }
}

pub struct Browser;

impl Browser {
    pub fn open(url: &str) {
        for opener in Self::current_openers() {
            let spawned = Command::new(opener)
                .arg(url)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
            if spawned.is_ok() {
                return;
            }
        }
        println!("  could not open a browser; visit {url}");
    }

    pub fn current_openers() -> Vec<&'static str> {
        let wsl = env::var("WSL_DISTRO_NAME")
            .ok()
            .filter(|s| !s.is_empty());
        Self::openers(
            cfg!(target_os = "windows"),
            cfg!(target_os = "macos"),
            wsl.as_deref(),
        )
    }

    // WSL's own xdg-open usually has no browser to hand the page to, so the Windows side opens it.
    pub fn openers(
        is_windows: bool,
        is_macos: bool,
        wsl_distro: Option<&str>,
    ) -> Vec<&'static str> {
        if is_windows {
            vec!["explorer.exe"]
        } else if is_macos {
            vec!["open"]
        } else if wsl_distro.is_some() {
            vec!["wslview", "explorer.exe"]
        } else {
            vec!["xdg-open"]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::atomic::AtomicUsize;

    fn temp_dir(name: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = env::temp_dir().join(format!(
            "pintura-instances-test-{name}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn instance_serialization_uses_pascal_case_and_url_matches_headless() {
        let inst = ServerInstance::new(1234, "/tmp/deck", 5180, false, Some("b1".into()), None);
        let json = serde_json::to_string(&inst).unwrap();
        assert!(json.contains("\"ProcessId\":1234"));
        assert!(json.contains("\"Root\":\"/tmp/deck\""));
        assert!(json.contains("\"Port\":5180"));
        assert!(json.contains("\"Headless\":false"));
        assert_eq!(inst.url(), "http://localhost:5180");

        let headless = ServerInstance::new(1234, "/tmp/deck", 5181, true, None, None);
        assert_eq!(headless.url(), "http://127.0.0.1:5181");
    }

    #[test]
    fn registry_find_by_pid_and_stale_cleanup() {
        let dir = temp_dir("registry");
        let deck = dir.join("deck");
        fs::create_dir_all(&deck).unwrap();
        let registry = InstanceRegistry::new(dir.join("instances"));

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let live = ServerInstance::new(
            std::process::id(),
            deck.to_string_lossy().into_owned(),
            port,
            false,
            Some("b".into()),
            None,
        );
        registry.register(&live).unwrap();
        assert_eq!(registry.find_by_pid(std::process::id()), Some(live.clone()));
        assert_eq!(registry.find(&deck, false), Some(live.clone()));

        // Stale record with dead PID gets pruned by find()
        let dead = ServerInstance::new(
            999_999_999,
            deck.to_string_lossy().into_owned(),
            port,
            true,
            None,
            None,
        );
        registry.register(&dead).unwrap();
        assert!(registry.find(&deck, true).is_none());
        assert!(!registry.folder().join("999999999.json").exists());

        registry.unregister(&live);
        assert!(registry.find(&deck, false).is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn viewers_retire_expect_grace_and_reconnect() {
        let stops = Arc::new(AtomicUsize::new(0));
        let stops_clone = Arc::clone(&stops);
        let viewers = Viewers::new(Duration::from_secs(1), move || {
            stops_clone.fetch_add(1, Ordering::SeqCst);
        });
        let g1 = viewers.connect();
        drop(g1);
        std::thread::sleep(Duration::from_millis(20));
        let g2 = viewers.connect();
        std::thread::sleep(Duration::from_millis(1200));
        assert_eq!(stops.load(Ordering::SeqCst), 0);

        drop(g2);
        let limit = Instant::now() + Duration::from_secs(30);
        while !(viewers.is_stopped() && stops.load(Ordering::SeqCst) > 0) && Instant::now() < limit {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(stops.load(Ordering::SeqCst), 1);
        assert!(viewers.is_stopped());

        let stops2 = Arc::new(AtomicUsize::new(0));
        let stops2_clone = Arc::clone(&stops2);
        let v2 = Viewers::new(Duration::from_secs(5), move || {
            stops2_clone.fetch_add(1, Ordering::SeqCst);
        });
        let g = v2.connect();
        v2.retire();
        assert_eq!(stops2.load(Ordering::SeqCst), 0);
        drop(g);
        assert_eq!(stops2.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn browser_openers_platform_matrix() {
        assert_eq!(Browser::openers(true, false, None), vec!["explorer.exe"]);
        assert_eq!(Browser::openers(false, true, None), vec!["open"]);
        assert_eq!(
            Browser::openers(false, false, Some("Ubuntu")),
            vec!["wslview", "explorer.exe"]
        );
        assert_eq!(Browser::openers(false, false, None), vec!["xdg-open"]);
    }

    #[test]
    fn process_start_ticks_returns_some_for_self_and_none_for_missing_pid() {
        let ticks = process_start_ticks(std::process::id()).expect("current process ticks");
        assert!(ticks > 621_355_968_000_000_000);
        assert_eq!(process_start_ticks(999_999_999), None);
    }
}
