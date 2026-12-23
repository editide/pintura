use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::Router;
use axum::extract::{Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use pintura_browser::{FontFolders, HeadlessBrowser};
use pintura_loader::load_presentation;
use pintura_model::{DiskFiles, Presentation, theme_fonts};
use pintura_scene::{PayloadBuilder, ThemeView};
use tokio::net::TcpListener;
use tokio::sync::watch;

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "pintura-browser-int-{label}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn write(&self, rel: &str, content: &str) {
        let path = self.0.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()
        .unwrap()
}

fn wwwroot_dir() -> PathBuf {
    repo_root().join("src/Pintura/wwwroot")
}

fn fixture_theme() -> &'static str {
    r##"name: Test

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
"##
}

fn fixture_styles() -> &'static str {
    r##"text:
  font: body
  size: 16
  color: dark1
  align: left
  valign: top
  insets: [7.2, 3.6, 7.2, 3.6]

shape_text: { align: center, valign: middle }

picture: { fit: contain }

shape: { fill: light2, stroke: { color: dark1, width: 1 } }

line: { stroke: { color: dark1, width: 1 } }

styles:
  title: { font: heading, size: 28 }
  caption: { size: 11, color: muted }
"##
}

fn write_basic_deck(dir: &TempDir) {
    dir.write("theme/theme.yaml", fixture_theme());
    dir.write("theme/styles.yaml", fixture_styles());
    dir.write(
        "theme/layouts/content.yaml",
        "name: Content\nelements:\n  - id: page\n    text: ${slide}\n    style: caption\n    frame: [860, 510, 60, 16]\n",
    );
    dir.write(
        "deck/presentation.yaml",
        "name: Test deck\ntheme: ../theme\nslides: [one, two]\n",
    );
    dir.write(
        "deck/slides/one.yaml",
        "layout: content\ntitle: First slide\nelements:\n  - id: body\n    frame: [40, 100, 880, 60]\n    text: Hello from slide one\n",
    );
    dir.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Results\nelements:\n  - id: body\n    frame: [40, 100, 880, 60]\n    text: Hello from slide two\n",
    );
}

#[derive(Clone)]
struct TestServerState {
    deck_root: PathBuf,
    wwwroot: PathBuf,
    asset_version: Arc<AtomicI64>,
}

struct TestServer {
    url: String,
    asset_version: Arc<AtomicI64>,
    shutdown_tx: watch::Sender<bool>,
    handle: Option<tokio::task::JoinHandle<()>>,
}

impl TestServer {
    async fn start(deck_root: PathBuf) -> Self {
        let asset_version = Arc::new(AtomicI64::new(1));
        let state = TestServerState {
            deck_root,
            wwwroot: wwwroot_dir(),
            asset_version: Arc::clone(&asset_version),
        };
        let app = Router::new()
            .route("/api/presentation", get(get_presentation))
            .route("/api/theme", get(get_theme))
            .route("/api/events", get(get_events))
            .route("/api/media", get(get_media))
            .fallback(serve_static)
            .with_state(state);

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    let _ = shutdown_rx.wait_for(|&s| s).await;
                })
                .await;
        });

        Self {
            url: format!("http://127.0.0.1:{port}"),
            asset_version,
            shutdown_tx,
            handle: Some(handle),
        }
    }

    async fn stop(mut self) {
        let _ = self.shutdown_tx.send(true);
        if let Some(h) = self.handle.take() {
            let _ = h.await;
        }
    }
}

async fn get_presentation(State(state): State<TestServerState>) -> Response {
    let presentation: Presentation =
        load_presentation(&state.deck_root, None, None, None).expect("fixture deck must load");
    let files = DiskFiles;
    let ver = state.asset_version.load(Ordering::Relaxed);
    let payload = PayloadBuilder::build(
        &presentation,
        ver,
        &|path: &str, fill: Option<&str>| PayloadBuilder::media_url(&files, path, fill),
        None,
    );
    let json_text = serde_json::to_string(&payload).unwrap();
    let mut resp = Response::new(axum::body::Body::from(json_text));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    resp
}

