mod common;

use std::collections::HashMap;
use std::fs;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Body;
use axum::extract::Query;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use common::DeckFixture;
use pintura_cli::{BrowserCommands, CommandLineOptions};
use pintura_scene::{BoxMeasure, FontMeasure, Measurement};
use pintura_server::{InstanceRegistry, ServerInstance};
use tokio::net::TcpListener;
use tokio::sync::oneshot;

type MeasureHandler = Arc<dyn Fn(&HashMap<String, String>) -> Measurement + Send + Sync>;
type ScreenshotHandler = Arc<dyn Fn(&HashMap<String, String>) -> Response + Send + Sync>;

struct StubServer {
    registry: InstanceRegistry,
    instance: ServerInstance,
    requests: Arc<Mutex<Vec<String>>>,
    shutdown: Option<oneshot::Sender<()>>,
    task: Option<tokio::task::JoinHandle<()>>,
}

impl StubServer {
    async fn start(
        deck_root: &Path,
        registry: &InstanceRegistry,
        measure: MeasureHandler,
        screenshot: Option<ScreenshotHandler>,
    ) -> Self {
        let requests = Arc::new(Mutex::new(Vec::new()));
        let req_m = Arc::clone(&requests);
        let req_s = Arc::clone(&requests);

        let screenshot_fn: ScreenshotHandler = screenshot.unwrap_or_else(|| {
            Arc::new(|_| {
                Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, "image/png")
                    .body(Body::from(vec![0x89u8, 0x50, 0x4e, 0x47]))
                    .unwrap()
            })
        });

        let app = Router::new()
            .route(
                "/api/measure",
                get(move |Query(params): Query<HashMap<String, String>>| {
                    let reqs = Arc::clone(&req_m);
                    let handler = Arc::clone(&measure);
                    async move {
                        let qs = format_query(&params);
                        reqs.lock().unwrap().push(format!("/api/measure{qs}"));
                        axum::Json(handler(&params)).into_response()
                    }
                }),
            )
            .route(
                "/api/screenshot",
                get(move |Query(params): Query<HashMap<String, String>>| {
                    let reqs = Arc::clone(&req_s);
                    let handler = Arc::clone(&screenshot_fn);
                    async move {
                        let qs = format_query(&params);
                        reqs.lock().unwrap().push(format!("/api/screenshot{qs}"));
                        handler(&params)
                    }
                }),
            );

        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))
            .await
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let instance = ServerInstance::new(
            std::process::id(),
            deck_root.to_string_lossy().into_owned(),
            port,
            true,
            Some(ServerInstance::current_build()),
            None,
        );
        registry.register(&instance).unwrap();

        let (tx, rx) = oneshot::channel::<()>();
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async {
                    let _ = rx.await;
                })
                .await;
        });

        Self {
            registry: registry.clone(),
            instance,
            requests,
            shutdown: Some(tx),
            task: Some(task),
        }
    }

    fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }

    async fn stop(mut self) {
        self.registry.unregister(&self.instance);
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
        if let Some(task) = self.task.take() {
            let _ = task.await;
        }
    }
}

impl Drop for StubServer {
    fn drop(&mut self) {
        self.registry.unregister(&self.instance);
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
    }
}

fn format_query(params: &HashMap<String, String>) -> String {
    if params.is_empty() {
        return String::new();
    }
    let mut keys: Vec<&String> = params.keys().collect();
    keys.sort();
    let pairs: Vec<String> = keys
        .into_iter()
        .map(|k| format!("{k}={}", params[k]))
        .collect();
    format!("?{}", pairs.join("&"))
}

fn clean_measurement() -> Measurement {
    Measurement::empty()
}

