use std::io::{Cursor, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::thread;

use pintura_browser::{BrowserDiscovery, DiscoveryContext, Platform, is_executable_file};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

const SHELL: &str = "chrome-headless-shell-linux64/chrome-headless-shell";

/// Answers one request with `status` and `body`, and returns the path it asked for.
fn answer_once(status: &'static str, body: Vec<u8>) -> (String, thread::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let host = format!("http://{}", listener.local_addr().unwrap());
    let asked = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = Vec::new();
        let mut byte = [0];
        while !request.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap() == 1 {
            request.push(byte[0]);
        }
        let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
        stream.write_all(head.as_bytes()).unwrap();
        stream.write_all(&body).unwrap();
        String::from_utf8(request).unwrap().split(' ').nth(1).unwrap().to_string()
    });
    (host, asked)
}

fn context(cache: &Path, host: &str) -> DiscoveryContext {
    DiscoveryContext {
        platform: Platform::Linux,
        pintura_browser: None,
        path_env: None,
        home: None,
        xdg_cache_home: None,
        local_app_data: None,
        program_files: None,
        program_files_x86: None,
        playwright_browsers_path: Some(cache.to_path_buf()),
        playwright_download_host: Some(host.to_string()),
        arch: "x86_64",
    }
}

fn cache(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("pintura-fetch-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    path
}

#[test]
fn chromium_is_fetched_into_playwrights_cache_and_found_there_afterwards() {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file(SHELL, SimpleFileOptions::default().unix_permissions(0o755)).unwrap();
    zip.write_all(b"a browser").unwrap();
    let (host, asked) = answer_once("200 OK", zip.finish().unwrap().into_inner());
    let cache = cache("found");

    BrowserDiscovery::fetch(&context(&cache, &host)).unwrap();

    assert_eq!(asked.join().unwrap(), "/builds/cft/156.0.8078.4/linux64/chrome-headless-shell-linux64.zip");
    let folder = cache.join("chromium_headless_shell-1248");
    assert!(BrowserDiscovery::candidates(&context(&cache, &host)).contains(&folder.join(SHELL)));
    assert!(is_executable_file(&folder.join(SHELL)));
    assert!(folder.join("INSTALLATION_COMPLETE").is_file());
    assert_eq!(std::fs::read_dir(&cache).unwrap().count(), 1);
    let _ = std::fs::remove_dir_all(&cache);
}

#[test]
fn a_fetch_that_fails_says_why_and_leaves_nothing_behind() {
    let (host, _) = answer_once("404 Not Found", Vec::new());
    let cache = cache("failed");

    let error = BrowserDiscovery::fetch(&context(&cache, &host)).unwrap_err().to_string();

    assert!(error.starts_with("could not fetch headless Chromium: ") && error.contains("404"), "{error}");
    assert_eq!(std::fs::read_dir(&cache).unwrap().count(), 0);
    let _ = std::fs::remove_dir_all(&cache);
}
