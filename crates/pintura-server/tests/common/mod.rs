#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use pintura_loader::{BookReader, load_presentation};
use pintura_model::files::GitObjects;
use pintura_model::model::Presentation;
use pintura_model::yaml::LoadError;
use pintura_server::{PresentationStore, PreviewServer};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::net::tcp::OwnedReadHalf;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

pub const TWO_COMMENTS: &str = "\
- id: a1
  slide: two
  element: title
  at: [12, 8]
  by: Daniel
  date: 2026-10-07 13:00
  text: Say what the results are

- id: b2
  slide: two
  at: [480, 300]
  by: Daniel
  date: 2026-10-07 13:05
  text: |-
    Too empty.
    Add the chart from the book.";

pub const THEME: &str = r##"name: Test

colors:
  dark1: "#000000"
  light1: "#FFFFFF"
  dark2: "#44546A"
  light2: "#E7E6E6"
  accent1: "#4472C4"
  accent2: "#ED7D31"
  accent3: "#A5A5A5"
  accent4: "#FFC000"
  accent5: "#5B9BD5"
  accent6: "#70AD47"
  hyperlink: "#0563C1"
  followed_hyperlink: "#954F72"

named_colors:
  muted: dark1 lighter 50

fonts:
  heading: Georgia
  body: Arial

title: { frame: [40, 24, 880, 56], style: title }

areas:
  content: [40, 100, 880, 380]
  left: [40, 100, 430, 380]
"##;

pub const STYLES: &str = r##"text:
  font: body
  size: 16
  color: dark1
  align: left
  valign: top
  insets: [7.2, 3.6, 7.2, 3.6]
  levels:
    1: { bullet: "•", indent: 18, space_before: 6 }
    2: { bullet: "–", size: 14, indent: 36 }

shape_text: { align: center, valign: middle }

picture: { fit: contain }

shape: { fill: light2, stroke: { color: dark1, width: 1 } }

line: { stroke: { color: dark1, width: 1 } }

styles:
  title: { font: heading, size: 28 }
  caption: { size: 11, color: muted }
  lead: { size: 18, bold: true }
  callout: { size: 20, color: accent1 }
  emphasis: { bold: true, color: accent1 }
  negative: { color: "#C00000" }

chart:
  series_colors: [accent1, accent2, accent3]
  text: { size: 11, color: dark1 }
  value_axis: { gridlines: true }
  legend: bottom

charts:
  minimal:
    value_axis: { visible: false }
    data_labels: { show: value, position: center }

formats:
  billions: { scale: 0.001, decimals: 1, prefix: "$", suffix: B, negative: parentheses, negative_style: negative }
  dollars: { negative: parentheses, negative_style: negative }
  long_date: { date: "MMMM D, YYYY" }

tables:
  plain:
    header: { bold: true, fill: light2, border_bottom: { color: dark1, width: 1 } }
    total: { bold: true, border_top: { color: dark1, width: 1 }, border_bottom: { color: dark1, width: 2 } }
    banded: light2 lighter 50
    indent: 12
"##;

pub struct DeckFixture {
    pub root: PathBuf,
    pub books: Option<Arc<dyn BookReader>>,
}

impl DeckFixture {
    pub fn new() -> Self {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "pintura-server-test-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let fixture = Self { root, books: None };
        fixture.write("theme/theme.yaml", THEME);
        fixture.write("theme/styles.yaml", STYLES);
        fixture.write(
            "theme/layouts/content.yaml",
            "name: Content\nelements:\n  - id: page\n    text: ${slide}\n    style: caption\n    frame: [860, 510, 60, 16]\n",
        );
        fixture.write(
            "theme/layouts/cover.yaml",
            "name: Cover\ntitle: { frame: [60, 190, 840, 90], color: light1 }\nplaceholders:\n  subtitle: { frame: [60, 290, 840, 40], style: caption }\nareas:\n  left: [60, 340, 400, 100]\n",
        );
        fixture.write(
            "deck/presentation.yaml",
            "name: Test deck\ntheme: ../theme\nfields:\n  footer: Confidential\nslides:\n  - one\n  - section: Results\n  - two\n",
        );
        fixture.write(
            "deck/slides/one.yaml",
            "layout: cover\ntitle: Hello\nplaceholders:\n  subtitle: ${footer}\n",
        );
        fixture.write(
            "deck/slides/two.yaml",
            "layout: content\ntitle: Results in ${section}\n",
        );
        fixture
    }

