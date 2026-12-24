mod common;

use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use common::{DeckFixture, TempFolder, repo_root};
use pintura_server::{InstanceRegistry, ServerInstance};

fn pintura_bin() -> &'static str {
    env!("CARGO_BIN_EXE_pintura")
}

struct RetireGuard {
    instances_dir: PathBuf,
}

impl RetireGuard {
    fn retire_all(&self) {
        if !self.instances_dir.is_dir() {
            return;
        }
        let Ok(entries) = fs::read_dir(&self.instances_dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            let Ok(inst) = serde_json::from_str::<ServerInstance>(&text) else {
                continue;
            };
            let _ = send_retire(inst.port);
        }
    }
}

impl Drop for RetireGuard {
    fn drop(&mut self) {
        self.retire_all();
    }
}

fn send_retire(port: u16) -> std::io::Result<u16> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let req = format!(
        "POST /api/retire HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(req.as_bytes())?;
    stream.flush()?;
    let mut buf = String::new();
    let _ = stream.read_to_string(&mut buf);
    let status = buf
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    Ok(status)
}

fn read_single_instance(instances_dir: &Path) -> ServerInstance {
    let files: Vec<PathBuf> = fs::read_dir(instances_dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
        .collect();
    assert_eq!(
        files.len(),
        1,
        "expected exactly 1 server instance file, found {files:?}"
    );
    let text = fs::read_to_string(&files[0]).unwrap();
    serde_json::from_str(&text).unwrap()
}

#[test]
fn live_headless_server_starts_reuses_same_pid_and_retires_cleanly() {
    let tmp = TempFolder::new();
    let cache = tmp.path_to("cache");
    let data = tmp.path_to("data");
    fs::create_dir_all(&cache).unwrap();
    fs::create_dir_all(&data).unwrap();
    let instances_dir = cache.join("instances");
    let _guard = RetireGuard {
        instances_dir: instances_dir.clone(),
    };

    let deck = repo_root().join("presentations/example");

    // 1. Cold --check --json starts a --headless-server + browser and registers it.
    let run1 = Command::new(pintura_bin())
        .arg(&deck)
        .args(["--check", "--json"])
        .env("PINTURA_CACHE", &cache)
        .env("XDG_DATA_HOME", &data)
        .output()
        .unwrap();
    assert_eq!(
        run1.status.code(),
        Some(0),
        "cold --check failed: {}",
        String::from_utf8_lossy(&run1.stderr)
    );
    let inst1 = read_single_instance(&instances_dir);
    assert!(inst1.headless);

    // 2. Warm --check --json reuses the exact same headless server PID & port.
    let run2 = Command::new(pintura_bin())
        .arg(&deck)
        .args(["--check", "--json"])
        .env("PINTURA_CACHE", &cache)
        .env("XDG_DATA_HOME", &data)
        .output()
        .unwrap();
    assert_eq!(
        run2.status.code(),
        Some(0),
        "warm --check failed: {}",
        String::from_utf8_lossy(&run2.stderr)
    );
    assert_eq!(run1.stdout, run2.stdout);
    let inst2 = read_single_instance(&instances_dir);
    assert_eq!(inst1.process_id, inst2.process_id);
    assert_eq!(inst1.port, inst2.port);

    // 3. --screenshot cover reuses the same server and produces a 1920x1080 PNG.
    let shot_out = tmp.path_to("cover.png");
    let shot = Command::new(pintura_bin())
        .arg(&deck)
        .args(["--screenshot", "cover", "--output"])
        .arg(&shot_out)
        .env("PINTURA_CACHE", &cache)
        .env("XDG_DATA_HOME", &data)
        .output()
        .unwrap();
    assert_eq!(
        shot.status.code(),
        Some(0),
        "--screenshot failed: {}",
        String::from_utf8_lossy(&shot.stderr)
    );
    let png = fs::read(&shot_out).unwrap();
    assert_eq!(&png[0..8], b"\x89PNG\r\n\x1a\n");
    let width = u32::from_be_bytes([png[16], png[17], png[18], png[19]]);
    let height = u32::from_be_bytes([png[20], png[21], png[22], png[23]]);
    assert_eq!((width, height), (1920, 1080));

    // 4. POST /api/retire cleanly unregisters and stops the headless server + Chromium child.
    let status = send_retire(inst1.port).unwrap();
    assert_eq!(status, 200);

    let registry = InstanceRegistry::new(&instances_dir);
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        let log_gone = !cache
            .join(format!("headless-{}.log", inst1.process_id))
            .exists();
        let json_gone = !instances_dir
            .join(format!("{}.json", inst1.process_id))
            .exists();
        if json_gone && log_gone && registry.find_by_pid(inst1.process_id).is_none() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!(
        "headless server {} did not clean up instance/log files after /api/retire",
        inst1.process_id
    );
}

#[test]
fn broken_presentation_check_exits_one_without_starting_headless_server() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/presentation.yaml",
        "name: Broken\ntheme: ../missing\nslides: [one]\n",
    );
    let cache = deck.folder.path_to("cache");
    let data = deck.folder.path_to("data");
    fs::create_dir_all(&cache).unwrap();
    fs::create_dir_all(&data).unwrap();

    let out = Command::new(pintura_bin())
        .arg(deck.folder.path_to("deck"))
        .args(["--check", "--json"])
        .env("PINTURA_CACHE", &cache)
        .env("XDG_DATA_HOME", &data)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let parsed: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(parsed["errors"], 1);
    assert!(!cache.join("instances").exists());
}

#[test]
fn missing_browser_override_returns_error_and_retires_cleanly() {
    let tmp = TempFolder::new();
    let cache = tmp.path_to("cache");
    let data = tmp.path_to("data");
    fs::create_dir_all(&cache).unwrap();
    fs::create_dir_all(&data).unwrap();
    let instances_dir = cache.join("instances");
    let guard = RetireGuard {
        instances_dir: instances_dir.clone(),
    };

    let deck = repo_root().join("presentations/example");
    let out = Command::new(pintura_bin())
        .arg(&deck)
        .args(["--screenshot", "cover"])
        .env("PINTURA_CACHE", &cache)
        .env("XDG_DATA_HOME", &data)
        .env("PINTURA_BROWSER", "/nonexistent/browser-bin")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("PINTURA_BROWSER='/nonexistent/browser-bin'"),
        "unexpected stderr: {stderr}"
    );
    guard.retire_all();
}