async fn get_theme(State(state): State<TestServerState>) -> Response {
    let presentation: Presentation =
        load_presentation(&state.deck_root, None, None, None).expect("fixture deck must load");
    let files = DiskFiles;
    let payload = ThemeView::build(
        &presentation,
        |path: &str, fill: Option<&str>| PayloadBuilder::media_url(&files, path, fill),
        None,
    );
    let json_text = serde_json::to_string(&payload).unwrap();
    let mut resp = Response::new(axum::body::Body::from(json_text));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    resp
}

async fn get_events() -> Response {
    let mut resp = Response::new(axum::body::Body::from("retry: 60000\ndata: 1\n\n"));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/event-stream"),
    );
    resp
}

async fn get_media(Query(params): Query<HashMap<String, String>>) -> Response {
    let Some(path) = params.get("path") else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Ok(bytes) = fs::read(path) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let ct = if path.ends_with(".ttf") {
        "font/ttf"
    } else if path.ends_with(".otf") {
        "font/otf"
    } else if path.ends_with(".svg") {
        "image/svg+xml"
    } else if path.ends_with(".png") {
        "image/png"
    } else {
        "application/octet-stream"
    };
    let mut resp = Response::new(axum::body::Body::from(bytes));
    resp.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(ct));
    resp
}

async fn serve_static(State(state): State<TestServerState>, uri: axum::http::Uri) -> Response {
    let rel = uri.path().trim_start_matches('/');
    let rel = if rel.is_empty() { "index.html" } else { rel };
    let path = state.wwwroot.join(rel);
    let Ok(bytes) = fs::read(&path) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let ct = match path.extension().and_then(|e| e.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "application/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        _ => "application/octet-stream",
    };
    let mut resp = Response::new(axum::body::Body::from(bytes));
    resp.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(ct));
    resp
}

fn png_ihdr(png: &[u8]) -> (u32, u32, u8) {
    assert!(png.len() >= 26, "PNG too short");
    assert_eq!(&png[0..8], b"\x89PNG\r\n\x1a\n", "missing PNG signature");
    assert_eq!(&png[12..16], b"IHDR", "missing IHDR chunk");
    let width = u32::from_be_bytes([png[16], png[17], png[18], png[19]]);
    let height = u32::from_be_bytes([png[20], png[21], png[22], png[23]]);
    let color_type = png[25];
    (width, height, color_type)
}

#[tokio::test]
async fn svg_rasterize_produces_rgba_png_at_requested_size() {
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100" viewBox="0 0 200 100">
        <rect x="20" y="20" width="160" height="60" fill="#2563EB"/>
    </svg>"##
        .to_vec();

    let pngs = HeadlessBrowser::rasterize(&[(svg.clone(), 200, 100)])
        .await
        .expect("static rasterize should succeed");
    assert_eq!(pngs.len(), 1);
    let (w, h, color_type) = png_ihdr(&pngs[0]);
    assert_eq!(w, 200);
    assert_eq!(h, 100);
    assert_eq!(color_type, 6, "PNG must be RGBA (color_type=6)");
}