    pub fn write(&self, relative: &str, content: &str) {
        let path = self.path_to(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
    }

    pub fn chart(&self, yaml: &str) {
        self.chart_with_csv(yaml, "segment,2024,2025\nSpace,3796,4086\nAI,2620,-3201");
    }

    pub fn chart_with_csv(&self, yaml: &str, csv: &str) {
        self.write("deck/charts/revenue.yaml", yaml);
        self.write("deck/charts/revenue.csv", csv);
        self.write(
            "deck/slides/chart.yaml",
            "layout: content\nelements:\n  - id: chart\n    chart: revenue\n    frame: left\n",
        );
        self.write(
            "deck/presentation.yaml",
            "name: Test deck\ntheme: ../theme\nslides:\n  - chart\n",
        );
    }

    pub fn read(&self, relative: &str) -> String {
        fs::read_to_string(self.path_to(relative)).unwrap()
    }

    pub fn exists(&self, relative: &str) -> bool {
        self.path_to(relative).exists()
    }

    pub fn path_to(&self, relative: &str) -> PathBuf {
        if relative.is_empty() {
            self.root.clone()
        } else {
            self.root.join(relative)
        }
    }

    pub fn deck_dir(&self) -> PathBuf {
        self.root.join("deck")
    }

    pub fn load(&self) -> Presentation {
        self.try_load().unwrap()
    }

    pub fn try_load(&self) -> Result<Presentation, LoadError> {
        load_presentation(
            &self.deck_dir(),
            Some(&self.root),
            self.books.as_deref(),
            None,
        )
    }
}

impl Drop for DeckFixture {
    fn drop(&mut self) {
        GitObjects::close(&self.root);
        let _ = fs::remove_dir_all(&self.root);
    }
}

pub fn git(folder: &Path, args: &[&str]) {
    let mut cmd = Command::new("git");
    cmd.current_dir(folder);
    cmd.args(["-c", "user.name=Test", "-c", "user.email=test@example.com"]);
    cmd.args(args);
    let out = cmd.output().expect("git failed to spawn");
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
    if args.first() == Some(&"init") {
        git(folder, &["config", "core.autocrlf", "false"]);
    }
}

pub fn git_commit(folder: &Path) {
    git_commit_msg(folder, "first");
}

pub fn git_commit_msg(folder: &Path, message: &str) {
    if !folder.join(".git").exists() {
        git(folder, &["init", "-q"]);
    }
    git(folder, &["add", "."]);
    git(folder, &["commit", "-q", "-m", message]);
}

pub fn slide_body(title: &str) -> String {
    format!(
        "layout: content\ntitle: {title}\nelements:\n  - id: note\n    text: A note that stays as it was\n    frame: [40, 400, 300, 40]\n  - id: source\n    text: A source that stays as it was\n    frame: [40, 460, 300, 20]\n"
    )
}

pub fn git_rename(deck: &DeckFixture, from: &str, to: &str, title: Option<&str>) {
    git(
        &deck.root,
        &[
            "mv",
            &format!("deck/slides/{from}.yaml"),
            &format!("deck/slides/{to}.yaml"),
        ],
    );
    let manifest = deck.read("deck/presentation.yaml");
    deck.write(
        "deck/presentation.yaml",
        &manifest.replace(&format!("- {from}\n"), &format!("- {to}\n")),
    );
    if let Some(title) = title {
        deck.write(&format!("deck/slides/{to}.yaml"), &slide_body(title));
    }
    git(
        &deck.root,
        &["commit", "-q", "-am", &format!("renamed {from} to {to}")],
    );
}

pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    pub fn header_values(&self, name: &str) -> Vec<&str> {
        self.headers
            .iter()
            .filter(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
            .collect()
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_else(|e| {
            panic!(
                "invalid json (status {}): {e}\nbody: {}",
                self.status,
                self.text()
            )
        })
    }

    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

pub struct Served {
    pub url: String,
    pub port: u16,
    pub store: Arc<PresentationStore>,
    server: Option<PreviewServer>,
}

impl Served {
    pub async fn start(deck: &DeckFixture) -> Self {
        Self::start_with(deck, None, false).await
    }

    pub async fn start_with(deck: &DeckFixture, assets: Option<&Path>, background: bool) -> Self {
        let assets_dir = assets.unwrap_or(&deck.root);
        let store = PresentationStore::new(
            deck.deck_dir(),
            assets_dir,
            PresentationStore::null_log(),
            deck.books.clone(),
            background,
        );
        let server = PreviewServer::start(Arc::clone(&store), None, 0)
            .await
            .expect("start preview server");
        let port = server.port();
        Self {
            url: format!("http://127.0.0.1:{port}"),
            port,
            store,
            server: Some(server),
        }
    }

    pub async fn get(&self, path: &str) -> HttpResponse {
        self.request("GET", path, &[], None).await
    }

    pub async fn get_json(&self, path: &str) -> Value {
        let res = self.get(path).await;
        assert!(
            res.is_success(),
            "GET {path} failed with {}: {}",
            res.status,
            res.text()
        );
        res.json()
    }

    pub async fn post_json(&self, path: &str, payload: &Value) -> HttpResponse {
        let body = serde_json::to_vec(payload).unwrap();
        self.request(
            "POST",
            path,
            &[("Content-Type", "application/json")],
            Some(&body),
        )
        .await
    }

    pub async fn request(
        &self,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: Option<&[u8]>,
    ) -> HttpResponse {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port))
            .await
            .expect("connect to preview server");

        let has_host = headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("host"));
        let has_connection = headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("connection"));

        let mut req = format!("{method} {path} HTTP/1.1\r\n");
        if !has_host {
            req.push_str(&format!("Host: 127.0.0.1:{}\r\n", self.port));
        }
        for (name, value) in headers {
            req.push_str(&format!("{name}: {value}\r\n"));
        }
        if let Some(bytes) = body {
            req.push_str(&format!("Content-Length: {}\r\n", bytes.len()));
        }
        if !has_connection {
            req.push_str("Connection: close\r\n");
        }
        req.push_str("\r\n");

        stream.write_all(req.as_bytes()).await.unwrap();
        if let Some(bytes) = body {
            stream.write_all(bytes).await.unwrap();
        }
        stream.flush().await.unwrap();

        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).await.unwrap();

        let split = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .expect("HTTP header boundary");
        let head = String::from_utf8_lossy(&raw[..split]);
        let mut lines = head.split("\r\n");
        let status_line = lines.next().expect("status line");
        let status: u16 = status_line
            .split_whitespace()
            .nth(1)
            .expect("status code")
            .parse()
            .expect("numeric status code");

        let mut resp_headers = Vec::new();
        for line in lines {
            if let Some((name, value)) = line.split_once(':') {
                resp_headers.push((name.trim().to_string(), value.trim().to_string()));
            }
        }

        let raw_body = &raw[split + 4..];
        let is_chunked = resp_headers.iter().any(|(k, v)| {
            k.eq_ignore_ascii_case("transfer-encoding")
                && v.to_ascii_lowercase().contains("chunked")
        });

        let body = if method.eq_ignore_ascii_case("HEAD") {
            Vec::new()
        } else if is_chunked {
            decode_chunked(raw_body)
        } else {
            raw_body.to_vec()
        };

        HttpResponse {
            status,
            headers: resp_headers,
            body,
        }
    }

    pub async fn open_sse(&self, path: &str) -> (u16, BufReader<OwnedReadHalf>) {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port))
            .await
            .expect("connect to SSE endpoint");
        let req = format!(
            "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAccept: text/event-stream\r\n\r\n",
            self.port
        );
        stream.write_all(req.as_bytes()).await.unwrap();
        stream.flush().await.unwrap();

        let (read_half, _write_half) = stream.into_split();
        // Keep _write_half alive? No, if dropped in half-split it only closes write side? Actually
        // OwnedWriteHalf drop does NOT close the socket, only shuts down write when dropped? Wait:
        // Tokio's OwnedWriteHalf::drop calls shutdown(Write) unless forgotten or kept! Wait: we want
        // the TCP connection to stay open for reading, and Axum won't drop the SSE until read EOF or
        // server shutdown. Even better: return BufReader<TcpStream> directly! Let's check: we wrote
        // the request already and don't need write_half separately.
        let _ = _write_half;
        let mut reader = BufReader::new(read_half);
        let mut status_line = String::new();
        reader.read_line(&mut status_line).await.unwrap();
        let status: u16 = status_line
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).await.unwrap();
            if line == "\r\n" || line == "\n" || line.is_empty() {
                break;
            }
        }
        (status, reader)
    }

    pub async fn open_sse_stream(&self, path: &str) -> (u16, bool, BufReader<TcpStream>) {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port))
            .await
            .expect("connect to SSE endpoint");
        let req = format!(
            "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAccept: text/event-stream\r\n\r\n",
            self.port
        );
        stream.write_all(req.as_bytes()).await.unwrap();
        stream.flush().await.unwrap();

        let mut reader = BufReader::new(stream);
        let mut status_line = String::new();
        reader.read_line(&mut status_line).await.unwrap();
        let status: u16 = status_line
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        let mut chunked = false;
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).await.unwrap();
            if line.to_ascii_lowercase().starts_with("transfer-encoding:")
                && line.to_ascii_lowercase().contains("chunked")
            {
                chunked = true;
            }
            if line == "\r\n" || line == "\n" || line.is_empty() {
                break;
            }
        }
        (status, chunked, reader)
    }

    pub async fn stop(&mut self) {
        if let Some(server) = self.server.take() {
            server.stop().await;
        }
    }
}

