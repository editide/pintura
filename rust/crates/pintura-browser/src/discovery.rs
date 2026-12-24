use std::env;
use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};

const STARTUP_TIMEOUT: Duration = Duration::from_secs(30);
static TEMP_DIR_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug)]
pub enum DiscoveryError {
    NotFound(String),
    Launch(String),
    Timeout(String),
}

impl fmt::Display for DiscoveryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(msg) => write!(f, "{msg}"),
            Self::Launch(msg) => write!(f, "{msg}"),
            Self::Timeout(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for DiscoveryError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Linux,
    MacOs,
    Windows,
}

impl Platform {
    pub fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else if cfg!(target_os = "windows") {
            Self::Windows
        } else {
            Self::Linux
        }
    }
}

#[derive(Debug, Clone)]
pub struct DiscoveryContext {
    pub platform: Platform,
    pub pintura_browser: Option<String>,
    pub path_env: Option<OsString>,
    pub home: Option<PathBuf>,
    pub xdg_cache_home: Option<PathBuf>,
    pub local_app_data: Option<PathBuf>,
    pub program_files: Option<PathBuf>,
    pub program_files_x86: Option<PathBuf>,
    pub playwright_browsers_path: Option<PathBuf>,
    pub wsl_distro_name: Option<String>,
    pub arch: &'static str,
}

impl DiscoveryContext {
    pub fn from_env() -> Self {
        Self {
            platform: Platform::current(),
            pintura_browser: non_empty_var("PINTURA_BROWSER"),
            path_env: env::var_os("PATH"),
            home: non_empty_var("HOME").map(PathBuf::from),
            xdg_cache_home: non_empty_var("XDG_CACHE_HOME").map(PathBuf::from),
            local_app_data: non_empty_var("LOCALAPPDATA").map(PathBuf::from),
            program_files: non_empty_var("ProgramFiles").map(PathBuf::from),
            program_files_x86: non_empty_var("ProgramFiles(x86)").map(PathBuf::from),
            playwright_browsers_path: non_empty_var("PLAYWRIGHT_BROWSERS_PATH").map(PathBuf::from),
            wsl_distro_name: non_empty_var("WSL_DISTRO_NAME"),
            arch: env::consts::ARCH,
        }
    }
}

fn non_empty_var(name: &str) -> Option<String> {
    env::var(name).ok().filter(|v| !v.is_empty())
}

pub struct BrowserDiscovery;

impl BrowserDiscovery {
    pub fn find() -> Result<PathBuf, DiscoveryError> {
        Self::find_in(&DiscoveryContext::from_env())
    }

    pub fn find_in(ctx: &DiscoveryContext) -> Result<PathBuf, DiscoveryError> {
        Self::find_in_with_check(ctx, is_executable_file)
    }

    pub fn find_in_with_check<F>(
        ctx: &DiscoveryContext,
        mut check_file: F,
    ) -> Result<PathBuf, DiscoveryError>
    where
        F: FnMut(&Path) -> bool,
    {
        if let Some(override_path) = &ctx.pintura_browser {
            let candidate = PathBuf::from(override_path);
            if check_file(&candidate) {
                return Ok(candidate);
            }
            return Err(DiscoveryError::NotFound(format!(
                "PINTURA_BROWSER='{override_path}' does not point to an executable browser binary"
            )));
        }

        let mut searched: Vec<String> = Vec::new();
        for candidate in Self::candidates(ctx) {
            if check_file(&candidate) {
                return Ok(candidate);
            }
            searched.push(candidate.display().to_string());
        }

        Err(DiscoveryError::NotFound(format!(
            "no headless Chromium, Chrome, or Edge browser found (checked: {}); install Edge, Chrome, or Chromium, run `pintura --install-browser`, or set PINTURA_BROWSER",
            if searched.is_empty() {
                "standard system paths and Playwright cache".to_string()
            } else {
                searched.join(", ")
            }
        )))
    }