fn git_init_and_commit(dir: &Path) {
    for args in [
        vec!["init"],
        vec!["config", "user.email", "test@example.com"],
        vec!["config", "user.name", "Test"],
        vec!["add", "."],
        vec!["commit", "-m", "initial"],
    ] {
        let out = Command::new("git")
            .args(&args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[tokio::test]
async fn check_reports_a_load_error_without_starting_a_server() {
    let deck = DeckFixture::new();
    let root = deck.folder.path_to("deck");
    deck.write(
        "deck/presentation.yaml",
        "name: Broken\ntheme: ../missing\nslides: [one]",
    );
    let registry = InstanceRegistry::new(deck.folder.path_to("servers"));
    let mut text = Vec::new();
    let mut json_buf = Vec::new();

    let text_opts = CommandLineOptions::parse(&[
        root.to_string_lossy().as_ref(),
        "--check",
    ])
    .unwrap();
    let json_opts = CommandLineOptions::parse(&[
        root.to_string_lossy().as_ref(),
        "--check",
        "--json",
    ])
    .unwrap();

    let text_code = BrowserCommands::run_async(&root, &text_opts, &registry, &mut text)
        .await
        .unwrap();
    let json_code = BrowserCommands::run_async(&root, &json_opts, &registry, &mut json_buf)
        .await
        .unwrap();

    assert_eq!(text_code, 1);
    assert!(String::from_utf8_lossy(&text).contains("error"));
    assert_eq!(json_code, 1);
    let parsed: serde_json::Value = serde_json::from_slice(&json_buf).unwrap();
    assert_eq!(parsed["errors"], 1);
    assert_eq!(parsed["findings"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn check_exits_zero_when_clean_and_one_on_measured_errors_and_filters_by_slides() {
    let deck = DeckFixture::new();
    let root = deck.folder.path_to("deck");
    let registry = InstanceRegistry::new(deck.folder.path_to("servers"));
    let overflow = Measurement {
        fonts: vec![FontMeasure {
            family: "MissingFont".to_string(),
            available: false,
        }],
        boxes: vec![BoxMeasure::new(
            "two",
            "title",
            "slide",
            "none",
            1,
            vec![1],
            12.0,
            None,
            None,
        )],
        charts: Some(Vec::new()),
        pictures: Some(Vec::new()),
        contrasts: Some(Vec::new()),
    };
    let fail = Arc::new(Mutex::new(false));
    let fail_clone = Arc::clone(&fail);
    let stub = StubServer::start(
        &root,
        &registry,
        Arc::new(move |_| {
            if *fail_clone.lock().unwrap() {
                overflow.clone()
            } else {
                clean_measurement()
            }
        }),
        None,
    )
    .await;

    let mut clean = Vec::new();
    let mut errored = Vec::new();
    let mut filtered = Vec::new();

    let clean_code = BrowserCommands::run_async(
        &root,
        &CommandLineOptions::parse(&[root.to_string_lossy().as_ref(), "--check"]).unwrap(),
        &registry,
        &mut clean,
    )
    .await
    .unwrap();

    *fail.lock().unwrap() = true;
    let error_code = BrowserCommands::run_async(
        &root,
        &CommandLineOptions::parse(&[root.to_string_lossy().as_ref(), "--check"]).unwrap(),
        &registry,
        &mut errored,
    )
    .await
    .unwrap();

    let filtered_code = BrowserCommands::run_async(
        &root,
        &CommandLineOptions::parse(&[
            root.to_string_lossy().as_ref(),
            "--check",
            "--slides",
            "one",
        ])
        .unwrap(),
        &registry,
        &mut filtered,
    )
    .await
    .unwrap();

    stub.stop().await;

    assert_eq!(clean_code, 0);
    assert!(String::from_utf8_lossy(&clean).contains("no findings"));
    assert_eq!(error_code, 1);
    let errored_str = String::from_utf8_lossy(&errored);
    assert!(errored_str.contains("runs past its frame by 12pt"), "{errored_str}");
    assert!(errored_str.contains("MissingFont"), "{errored_str}");
    assert_eq!(filtered_code, 0);
    let filtered_str = String::from_utf8_lossy(&filtered);
    assert!(filtered_str.contains("no findings"), "{filtered_str}");
    assert!(!filtered_str.contains("MissingFont"), "{filtered_str}");
}

#[tokio::test]
async fn check_on_named_slides_still_fails_on_an_error_on_no_slide() {
    let deck = DeckFixture::new();
    let root = deck.folder.path_to("deck");
    deck.write("deck/slides/three.yaml", "layout: content");
    deck.write(
        "deck/picks.yaml",
        "- id: p4kx\n  variants:\n    - { slide: three, intent: It }",
    );
    let registry = InstanceRegistry::new(deck.folder.path_to("servers"));
    let stub = StubServer::start(&root, &registry, Arc::new(|_| clean_measurement()), None).await;
    let mut output = Vec::new();

    let code = BrowserCommands::run_async(
        &root,
        &CommandLineOptions::parse(&[
            root.to_string_lossy().as_ref(),
            "--check",
            "--slides",
            "one",
        ])
        .unwrap(),
        &registry,
        &mut output,
    )
    .await
    .unwrap();

    stub.stop().await;

    assert_eq!(code, 1);
    assert!(String::from_utf8_lossy(&output).contains("pick p4kx offers only three"));
}

#[tokio::test]
async fn screenshot_writes_the_png_and_prints_only_its_path() {
    let deck = DeckFixture::new();
    let root = deck.folder.path_to("deck");
    let registry = InstanceRegistry::new(deck.folder.path_to("servers"));
    let fake_png = vec![0x89u8, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
    let png_for_stub = fake_png.clone();
    let stub = StubServer::start(
        &root,
        &registry,
        Arc::new(|_| clean_measurement()),
        Some(Arc::new(move |_| {
            Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, "image/png")
                .body(Body::from(png_for_stub.clone()))
                .unwrap()
        })),
    )
    .await;

    let slide_out = deck.folder.path_to("out/one.png");
    let theme_out = deck.folder.path_to("out/theme.png");
    let mut slide_output = Vec::new();
    let mut theme_output = Vec::new();

    let slide_code = BrowserCommands::run_async(
        &root,
        &CommandLineOptions::parse(&[
            root.to_string_lossy().as_ref(),
            "--screenshot",
            "one",
            "--output",
            slide_out.to_string_lossy().as_ref(),
        ])
        .unwrap(),
        &registry,
        &mut slide_output,
    )
    .await
    .unwrap();

    let theme_code = BrowserCommands::run_async(
        &root,
        &CommandLineOptions::parse(&[
            root.to_string_lossy().as_ref(),
            "--screenshot",
            "theme",
            "--output",
            theme_out.to_string_lossy().as_ref(),
        ])
        .unwrap(),
        &registry,
        &mut theme_output,
    )
    .await
    .unwrap();

    let measure_count = stub
        .requests()
        .iter()
        .filter(|r| r.starts_with("/api/measure"))
        .count();
    stub.stop().await;

    assert_eq!(slide_code, 0);
    assert_eq!(fs::read(&slide_out).unwrap(), fake_png);
    assert_eq!(
        String::from_utf8_lossy(&slide_output).trim(),
        slide_out.to_string_lossy()
    );
    assert_eq!(theme_code, 0);
    assert_eq!(fs::read(&theme_out).unwrap(), fake_png);
    assert_eq!(
        String::from_utf8_lossy(&theme_output).trim(),
        theme_out.to_string_lossy()
    );
    assert_eq!(measure_count, 0);
}

#[tokio::test]
async fn screenshot_rejects_a_revision_range_and_surfaces_server_errors() {
    let deck = DeckFixture::new();
    let root = deck.folder.path_to("deck");
    let registry = InstanceRegistry::new(deck.folder.path_to("servers"));
    let stub = StubServer::start(
        &root,
        &registry,
        Arc::new(|_| clean_measurement()),
        Some(Arc::new(|_| {
            Response::builder()
                .status(StatusCode::NOT_FOUND)
                .header(header::CONTENT_TYPE, "application/problem+json")
                .body(Body::from(r#"{"detail":"slide missing","status":404}"#))
                .unwrap()
        })),
    )
    .await;

    let range_err = BrowserCommands::run_async(
        &root,
        &CommandLineOptions::parse(&[
            root.to_string_lossy().as_ref(),
            "--screenshot",
            "one",
            "--diff",
            "HEAD~1..HEAD",
        ])
        .unwrap(),
        &registry,
        &mut Vec::new(),
    )
    .await
    .unwrap_err();
    assert!(range_err.contains("one revision rather than two"), "{range_err}");

    let server_err = BrowserCommands::run_async(
        &root,
        &CommandLineOptions::parse(&[
            root.to_string_lossy().as_ref(),
            "--screenshot",
            "one",
            "--output",
            deck.folder.path_to("x.png").to_string_lossy().as_ref(),
        ])
        .unwrap(),
        &registry,
        &mut Vec::new(),
    )
    .await
    .unwrap_err();
    assert!(server_err.contains("slide missing"), "{server_err}");

    stub.stop().await;
}

#[tokio::test]
async fn check_diff_reports_only_introduced_findings_and_counts_cleared_ones() {
    let deck = DeckFixture::new();
    let root = deck.folder.path_to("deck");
    git_init_and_commit(&deck.folder.root);
    let registry = InstanceRegistry::new(deck.folder.path_to("servers"));
    let before_overflow = Measurement {
        fonts: Vec::new(),
        boxes: vec![BoxMeasure::new(
            "one",
            "title",
            "slide",
            "none",
            1,
            vec![1],
            10.0,
            None,
            None,
        )],
        charts: Some(Vec::new()),
        pictures: Some(Vec::new()),
        contrasts: Some(Vec::new()),
    };
    let after_overflow = Measurement {
        fonts: Vec::new(),
        boxes: vec![BoxMeasure::new(
            "two",
            "title",
            "slide",
            "none",
            1,
            vec![1],
            10.0,
            None,
            None,
        )],
        charts: Some(Vec::new()),
        pictures: Some(Vec::new()),
        contrasts: Some(Vec::new()),
    };
    let stub = StubServer::start(
        &root,
        &registry,
        Arc::new(move |params| {
            if params.contains_key("base") {
                before_overflow.clone()
            } else {
                after_overflow.clone()
            }
        }),
        None,
    )
    .await;
    let mut output = Vec::new();

    let code = BrowserCommands::run_async(
        &root,
        &CommandLineOptions::parse(&[
            root.to_string_lossy().as_ref(),
            "--check",
            "--diff",
            "HEAD",
            "--json",
        ])
        .unwrap(),
        &registry,
        &mut output,
    )
    .await
    .unwrap();

    stub.stop().await;

    assert_eq!(code, 1);
    let parsed: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(parsed["errors"], 1);
    assert_eq!(parsed["findings"].as_array().unwrap().len(), 1);
    assert_eq!(parsed["findings"][0]["slide"], "two");
    assert_eq!(parsed["gone"].as_array().unwrap().len(), 1);
    assert_eq!(parsed["gone"][0]["slide"], "one");
}