impl Drop for Served {
    fn drop(&mut self) {
        if let Some(server) = self.server.take() {
            server.shutdown();
            drop(server);
        }
        self.store.dispose();
    }
}

fn decode_chunked(mut input: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let Some(crlf) = input.windows(2).position(|w| w == b"\r\n") else {
            break;
        };
        let size_str = std::str::from_utf8(&input[..crlf])
            .unwrap_or("")
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let Ok(size) = usize::from_str_radix(size_str, 16) else {
            break;
        };
        input = &input[crlf + 2..];
        if size == 0 {
            break;
        }
        if input.len() < size {
            out.extend_from_slice(input);
            break;
        }
        out.extend_from_slice(&input[..size]);
        input = &input[size..];
        if input.starts_with(b"\r\n") {
            input = &input[2..];
        }
    }
    out
}

#[cfg(unix)]
pub struct RestorePermissions {
    path: PathBuf,
    mode: u32,
}

#[cfg(unix)]
impl RestorePermissions {
    pub fn unreadable(path: &Path) -> Self {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(path).unwrap().permissions().mode();
        fs::set_permissions(path, fs::Permissions::from_mode(0o000)).unwrap();
        Self {
            path: path.to_path_buf(),
            mode,
        }
    }

    pub fn undeletable(path: &Path) -> Self {
        use std::os::unix::fs::PermissionsExt;
        let folder = path.parent().unwrap();
        let mode = fs::metadata(folder).unwrap().permissions().mode();
        fs::set_permissions(folder, fs::Permissions::from_mode(0o500)).unwrap();
        Self {
            path: folder.to_path_buf(),
            mode,
        }
    }
}

#[cfg(unix)]
impl Drop for RestorePermissions {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&self.path, fs::Permissions::from_mode(self.mode));
    }
}
