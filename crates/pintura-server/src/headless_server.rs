use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use pintura_browser::HeadlessBrowser;
use pintura_model::Temporary;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

use crate::instances::{InstanceRegistry, ServerInstance, Viewers, process_start_ticks};
use crate::server::{PreviewServer, ServerState};
use crate::store::PresentationStore;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartInfo {
    pub program: String,
    pub args: Vec<String>,
    pub redirect_stdin: bool,
    pub redirect_stdout: bool,
    pub redirect_stderr: bool,
    pub use_shell_execute: bool,
}

impl StartInfo {
    pub fn command(&self) -> Command {
        let mut cmd = Command::new(&self.program);
        cmd.args(&self.args);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            const DETACHED_PROCESS: u32 = 0x0000_0008;
            if self.use_shell_execute {
                keep_standard_handles();
                cmd.creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS);
            }
            cmd.stdin(if self.redirect_stdin {
                Stdio::piped()
            } else {
                Stdio::null()
            });
            cmd.stdout(if self.redirect_stdout {
                Stdio::piped()
            } else {
                Stdio::null()
            });
            cmd.stderr(if self.redirect_stderr {
                Stdio::piped()
            } else {
                Stdio::null()
            });
        }
        #[cfg(not(windows))]
        {
            cmd.stdin(if self.redirect_stdin {
                Stdio::piped()
            } else {
                Stdio::inherit()
            });
            cmd.stdout(if self.redirect_stdout {
                Stdio::piped()
            } else {
                Stdio::inherit()
            });
            cmd.stderr(if self.redirect_stderr {
                Stdio::piped()
            } else {
                Stdio::inherit()
            });
        }
        cmd
    }
}

/// A server with no tab, started in the background by the first `--screenshot` or `--check` and
/// kept until it has been idle a few minutes, so the next command skips the browser's start.
pub struct HeadlessServer;

impl HeadlessServer {
    pub const SERVE_ARGUMENT: &'static str = "--headless-server";
    const IDLE: Duration = Duration::from_secs(300);
    const START_TIMEOUT: Duration = Duration::from_secs(30);
    const POLL: Duration = Duration::from_millis(100);
    const RETIRE_TIMEOUT: Duration = Duration::from_millis(500);
    const START_TOLERANCE_TICKS: i64 = 20_000_000;

    pub fn log_folder() -> PathBuf {
        Temporary::folder(&[])
    }

    pub fn log_path(folder: &Path, process_id: u32) -> PathBuf {
        folder.join(format!("headless-{process_id}.log"))
    }

    /// The address of a server that can draw the presentation, starting one when none runs.
    pub async fn find(root: &Path, registry: &InstanceRegistry) -> io::Result<String> {
        if let Some(url) = Self::running(root, registry) {
            return Ok(url);
        }
        let lock_path = registry.lock_path(root)?;
        let _startup_lock = Self::acquire_lock(&lock_path).await;
        if let Some(url) = Self::running(root, registry) {
            return Ok(url);
        }
        if let Some(headless) = registry.find(root, true) {
            Self::retire_or_stop(&headless, registry).await;
        }
        Self::start(root, registry).await
    }

    fn running(root: &Path, registry: &InstanceRegistry) -> Option<String> {
        let current = ServerInstance::current_build();
        if let Some(preview) = registry.find(root, false) {
            if preview.build.as_deref() == Some(current.as_str()) {
                return Some(preview.url());
            }
        }
        if let Some(headless) = registry.find(root, true) {
            if headless.build.as_deref() == Some(current.as_str()) {
                return Some(headless.url());
            }
        }
        None
    }

    async fn acquire_lock(path: &Path) -> Option<File> {
        let waited = Instant::now();
        while waited.elapsed() < Self::START_TIMEOUT {
            match Self::try_lock_file(path) {
                Ok(Some(file)) => return Some(file),
                Ok(None) => tokio::time::sleep(Self::POLL).await,
                Err(_) => return None,
            }
        }
        None
    }

    #[cfg(unix)]
    fn try_lock_file(path: &Path) -> io::Result<Option<File>> {
        use std::os::unix::io::AsRawFd;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;
        let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
        if rc == 0 {
            return Ok(Some(file));
        }
        let err = io::Error::last_os_error();
        let raw = err.raw_os_error();
        if raw == Some(libc::EWOULDBLOCK) || raw == Some(libc::EAGAIN) {
            return Ok(None);
        }
        Err(err)
    }