    pub fn candidates(ctx: &DiscoveryContext) -> Vec<PathBuf> {
        let mut out = Vec::new();
        match ctx.platform {
            Platform::Linux => {
                let commands = [
                    "microsoft-edge",
                    "microsoft-edge-stable",
                    "google-chrome",
                    "google-chrome-stable",
                    "chromium",
                    "chromium-browser",
                ];
                if let Some(path_env) = &ctx.path_env {
                    for dir in env::split_paths(path_env) {
                        for cmd in commands {
                            out.push(dir.join(cmd));
                        }
                    }
                }
                for abs in [
                    "/opt/microsoft/msedge/msedge",
                    "/opt/google/chrome/chrome",
                    "/opt/google/chrome/google-chrome",
                    "/usr/bin/microsoft-edge",
                    "/usr/bin/chromium",
                    "/usr/bin/chromium-browser",
                    "/snap/bin/chromium",
                ] {
                    out.push(PathBuf::from(abs));
                }
                if let Some(cache) = playwright_cache_dir(ctx) {
                    out.extend(playwright_candidates(&cache, ctx.platform, ctx.arch));
                }
                if ctx.wsl_distro_name.is_some() {
                    for wsl in [
                        "/mnt/c/Program Files (x86)/Microsoft/Edge/Application/msedge.exe",
                        "/mnt/c/Program Files/Microsoft/Edge/Application/msedge.exe",
                        "/mnt/c/Program Files/Google/Chrome/Application/chrome.exe",
                        "/mnt/c/Program Files (x86)/Google/Chrome/Application/chrome.exe",
                    ] {
                        out.push(PathBuf::from(wsl));
                    }
                }
            }
            Platform::MacOs => {
                for abs in [
                    "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
                    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
                    "/Applications/Chromium.app/Contents/MacOS/Chromium",
                ] {
                    out.push(PathBuf::from(abs));
                }
                if let Some(cache) = playwright_cache_dir(ctx) {
                    out.extend(playwright_candidates(&cache, ctx.platform, ctx.arch));
                }
            }
            Platform::Windows => {
                if let Some(pf86) = &ctx.program_files_x86 {
                    out.push(pf86.join("Microsoft/Edge/Application/msedge.exe"));
                }
                if let Some(pf) = &ctx.program_files {
                    out.push(pf.join("Microsoft/Edge/Application/msedge.exe"));
                    out.push(pf.join("Google/Chrome/Application/chrome.exe"));
                }
                if let Some(pf86) = &ctx.program_files_x86 {
                    out.push(pf86.join("Google/Chrome/Application/chrome.exe"));
                }
                if let Some(local) = &ctx.local_app_data {
                    out.push(local.join("Google/Chrome/Application/chrome.exe"));
                }
                if let Some(cache) = playwright_cache_dir(ctx) {
                    out.extend(playwright_candidates(&cache, ctx.platform, ctx.arch));
                }
            }
        }
        out
    }
}

fn playwright_cache_dir(ctx: &DiscoveryContext) -> Option<PathBuf> {
    if let Some(explicit) = &ctx.playwright_browsers_path {
        return Some(explicit.clone());
    }
    match ctx.platform {
        Platform::Linux => ctx
            .xdg_cache_home
            .as_ref()
            .map(|d| d.join("ms-playwright"))
            .or_else(|| ctx.home.as_ref().map(|h| h.join(".cache/ms-playwright"))),
        Platform::MacOs => ctx
            .home
            .as_ref()
            .map(|h| h.join("Library/Caches/ms-playwright")),
        Platform::Windows => ctx.local_app_data.as_ref().map(|d| d.join("ms-playwright")),
    }
}

fn playwright_candidates(cache_dir: &Path, platform: Platform, arch: &str) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(cache_dir) else {
        return Vec::new();
    };
    let mut headless_shells: Vec<(u64, String, PathBuf)> = Vec::new();
    let mut full_chromium: Vec<(u64, String, PathBuf)> = Vec::new();

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(ver) = name.strip_prefix("chromium_headless_shell-") {
            let num = ver.parse::<u64>().unwrap_or(0);
            headless_shells.push((num, name, path));
        } else if let Some(ver) = name.strip_prefix("chromium-") {
            let num = ver.parse::<u64>().unwrap_or(0);
            full_chromium.push((num, name, path));
        }
    }

    let cmp_desc = |a: &(u64, String, PathBuf), b: &(u64, String, PathBuf)| {
        b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1))
    };
    headless_shells.sort_by(cmp_desc);
    full_chromium.sort_by(cmp_desc);

    let mut out = Vec::new();
    for (_, _, dir) in headless_shells {
        match platform {
            Platform::Linux => {
                if arch == "aarch64" {
                    out.push(dir.join("chrome-headless-shell-linux-arm64/chrome-headless-shell"));
                }
                out.push(dir.join("chrome-headless-shell-linux64/chrome-headless-shell"));
                out.push(dir.join("chrome-headless-shell-linux-arm64/chrome-headless-shell"));
            }
            Platform::MacOs => {
                if arch == "aarch64" {
                    out.push(dir.join("chrome-headless-shell-mac-arm64/chrome-headless-shell"));
                }
                out.push(dir.join("chrome-headless-shell-mac-x64/chrome-headless-shell"));
                out.push(dir.join("chrome-headless-shell-mac-arm64/chrome-headless-shell"));
            }
            Platform::Windows => {
                out.push(dir.join("chrome-headless-shell-win64/chrome-headless-shell.exe"));
            }
        }
    }
    for (_, _, dir) in full_chromium {
        match platform {
            Platform::Linux => {
                out.push(dir.join("chrome-linux/chrome"));
                out.push(dir.join("chrome-linux64/chrome"));
            }
            Platform::MacOs => {
                out.push(dir.join("chrome-mac/Chromium.app/Contents/MacOS/Chromium"));
                out.push(
                    dir.join(
                        "chrome-mac-arm64/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing",
                    ),
                );
                out.push(
                    dir.join(
                        "chrome-mac-x64/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing",
                    ),
                );
            }
            Platform::Windows => {
                out.push(dir.join("chrome-win/chrome.exe"));
                out.push(dir.join("chrome-win64/chrome.exe"));
            }
        }
    }
    out
}