#[tokio::test]
async fn small_text_is_measured_at_its_true_width_rather_than_at_whole_pixel_glyph_advances() {
    let files = FontFolders::files();
    let Some(font) = files
        .iter()
        .find(|f| Path::new(f).file_name().and_then(|n| n.to_str()) == Some("DejaVuSans.ttf"))
        .or_else(|| {
            files
                .iter()
                .find(|f| f.to_ascii_lowercase().ends_with(".ttf"))
        })
    else {
        return;
    };

    let dir = TempDir::new("true-width");
    write_basic_deck(&dir);
    let fonts_dir = dir.0.join("theme/fonts");
    fs::create_dir_all(&fonts_dir).unwrap();
    let copied = fonts_dir.join(Path::new(font).file_name().unwrap());
    fs::copy(font, &copied).unwrap();

    let faces = theme_fonts::read(&fonts_dir, None);
    let Some(face) = faces.first() else {
        return;
    };
    dir.write(
        "theme/theme.yaml",
        &fixture_theme().replace("body: Arial", &format!("body: {}", face.family)),
    );
    dir.write(
        "deck/slides/two.yaml",
        r#"layout: content
title: Results
elements:
  - id: small
    text: "2026 loans: SOFR + 2.25% to 5.50%, about 15% all-in"
    size: 11
    insets: [0, 0, 0, 0]
    fit: grow
    wrap: false
    frame: [40, 100, 20, 20]
  - id: large
    text: "2026 loans: SOFR + 2.25% to 5.50%, about 15% all-in"
    size: 110
    insets: [0, 0, 0, 0]
    fit: grow
    wrap: false
    frame: [40, 200, 20, 200]
"#,
    );

    let server = TestServer::start(dir.0.join("deck")).await;
    let headless = HeadlessBrowser::new(server.url.clone());

    let measurement = headless
        .measure(Some(&["two".to_string()]), None)
        .await
        .expect("measure should succeed");

    let small = measurement
        .boxes
        .iter()
        .find(|b| b.id == "small")
        .and_then(|b| b.width)
        .expect("small box must have measured width");
    let large = measurement
        .boxes
        .iter()
        .find(|b| b.id == "large")
        .and_then(|b| b.width)
        .expect("large box must have measured width");

    assert!(
        (small * 10.0 - large).abs() <= large * 0.003,
        "expected small * 10 ({}) to be within 0.3% of large ({large}); hinting may be enabled",
        small * 10.0
    );

    headless.dispose().await;
    server.stop().await;
}

#[tokio::test]
async fn pdf_print_and_screenshots_work_and_dispose_cleanly() {
    let dir = TempDir::new("print-shot");
    write_basic_deck(&dir);

    let server = TestServer::start(dir.0.join("deck")).await;
    let version = Arc::clone(&server.asset_version);
    let url = server.url.clone();
    let headless = HeadlessBrowser::with_url_fn(
        move || url.clone(),
        Some(Box::new(move || version.load(Ordering::Relaxed))),
    );

    // Print PDF
    let pdf_bytes = headless
        .print(&[960.0, 540.0])
        .await
        .expect("print should succeed");
    let pdf_text = String::from_utf8_lossy(&pdf_bytes);
    assert!(pdf_text.starts_with("%PDF-"), "output must be PDF");
    assert!(pdf_text.contains("/Count 2"), "PDF must have 2 pages");
    assert_eq!(
        pdf_text.matches("/MediaBox [0 0 960 540]").count(),
        2,
        "each slide must have 960x540 MediaBox"
    );
    assert!(pdf_text.contains("/BaseFont"), "PDF must keep text as text");
    assert!(
        !pdf_text.contains("/Subtype /Image"),
        "PDF without pictures must not rasterize text to images"
    );

    // Single slide screenshot at 2x DPR (960x540 -> 1920x1080)
    let shot = headless
        .screenshot(Some("one"))
        .await
        .expect("slide screenshot should succeed");
    let (w, h, _) = png_ihdr(&shot);
    assert_eq!(w, 1920);
    assert_eq!(h, 1080);

    // Contact sheet screenshot
    let sheet = headless
        .screenshot(None)
        .await
        .expect("sheet screenshot should succeed");
    let (sw, sh, _) = png_ihdr(&sheet);
    assert!(sw > 0 && sh > 0);

    // Theme screenshot (1440px wide, opens & closes temporary target)
    let theme = headless
        .theme_screenshot()
        .await
        .expect("theme screenshot should succeed");
    let (tw, th, _) = png_ihdr(&theme);
    assert_eq!(tw, 1440);
    assert!(th > 0);

    // Asset version bump triggers reload without error
    server.asset_version.fetch_add(1, Ordering::Relaxed);
    let meas = headless
        .measure(Some(&["one".to_string()]), None)
        .await
        .expect("measure after asset bump should succeed");
    assert!(!meas.boxes.is_empty());

    // Instance rasterize_async
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="60"><circle cx="60" cy="30" r="20" fill="#1E222A"/></svg>"##.to_vec();
    let pngs = headless
        .rasterize_async(&[(svg, 120, 60)])
        .await
        .expect("rasterize_async should succeed");
    assert_eq!(png_ihdr(&pngs[0]), (120, 60, 6));

    headless.dispose().await;
    server.stop().await;
}