    #[cfg(windows)]
    fn try_lock_file(path: &Path) -> io::Result<Option<File>> {
        use std::os::windows::fs::OpenOptionsExt;
        match OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .share_mode(0)
            .open(path)
        {
            Ok(file) => Ok(Some(file)),
            Err(err) if err.kind() == io::ErrorKind::PermissionDenied => Ok(None),
            Err(err) if err.raw_os_error() == Some(32) => Ok(None),
            Err(err) => Err(err),
        }
    }

    /// Runs in the child process: serves until idle, registered for the command that started it to
    /// find, and writing to its log.
    pub async fn serve(root: &Path, registry: &InstanceRegistry) -> i32 {
        let log = Self::log_path(&Self::log_folder(), std::process::id());
        if let Err(err) = Self::run(root, registry).await {
            eprintln!("{err}");
            return 1;
        }
        let _ = fs::remove_file(&log);
        0
    }

    async fn run(root: &Path, registry: &InstanceRegistry) -> io::Result<()> {
        let assets = PreviewServer::interface_folder();
        let store = PresentationStore::new(root, &assets, PresentationStore::null_log(), None, true);
        let listener =
            TcpListener::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)).await?;
        let port = listener.local_addr()?.port();
        let pid = std::process::id();
        let started = process_start_ticks(pid);
        let instance = ServerInstance::new(
            pid,
            root.to_string_lossy().into_owned(),
            port,
            true,
            Some(ServerInstance::current_build()),
            started,
        );
        let url = format!("http://127.0.0.1:{port}");
        let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
        let tx_for_viewers = shutdown_tx.clone();
        let viewers = Viewers::new(Self::IDLE, move || {
            let _ = tx_for_viewers.send(true);
        });
        // Arms the countdown, in case the command that started this server never makes its request.
        drop(viewers.connect());

        let store_for_assets = Arc::clone(&store);
        let url_for_browser = url.clone();
        let headless = Arc::new(HeadlessBrowser::with_url_fn(
            move || url_for_browser.clone(),
            Some(Box::new(move || store_for_assets.asset_version())),
        ));
        let state = ServerState::with_headless(
            Arc::clone(&store),
            None,
            shutdown_rx.clone(),
            Arc::clone(&headless),
        );
        let router = PreviewServer::create_headless_router(
            state,
            Arc::clone(&viewers),
            registry.clone(),
            instance.clone(),
        );

        let serve_task = tokio::spawn(async move {
            axum::serve(listener, router)
                .with_graceful_shutdown(async move {
                    let _ = shutdown_rx.wait_for(|&stop| stop).await;
                })
                .await
        });

        let register_res = registry.register(&instance);
        if let Err(err) = register_res {
            let _ = shutdown_tx.send(true);
            let _ = serve_task.await;
            headless.dispose().await;
            viewers.dispose();
            store.dispose();
            return Err(err);
        }

        let serve_res = serve_task.await;
        registry.unregister(&instance);
        headless.dispose().await;
        viewers.dispose();
        store.dispose();

        match serve_res {
            Ok(Ok(())) => Ok(()),
            Ok(Err(err)) => Err(err),
            Err(err) => Err(io::Error::other(err.to_string())),
        }
    }

    async fn start(root: &Path, registry: &InstanceRegistry) -> io::Result<String> {
        let folder = Self::log_folder();
        fs::create_dir_all(&folder)?;
        let info = Self::start_info(root, &folder)?;
        let mut child = info.command().spawn()?;
        let log = Self::log_path(&folder, child.id());
        let (done_tx, done_rx) = watch::channel(false);
        let relay_handle = Self::relay(log.clone(), done_rx);
        let res = Self::wait_for_registration(&mut child, registry, &log).await;
        let _ = done_tx.send(true);
        let _ = relay_handle.await;
        res
    }

    /// Starts the server holding none of the command's handles, since a shell waits until
    /// everything holding the command's output has closed it.
    pub fn start_info(root: &Path, log_folder: &Path) -> io::Result<StartInfo> {
        let executable = env::current_exe()?.to_string_lossy().into_owned();
        let root_str = root.to_string_lossy().into_owned();
        #[cfg(windows)]
        {
            let _ = log_folder;
            Ok(StartInfo {
                program: executable,
                args: vec![Self::SERVE_ARGUMENT.to_string(), root_str],
                redirect_stdin: false,
                redirect_stdout: false,
                redirect_stderr: false,
                use_shell_execute: true,
            })
        }
        #[cfg(not(windows))]
        {
            Ok(StartInfo {
                program: "/bin/sh".to_string(),
                args: vec![
                    "-c".to_string(),
                    // exec keeps the process id, so $$ names the file LogPath does.
                    "exec \"$@\" </dev/null >>\"$0/headless-$$.log\" 2>&1".to_string(),
                    log_folder.to_string_lossy().into_owned(),
                    executable,
                    Self::SERVE_ARGUMENT.to_string(),
                    root_str,
                ],
                redirect_stdin: false,
                redirect_stdout: false,
                redirect_stderr: false,
                use_shell_execute: false,
            })
        }
    }

    /// The address the started server registers, once it answers there.
    pub async fn wait_for_registration(
        process: &mut Child,
        registry: &InstanceRegistry,
        log: &Path,
    ) -> io::Result<String> {
        let pid = process.id();
        let waited = Instant::now();
        while waited.elapsed() < Self::START_TIMEOUT {
            if let Some(instance) = registry.find_by_pid(pid) {
                return Ok(instance.url());
            }
            if let Ok(Some(_)) = process.try_wait() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "the headless server stopped before it started; see {}.",
                        log.display()
                    ),
                ));
            }
            tokio::time::sleep(Self::POLL).await;
        }
        let _ = process.kill();
        let _ = process.wait();
        Err(io::Error::new(
            io::ErrorKind::TimedOut,
            format!(
                "the headless server didn't start within {:.0}s; see {}.",
                Self::START_TIMEOUT.as_secs_f64(),
                log.display()
            ),
        ))
    }

    // Relays startup output (such as Chromium's first fetch) while waiting for registration.
    fn relay(log: PathBuf, mut done_rx: watch::Receiver<bool>) -> tokio::task::JoinHandle<()> {
        tokio::spawn(async move {
            let mut offset = 0u64;
            while !*done_rx.borrow() {
                if let Ok(mut file) = File::open(&log) {
                    if file.seek(SeekFrom::Start(offset)).is_ok() {
                        let mut buf = String::new();
                        if let Ok(read) = file.read_to_string(&mut buf) {
                            if read > 0 {
                                offset += read as u64;
                                eprint!("{buf}");
                            }
                        }
                    }
                }
                tokio::select! {
                    _ = done_rx.changed() => {}
                    _ = tokio::time::sleep(Self::POLL) => {}
                }
            }
        })
    }

    /// Asks an older headless server to unregister and stop once any active request finishes;
    /// falls back to killing only if the PID still belongs to the process that registered it.
    pub async fn retire_or_stop(instance: &ServerInstance, registry: &InstanceRegistry) {
        let port = instance.port;
        let retired = tokio::time::timeout(Self::RETIRE_TIMEOUT, async move {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).await?;
            let req = format!(
                "POST /api/retire HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            stream.write_all(req.as_bytes()).await?;
            stream.flush().await?;
            let mut reader = BufReader::new(stream);
            let mut status_line = String::new();
            reader.read_line(&mut status_line).await?;
            let status: u16 = status_line
                .split_whitespace()
                .nth(1)
                .and_then(|code| code.parse().ok())
                .unwrap_or(0);
            if (200..300).contains(&status) {
                Ok::<(), io::Error>(())
            } else {
                Err(io::Error::other(format!("retire returned {status}")))
            }
        })
        .await;

        if matches!(retired, Ok(Ok(()))) {
            return;
        }
        Self::stop(instance, registry);
    }

    pub fn stop(instance: &ServerInstance, registry: &InstanceRegistry) {
        if let Some(expected) = instance.started {
            if let Some(actual) = process_start_ticks(instance.process_id) {
                if (actual - expected).abs() > Self::START_TOLERANCE_TICKS {
                    registry.unregister(instance);
                    return;
                }
            }
        }
        kill_process(instance.process_id);
        registry.unregister(instance);
    }
}