pub fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

pub fn build_launch_args(user_data_dir: &Path, no_sandbox: bool) -> Vec<String> {
    let mut args = vec![
        "--headless".to_string(),
        "--font-render-hinting=none".to_string(),
        "--remote-debugging-port=0".to_string(),
        format!("--user-data-dir={}", user_data_dir.display()),
        "--no-first-run".to_string(),
        "--no-default-browser-check".to_string(),
        "--disable-background-networking".to_string(),
        "--disable-sync".to_string(),
        "--disable-extensions".to_string(),
        "--disable-gpu".to_string(),
        "--hide-scrollbars".to_string(),
        "--mute-audio".to_string(),
        "--allow-file-access-from-files".to_string(),
    ];
    if no_sandbox {
        args.push("--no-sandbox".to_string());
    }
    args
}

pub fn parse_devtools_ws_url(line: &str) -> Option<String> {
    let idx = line.find("DevTools listening on ")?;
    let rest = &line[idx + "DevTools listening on ".len()..];
    let token = rest.split_whitespace().next()?;
    if token.starts_with("ws://") {
        Some(token.to_string())
    } else {
        None
    }
}

pub fn looks_like_sandbox_error(stderr: &str) -> bool {
    stderr.contains("credentials.cc")
        || stderr.contains("setuid_sandbox_host.cc")
        || stderr.contains("No usable sandbox")
        || stderr.contains("zygote")
        || stderr.contains("Operation not permitted")
        || stderr.contains("Function not implemented")
}

pub struct LaunchedBrowser {
    pub ws_url: String,
    child: Option<Child>,
    user_data_dir: PathBuf,
    stderr_drain: Option<tokio::task::JoinHandle<()>>,
}

impl LaunchedBrowser {
    pub async fn launch(binary: &Path) -> Result<Self, DiscoveryError> {
        let force_no_sandbox =
            non_empty_var("PINTURA_NO_SANDBOX").as_deref() == Some("1") || is_root_user();
        match Self::launch_attempt(binary, force_no_sandbox).await {
            Ok(launched) => Ok(launched),
            Err((err, stderr_text)) => {
                if !force_no_sandbox
                    && cfg!(target_os = "linux")
                    && looks_like_sandbox_error(&stderr_text)
                {
                    return Self::launch_attempt(binary, true)
                        .await
                        .map_err(|(retry_err, _)| retry_err);
                }
                Err(err)
            }
        }
    }

