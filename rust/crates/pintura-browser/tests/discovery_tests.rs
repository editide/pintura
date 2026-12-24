use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use pintura_browser::{
    BrowserDiscovery, DiscoveryContext, Platform, build_launch_args, is_executable_file,
    looks_like_sandbox_error, parse_devtools_ws_url,
};

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "pintura-browser-disc-{label}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn make_executable(path: &Path) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, b"#!/bin/sh\nexit 0\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

fn empty_linux_ctx() -> DiscoveryContext {
    DiscoveryContext {
        platform: Platform::Linux,
        pintura_browser: None,
        path_env: None,
        home: None,
        xdg_cache_home: None,
        local_app_data: None,
        program_files: None,
        program_files_x86: None,
        playwright_browsers_path: None,
        wsl_distro_name: None,
        arch: "x86_64",
    }
}

#[test]
fn pintura_browser_override_must_be_executable_file() {
    let dir = TempDir::new("override");
    let exe = dir.0.join("my-browser");
    make_executable(&exe);

    let mut ctx = empty_linux_ctx();
    ctx.pintura_browser = Some(exe.display().to_string());
    assert_eq!(BrowserDiscovery::find_in(&ctx).unwrap(), exe);

    ctx.pintura_browser = Some(dir.0.join("missing").display().to_string());
    assert!(BrowserDiscovery::find_in(&ctx).is_err());

    // Windows has no permission that marks a file as a program.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let non_exec = dir.0.join("plain-file");
        fs::write(&non_exec, b"not executable").unwrap();
        fs::set_permissions(&non_exec, fs::Permissions::from_mode(0o644)).unwrap();
        ctx.pintura_browser = Some(non_exec.display().to_string());
        assert!(BrowserDiscovery::find_in(&ctx).is_err());
    }
}

#[cfg(unix)]
#[test]
fn dangling_symlink_is_skipped_in_favor_of_valid_playwright_browser() {
    use std::os::unix::fs::symlink;

    let dir = TempDir::new("dangling");
    let bin_dir = dir.0.join("bin");
    fs::create_dir_all(&bin_dir).unwrap();
    let dangling = bin_dir.join("google-chrome");
    symlink(dir.0.join("does-not-exist"), &dangling).unwrap();
    assert!(!is_executable_file(&dangling));

    let pw = dir.0.join("ms-playwright");
    let old_shell = pw.join("chromium_headless_shell-1200/chrome-headless-shell-linux64/chrome-headless-shell");
    let new_shell = pw.join("chromium_headless_shell-1248/chrome-headless-shell-linux64/chrome-headless-shell");
    make_executable(&old_shell);
    make_executable(&new_shell);

    let mut ctx = empty_linux_ctx();
    ctx.path_env = Some(OsString::from(&bin_dir));
    ctx.playwright_browsers_path = Some(pw);

    let found = BrowserDiscovery::find_in_with_check(&ctx, |p| {
        if p.starts_with(&dir.0) {
            is_executable_file(p)
        } else {
            false
        }
    })
    .unwrap();
    assert_eq!(found, new_shell);
}

#[test]
fn wsl_windows_interop_fallback_runs_when_no_linux_browser_found() {
    let mut ctx = empty_linux_ctx();
    ctx.wsl_distro_name = Some("Ubuntu".to_string());

    let edge_exe = Path::new("/mnt/c/Program Files (x86)/Microsoft/Edge/Application/msedge.exe");
    let found = BrowserDiscovery::find_in_with_check(&ctx, |p| p == edge_exe).unwrap();
    assert_eq!(found, edge_exe);

    ctx.wsl_distro_name = None;
    assert!(BrowserDiscovery::find_in_with_check(&ctx, |p| p == edge_exe).is_err());
}

#[test]
fn macos_and_windows_candidate_order() {
    let mac_ctx = DiscoveryContext {
        platform: Platform::MacOs,
        pintura_browser: None,
        path_env: None,
        home: Some(PathBuf::from("/Users/test")),
        xdg_cache_home: None,
        local_app_data: None,
        program_files: None,
        program_files_x86: None,
        playwright_browsers_path: None,
        wsl_distro_name: None,
        arch: "aarch64",
    };
    let mac_candidates = BrowserDiscovery::candidates(&mac_ctx);
    assert_eq!(
        mac_candidates[0],
        PathBuf::from("/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge")
    );
    assert_eq!(
        mac_candidates[1],
        PathBuf::from("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome")
    );

    let win_ctx = DiscoveryContext {
        platform: Platform::Windows,
        pintura_browser: None,
        path_env: None,
        home: None,
        xdg_cache_home: None,
        local_app_data: Some(PathBuf::from("C:/Users/test/AppData/Local")),
        program_files: Some(PathBuf::from("C:/Program Files")),
        program_files_x86: Some(PathBuf::from("C:/Program Files (x86)")),
        playwright_browsers_path: None,
        wsl_distro_name: None,
        arch: "x86_64",
    };
    let win_candidates = BrowserDiscovery::candidates(&win_ctx);
    assert!(
        win_candidates[0]
            .to_string_lossy()
            .ends_with("Microsoft/Edge/Application/msedge.exe")
    );
}

#[test]
fn launch_args_always_include_font_render_hinting_none() {
    let args = build_launch_args(Path::new("/tmp/test-profile"), false);
    assert!(args.contains(&"--font-render-hinting=none".to_string()));
    assert!(args.contains(&"--headless".to_string()));
    assert!(args.contains(&"--remote-debugging-port=0".to_string()));
    assert!(args.contains(&"--user-data-dir=/tmp/test-profile".to_string()));
    assert!(!args.contains(&"--no-sandbox".to_string()));

    let no_sb = build_launch_args(Path::new("/tmp/test-profile"), true);
    assert!(no_sb.contains(&"--no-sandbox".to_string()));
}

#[test]
fn parse_devtools_ws_url_and_sandbox_detection() {
    assert_eq!(
        parse_devtools_ws_url(
            "DevTools listening on ws://127.0.0.1:43211/devtools/browser/abc-123"
        ),
        Some("ws://127.0.0.1:43211/devtools/browser/abc-123".to_string())
    );
    assert_eq!(parse_devtools_ws_url("some other stderr line"), None);

    assert!(looks_like_sandbox_error(
        "FATAL:sandbox/linux/services/credentials.cc:131 Function not implemented (38)"
    ));
    assert!(looks_like_sandbox_error(
        "FATAL:sandbox/linux/suid/client/setuid_sandbox_host.cc:172] The SUID sandbox helper binary was found, but is \
         not configured correctly. Rather than run without sandboxing I'm aborting now."
    ));
    assert!(!looks_like_sandbox_error("normal startup output"));
}