/// Keeps a child from inheriting this command's output, which it would hold open for as long as it runs.
#[cfg(windows)]
fn keep_standard_handles() {
    use std::os::windows::io::AsRawHandle;
    const HANDLE_FLAG_INHERIT: u32 = 1;
    unsafe extern "system" {
        fn SetHandleInformation(handle: *mut std::ffi::c_void, mask: u32, flags: u32) -> i32;
    }
    let handles = [io::stdin().as_raw_handle(), io::stdout().as_raw_handle(), io::stderr().as_raw_handle()];
    for handle in handles.into_iter().filter(|handle| !handle.is_null()) {
        unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0) };
    }
}

#[cfg(unix)]
fn kill_process(pid: u32) {
    if pid > 0 && pid <= i32::MAX as u32 {
        unsafe {
            libc::kill(pid as libc::pid_t, libc::SIGKILL);
        }
    }
}

#[cfg(windows)]
fn kill_process(pid: u32) {
    const PROCESS_TERMINATE: u32 = 0x0001;
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
        fn TerminateProcess(process: isize, exit_code: u32) -> i32;
        fn CloseHandle(handle: isize) -> i32;
    }
    if pid == 0 {
        return;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if handle != 0 {
            TerminateProcess(handle, 1);
            CloseHandle(handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::UNIX_EPOCH;

    #[tokio::test]
    async fn retire_or_stop_retires_live_headless_router_and_unregisters() {
        let nanos = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = env::temp_dir().join(format!(
            "pintura-headless-retire-{}-{nanos}",
            std::process::id()
        ));
        let deck = dir.join("deck");
        fs::create_dir_all(deck.join("slides")).unwrap();
        fs::create_dir_all(dir.join("theme/layouts")).unwrap();
        fs::write(
            dir.join("theme/theme.yaml"),
            "name: Test\ncolors:\n  dark1: \"#000000\"\n  light1: \"#FFFFFF\"\nfonts:\n  heading: Georgia\n  body: Arial\n",
        )
        .unwrap();
        fs::write(
            dir.join("theme/styles.yaml"),
            "text:\n  font: body\n  size: 16\n  color: dark1\n",
        )
        .unwrap();
        fs::write(dir.join("theme/layouts/content.yaml"), "name: Content\n").unwrap();
        fs::write(
            deck.join("presentation.yaml"),
            "name: Test\ntheme: ../theme\nslides: [one]\n",
        )
        .unwrap();
        fs::write(deck.join("slides/one.yaml"), "layout: content\ntitle: One\n").unwrap();

        let registry = InstanceRegistry::new(dir.join("servers"));
        let store = PresentationStore::new(
            &deck,
            PreviewServer::interface_folder(),
            PresentationStore::null_log(),
            None,
            false,
        );
        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))
            .await
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let instance = ServerInstance::new(
            std::process::id(),
            deck.to_string_lossy().into_owned(),
            port,
            true,
            Some(ServerInstance::current_build()),
            process_start_ticks(std::process::id()),
        );
        registry.register(&instance).unwrap();

        let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
        let tx_clone = shutdown_tx.clone();
        let viewers = Viewers::new(Duration::from_secs(300), move || {
            let _ = tx_clone.send(true);
        });
        let headless = Arc::new(HeadlessBrowser::new(format!("http://127.0.0.1:{port}")));
        let state = ServerState::with_headless(
            Arc::clone(&store),
            None,
            shutdown_rx.clone(),
            Arc::clone(&headless),
        );
        let router = PreviewServer::create_headless_router(
            state,
            Arc::clone(&viewers),
            registry.clone(),
            instance.clone(),
        );
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, router)
                .with_graceful_shutdown(async move {
                    let _ = shutdown_rx.wait_for(|&s| s).await;
                })
                .await;
        });

        HeadlessServer::retire_or_stop(&instance, &registry).await;

        tokio::time::timeout(Duration::from_secs(5), viewers.stopped())
            .await
            .expect("viewers should retire and stop");
        let _ = task.await;
        assert!(registry.find_by_pid(std::process::id()).is_none());

        headless.dispose().await;
        viewers.dispose();
        store.dispose();
        let _ = fs::remove_dir_all(&dir);
    }
}