    async fn launch_attempt(
        binary: &Path,
        no_sandbox: bool,
    ) -> Result<Self, (DiscoveryError, String)> {
        let user_data_dir = create_unique_user_data_dir().map_err(|e| {
            (
                DiscoveryError::Launch(format!("failed to create Chromium user-data-dir: {e}")),
                String::new(),
            )
        })?;
        let args = build_launch_args(&user_data_dir, no_sandbox);

        let mut cmd = Command::new(binary);
        cmd.args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let _ = fs::remove_dir_all(&user_data_dir);
                return Err((
                    DiscoveryError::Launch(format!(
                        "failed to start Chromium at '{}': {e}",
                        binary.display()
                    )),
                    String::new(),
                ));
            }
        };

        let Some(stderr) = child.stderr.take() else {
            let _ = child.start_kill();
            let _ = child.wait().await;
            let _ = fs::remove_dir_all(&user_data_dir);
            return Err((
                DiscoveryError::Launch("Chromium stderr pipe was unavailable".to_string()),
                String::new(),
            ));
        };

        let mut lines = BufReader::new(stderr).lines();
        let mut captured: Vec<String> = Vec::new();
        let deadline = Instant::now() + STARTUP_TIMEOUT;

        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                let _ = child.start_kill();
                let _ = child.wait().await;
                let _ = fs::remove_dir_all(&user_data_dir);
                let stderr_text = captured.join("\n");
                return Err((
                    DiscoveryError::Timeout(format!(
                        "timed out waiting for Chromium DevTools URL after {}s; stderr:\n{stderr_text}",
                        STARTUP_TIMEOUT.as_secs()
                    )),
                    stderr_text,
                ));
            }
            match tokio::time::timeout(remaining, lines.next_line()).await {
                Ok(Ok(Some(line))) => {
                    if let Some(ws_url) = parse_devtools_ws_url(&line) {
                        let drain = tokio::spawn(async move {
                            while let Ok(Some(_)) = lines.next_line().await {}
                        });
                        return Ok(Self {
                            ws_url,
                            child: Some(child),
                            user_data_dir,
                            stderr_drain: Some(drain),
                        });
                    }
                    if captured.len() >= 64 {
                        captured.remove(0);
                    }
                    captured.push(line);
                }
                Ok(Ok(None)) => {
                    let status = child.wait().await.ok();
                    let _ = fs::remove_dir_all(&user_data_dir);
                    let stderr_text = captured.join("\n");
                    let code_str = status
                        .and_then(|s| s.code())
                        .map(|c| format!(" (exit code {c})"))
                        .unwrap_or_default();
                    return Err((
                        DiscoveryError::Launch(format!(
                            "Chromium exited before printing DevTools URL{code_str}; stderr:\n{stderr_text}"
                        )),
                        stderr_text,
                    ));
                }
                Ok(Err(e)) => {
                    let _ = child.start_kill();
                    let _ = child.wait().await;
                    let _ = fs::remove_dir_all(&user_data_dir);
                    let stderr_text = captured.join("\n");
                    return Err((
                        DiscoveryError::Launch(format!(
                            "failed reading Chromium stderr: {e}; stderr:\n{stderr_text}"
                        )),
                        stderr_text,
                    ));
                }
                Err(_) => {
                    let _ = child.start_kill();
                    let _ = child.wait().await;
                    let _ = fs::remove_dir_all(&user_data_dir);
                    let stderr_text = captured.join("\n");
                    return Err((
                        DiscoveryError::Timeout(format!(
                            "timed out waiting for Chromium DevTools URL after {}s; stderr:\n{stderr_text}",
                            STARTUP_TIMEOUT.as_secs()
                        )),
                        stderr_text,
                    ));
                }
            }
        }
    }

    pub async fn shutdown(&mut self) {
        if let Some(drain) = self.stderr_drain.take() {
            drain.abort();
        }
        if let Some(mut child) = self.child.take() {
            match tokio::time::timeout(Duration::from_secs(2), child.wait()).await {
                Ok(_) => {}
                Err(_) => {
                    let _ = child.start_kill();
                    let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
                }
            }
        }
        remove_dir_with_retry(&self.user_data_dir);
    }
}

impl Drop for LaunchedBrowser {
    fn drop(&mut self) {
        if let Some(drain) = self.stderr_drain.take() {
            drain.abort();
        }
        if let Some(mut child) = self.child.take() {
            if matches!(child.try_wait(), Ok(None)) {
                let _ = child.start_kill();
                for _ in 0..20 {
                    if !matches!(child.try_wait(), Ok(None)) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        }
        remove_dir_with_retry(&self.user_data_dir);
    }
}

fn remove_dir_with_retry(path: &Path) {
    for attempt in 0..=10 {
        match fs::remove_dir_all(path) {
            Ok(()) => return,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(_) if attempt < 10 => std::thread::sleep(Duration::from_millis(20)),
            Err(_) => return,
        }
    }
}

fn create_unique_user_data_dir() -> std::io::Result<PathBuf> {
    let seq = TEMP_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let dir = env::temp_dir().join(format!("pintura-chromium-{pid}-{seq}"));
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn is_root_user() -> bool {
    #[cfg(unix)]
    {
        unsafe { libc::geteuid() == 0 }
    }
    #[cfg(not(unix))]
    {
        false
    }
}
