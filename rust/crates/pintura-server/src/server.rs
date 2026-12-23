use std::convert::Infallible;
use std::env;
use std::fs;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener as StdTcpListener};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex, OnceLock};
use std::time::Duration;

use axum::body::Body;
use axum::extract::{Path as AxumPath, Query, RawQuery, Request, State};
use axum::http::{HeaderMap, Method, StatusCode, Uri, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use bytes::Bytes;
use chrono::Local;
use futures_util::stream;
use indexmap::IndexMap;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use pintura_browser::HeadlessBrowser;
use pintura_edit::{
    Checks, CommentChange, CommentEditor, FileTransaction, Finding, FontSetting, PageEdits,
    PatchError, Patcher, PickChange, PickEditor, SaveBox, SaveRequest, Saves, SlideMove, ValueEdit,
    files_gate,
};
use pintura_export::tools::hex;
use pintura_export::{ExportOptions, Exporter, HtmlExport, HtmlOptions, SvgRequest, ToolHosts};
use pintura_loader::{LibretaPage, LibretaReader};
use pintura_model::files::lexical_normalize;
use pintura_model::{
    MarkupContext, Presentation, Revisions, Temporary, Theme, TracePayload, full_path, is_slide_stem, is_svg,
    json, svg_paint, within,
};
use pintura_scene::inspect;
use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio_stream::wrappers::WatchStream;

use crate::comparison::{Comparison, RevertRequest, SaveCache, slide_file};
use crate::instances::{InstanceRegistry, ServerInstance, ViewerGuard, Viewers};
use crate::store::PresentationStore;

const UNRESERVED: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportProgressPayload {
    pub stage: Option<String>,
    pub fraction: Option<f64>,
}

#[derive(Default)]
pub struct ExportProgress {
    pub gate: tokio::sync::Mutex<()>,
    stage: StdMutex<Option<String>>,
    fraction: StdMutex<Option<f64>>,
}

impl ExportProgress {
    pub fn set_stage(&self, stage: Option<String>) {
        *self.stage.lock().unwrap_or_else(|e| e.into_inner()) = stage;
    }

    pub fn set_fraction(&self, fraction: Option<f64>) {
        *self.fraction.lock().unwrap_or_else(|e| e.into_inner()) = fraction;
    }

    pub fn snapshot(&self) -> ExportProgressPayload {
        ExportProgressPayload {
            stage: self.stage.lock().unwrap_or_else(|e| e.into_inner()).clone(),
            fraction: *self.fraction.lock().unwrap_or_else(|e| e.into_inner()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditRequest {
    #[serde(default)]
    pub slide: Option<String>,
    pub edits: Vec<ValueEdit>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ErrorPayload<'a> {
    error: &'a str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SlideErrorPayload<'a> {
    error: &'a str,
    slide: &'a str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WritePayload<T> {
    version: i64,
    undo: T,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LibretaPageOut<'a> {
    url: &'a str,
    pages: i32,
}

impl<'a> From<&'a LibretaPage> for LibretaPageOut<'a> {
    fn from(page: &'a LibretaPage) -> Self {
        Self {
            url: &page.url,
            pages: page.pages,
        }
    }
}

#[derive(Clone)]
pub struct ServerState {
    pub store: Arc<PresentationStore>,
    pub comparison: Arc<Comparison>,
    pub save_cache: Arc<SaveCache>,
    pub viewers: Option<Arc<Viewers>>,
    pub shutdown_rx: watch::Receiver<bool>,
    pub headless: Arc<HeadlessBrowser>,
    pub progress: Arc<ExportProgress>,
}

impl ServerState {
    pub fn new(
        store: Arc<PresentationStore>,
        viewers: Option<Arc<Viewers>>,
        shutdown_rx: watch::Receiver<bool>,
    ) -> Self {
        let store_for_assets = Arc::clone(&store);
        let headless = Arc::new(HeadlessBrowser::with_url_fn(
            || "http://127.0.0.1:0".to_string(),
            Some(Box::new(move || store_for_assets.asset_version())),
        ));
        Self::with_headless(store, viewers, shutdown_rx, headless)
    }

    pub fn with_headless(
        store: Arc<PresentationStore>,
        viewers: Option<Arc<Viewers>>,
        shutdown_rx: watch::Receiver<bool>,
        headless: Arc<HeadlessBrowser>,
    ) -> Self {
        let comparison = Arc::new(Comparison::new(Arc::clone(&store)));
        let save_cache = Arc::new(SaveCache::new(Arc::clone(&store)));
        Self {
            store,
            comparison,
            save_cache,
            viewers,
            shutdown_rx,
            headless,
            progress: Arc::new(ExportProgress::default()),
        }
    }
}

pub struct PreviewServer {
    port: u16,
    store: Arc<PresentationStore>,
    viewers: Option<Arc<Viewers>>,
    headless: Arc<HeadlessBrowser>,
    shutdown_tx: watch::Sender<bool>,
    done_rx: watch::Receiver<bool>,
    task: Option<JoinHandle<()>>,
}

impl PreviewServer {
    pub async fn start(
        store: Arc<PresentationStore>,
        viewers: Option<Arc<Viewers>>,
        port: u16,
    ) -> io::Result<Self> {
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        Self::start_with_shutdown(store, viewers, port, shutdown_tx, shutdown_rx).await
    }

    pub async fn start_with_shutdown(
        store: Arc<PresentationStore>,
        viewers: Option<Arc<Viewers>>,
        port: u16,
        shutdown_tx: watch::Sender<bool>,
        shutdown_rx: watch::Receiver<bool>,
    ) -> io::Result<Self> {
        let (v4_listener, v6_listener, bound_port) = bind_loopback_listeners(port).await?;
        let store_for_assets = Arc::clone(&store);
        let headless = Arc::new(HeadlessBrowser::with_url_fn(
            move || format!("http://127.0.0.1:{bound_port}"),
            Some(Box::new(move || store_for_assets.asset_version())),
        ));
        let state = ServerState::with_headless(
            Arc::clone(&store),
            viewers.clone(),
            shutdown_rx.clone(),
            Arc::clone(&headless),
        );
        let router = Self::create_router(state);

        let headless_for_task = Arc::clone(&headless);
        let (done_tx, done_rx) = watch::channel(false);
        let task = tokio::spawn(async move {
            let mut shut_v4 = shutdown_rx.clone();
            let v4_fut = axum::serve(v4_listener, router.clone()).with_graceful_shutdown(
                async move {
                    let _ = shut_v4.wait_for(|&stop| stop).await;
                },
            );
            if let Some(v6) = v6_listener {
                let mut shut_v6 = shutdown_rx;
                let v6_fut = axum::serve(v6, router).with_graceful_shutdown(async move {
                    let _ = shut_v6.wait_for(|&stop| stop).await;
                });
                let _ = tokio::join!(v4_fut, v6_fut);
            } else {
                let _ = v4_fut.await;
            }
            headless_for_task.dispose().await;
            let _ = done_tx.send(true);
        });

        Ok(Self {
            port: bound_port,
            store,
            viewers,
            headless,
            shutdown_tx,
            done_rx,
            task: Some(task),
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn url(&self) -> String {
        format!("http://localhost:{}", self.port)
    }

    pub fn store(&self) -> &Arc<PresentationStore> {
        &self.store
    }

    pub fn viewers(&self) -> Option<&Arc<Viewers>> {
        self.viewers.as_ref()
    }

    pub fn headless(&self) -> &Arc<HeadlessBrowser> {
        &self.headless
    }

    pub fn shutdown_sender(&self) -> watch::Sender<bool> {
        self.shutdown_tx.clone()
    }

    pub fn shutdown(&self) {
        let _ = self.shutdown_tx.send(true);
    }

    pub async fn wait(&self) {
        let mut rx = self.done_rx.clone();
        let _ = rx.wait_for(|&done| done).await;
    }

    pub async fn stop(mut self) {
        self.shutdown();
        if let Some(task) = self.task.take() {
            let _ = task.await;
        }
        self.headless.dispose().await;
    }

    fn base_router() -> Router<ServerState> {
        Router::new()
            .route("/api/presentation", get(get_presentation))
            .route("/api/theme", get(get_theme))
            .route("/api/element", get(get_element))
            .route("/api/media", get(get_media))
            .route("/api/versions", get(get_versions))
            .route("/api/compare", get(get_compare))
            .route("/api/revision", get(get_revision))
            .route("/api/history", get(get_history))
            .route("/api/save", get(get_save).post(post_save))
            .route("/api/save/draft", get(get_save_draft))
            .route("/api/edit", post(post_edit))
            .route("/api/move", post(post_move))
            .route("/api/comments", post(post_comments))
            .route("/api/picks", post(post_picks))
            .route("/api/revert", post(post_revert))
            .route("/api/trace", post(post_trace))
            .route("/api/screenshot", get(get_screenshot))
            .route("/api/measure", get(get_measure))
            .route("/api/findings", get(get_findings))
            .route("/api/export/progress", get(get_export_progress))
            .route("/api/export/{format}", post(post_export))
            .route("/api/events", get(get_events))
            .fallback(static_or_not_found)
    }

    pub fn create_router(state: ServerState) -> Router {
        Self::base_router()
            .layer(middleware::from_fn_with_state(
                state.clone(),
                ready_gate_middleware,
            ))
            .layer(middleware::from_fn(from_this_machine_middleware))
            .with_state(state)
    }

    pub(crate) fn create_headless_router(
        state: ServerState,
        viewers: Arc<Viewers>,
        registry: InstanceRegistry,
        instance: ServerInstance,
    ) -> Router {
        let retire_viewers = Arc::clone(&viewers);
        let touch_viewers = Arc::clone(&viewers);
        Self::base_router()
            .route(
                "/api/retire",
                post(move || {
                    let registry = registry.clone();
                    let instance = instance.clone();
                    let viewers = Arc::clone(&retire_viewers);
                    async move {
                        registry.unregister(&instance);
                        viewers.retire();
                        StatusCode::OK
                    }
                }),
            )
            .layer(middleware::from_fn_with_state(
                state.clone(),
                ready_gate_middleware,
            ))
            .layer(middleware::from_fn(from_this_machine_middleware))
            .with_state(state)
            .layer(middleware::from_fn(move |req: Request, next: Next| {
                let viewers = Arc::clone(&touch_viewers);
                async move {
                    let _guard = viewers.connect();
                    next.run(req).await
                }
            }))
    }

    pub fn download_stem(title: &str, folder: &str) -> String {
        static NON_WORD: OnceLock<Regex> = OnceLock::new();
        let re = NON_WORD.get_or_init(|| Regex::new(r"[^\p{L}\p{N}]+").expect("valid regex"));
        let stripped = title.replace(['\'', '’'], "");
        let parts: Vec<&str> = re
            .split(&stripped)
            .filter(|word| !word.is_empty())
            .collect();
        if parts.is_empty() {
            folder.to_string()
        } else {
            parts.join("-")
        }
    }

    /// Serves `wwwroot` from a published copy beside the executable, or from the workspace's
    /// `src/Pintura/wwwroot` so page edits need no rebuild.
    pub fn interface_folder() -> PathBuf {
        if let Ok(exe) = env::current_exe() {
            let exe_wwwroot = exe.parent().map(|p| p.join("wwwroot"));
            if let Some(dir) = exe_wwwroot {
                if dir.join("index.html").is_file() {
                    return lexical_normalize(&dir);
                }
            }
            for ancestor in exe.ancestors() {
                let candidate = ancestor.join("src/Pintura/wwwroot");
                if candidate.join("index.html").is_file() {
                    return lexical_normalize(&candidate);
                }
            }
        }
        if let Ok(cwd) = env::current_dir() {
            for ancestor in cwd.ancestors() {
                let candidate = ancestor.join("src/Pintura/wwwroot");
                if candidate.join("index.html").is_file() {
                    return lexical_normalize(&candidate);
                }
            }
        }
        lexical_normalize(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../src/Pintura/wwwroot"),
        )
    }

    /// An explicit port fails if taken; a default steps upward. Releasing the probe before binding
    /// is a race, acceptable for one local user.
    pub fn choose_port(requested: u16, specified: bool) -> io::Result<u16> {
        let start = requested.max(1);
        for candidate in start..=u16::MAX {
            match StdTcpListener::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), candidate))
            {
                Ok(v4) => {
                    match StdTcpListener::bind(SocketAddr::new(
                        IpAddr::V6(Ipv6Addr::LOCALHOST),
                        candidate,
                    )) {
                        Ok(v6) => {
                            drop(v6);
                            drop(v4);
                            return Ok(candidate);
                        }
                        Err(err) if is_ipv6_unavailable(&err) => {
                            drop(v4);
                            return Ok(candidate);
                        }
                        Err(err)
                            if matches!(
                                err.kind(),
                                io::ErrorKind::AddrInUse | io::ErrorKind::PermissionDenied
                            ) =>
                        {
                            drop(v4);
                            if specified {
                                return Err(io::Error::new(
                                    io::ErrorKind::AddrInUse,
                                    format!(
                                        "port {candidate} is already in use; another instance may be running."
                                    ),
                                ));
                            }
                        }
                        Err(err) => {
                            drop(v4);
                            if specified {
                                return Err(err);
                            }
                        }
                    }
                }
                Err(err)
                    if matches!(
                        err.kind(),
                        io::ErrorKind::AddrInUse | io::ErrorKind::PermissionDenied
                    ) =>
                {
                    if specified {
                        return Err(io::Error::new(
                            io::ErrorKind::AddrInUse,
                            format!(
                                "port {candidate} is already in use; another instance may be running."
                            ),
                        ));
                    }
                }
                Err(err) => {
                    if specified {
                        return Err(err);
                    }
                }
            }
        }
        Err(io::Error::new(
            io::ErrorKind::AddrInUse,
            format!("no free port at or above {requested}."),
        ))
    }

    /// A port the system has free on the IPv4 loopback, for a server nobody visits by address.
    pub fn free_port() -> io::Result<u16> {
        let listener = StdTcpListener::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0))?;
        Ok(listener.local_addr()?.port())
    }

    /// Whether a request names this machine as its host and, if it asks the API for anything or
    /// changes anything, comes from no other site.
    pub fn from_this_machine(method: &Method, uri: &Uri, headers: &HeaderMap) -> bool {
        let Some(raw_host) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) else {
            return false;
        };
        let Some(host) = extract_host_header(raw_host) else {
            return false;
        };
        if !is_loopback(host) {
            return false;
        }
        let reads = *method == Method::GET || *method == Method::HEAD;
        let path = uri.path();
        let is_api = path == "/api" || path.starts_with("/api/");
        if let Some(sfs) = headers.get("sec-fetch-site").and_then(|v| v.to_str().ok()) {
            let sfs_trimmed = sfs.trim();
            if (sfs_trimmed.eq_ignore_ascii_case("cross-site")
                || sfs_trimmed.eq_ignore_ascii_case("same-site"))
                && (!reads || is_api)
            {
                return false;
            }
        }
        if reads {
            return true;
        }
        match headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
            None => true,
            Some("") => true,
            Some(origin) => origin
                .parse::<Uri>()
                .ok()
                .and_then(|u| u.host().map(is_loopback))
                .unwrap_or(false),
        }
    }

    pub fn slide_file(presentation: &Presentation, slide: &str) -> PathBuf {
        slide_file(presentation, slide)
    }
}

async fn bind_loopback_listeners(
    port: u16,
) -> io::Result<(TcpListener, Option<TcpListener>, u16)> {
    let attempts = if port == 0 { 8 } else { 1 };
    let mut last_err: Option<io::Error> = None;
    for _ in 0..attempts {
        let v4 = TcpListener::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)).await?;
        let bound_port = v4.local_addr()?.port();
        match TcpListener::bind(SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), bound_port)).await
        {
            Ok(v6) => return Ok((v4, Some(v6), bound_port)),
            Err(err) if is_ipv6_unavailable(&err) => return Ok((v4, None, bound_port)),
            Err(err) => {
                last_err = Some(err);
                if port != 0 {
                    return Err(last_err.unwrap());
                }
            }
        }
    }
    Err(last_err.unwrap_or_else(|| io::Error::new(io::ErrorKind::AddrInUse, "failed to bind")))
}

fn is_ipv6_unavailable(err: &io::Error) -> bool {
    if err.kind() == io::ErrorKind::AddrNotAvailable {
        return true;
    }
    #[cfg(unix)]
    if matches!(
        err.raw_os_error(),
        Some(libc::EADDRNOTAVAIL | libc::EAFNOSUPPORT | libc::ENETUNREACH)
    ) {
        return true;
    }
    #[cfg(windows)]
    if matches!(err.raw_os_error(), Some(10047 | 10049)) {
        return true;
    }
    false
}

fn extract_host_header(raw: &str) -> Option<&str> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(after_open) = s.strip_prefix('[') {
        let close = after_open.find(']')?;
        let host = &after_open[..close];
        let rest = &after_open[close + 1..];
        if rest.is_empty()
            || (rest.starts_with(':') && rest[1..].bytes().all(|b| b.is_ascii_digit()))
        {
            return Some(host);
        }
        return None;
    }
    let first_colon = s.find(':');
    let last_colon = s.rfind(':');
    match (first_colon, last_colon) {
        (None, _) => Some(s),
        (Some(a), Some(b)) if a == b => {
            let port_part = &s[a + 1..];
            if port_part.is_empty() || port_part.bytes().all(|c| c.is_ascii_digit()) {
                Some(&s[..a])
            } else {
                None
            }
        }
        _ => Some(s),
    }
}

fn is_loopback(host: &str) -> bool {
    let trimmed = host.trim_matches(|c| c == '[' || c == ']');
    trimmed.eq_ignore_ascii_case("localhost") || trimmed == "127.0.0.1" || trimmed == "::1"
}

async fn from_this_machine_middleware(request: Request, next: Next) -> Response {
    if !PreviewServer::from_this_machine(request.method(), request.uri(), request.headers()) {
        return StatusCode::FORBIDDEN.into_response();
    }
    next.run(request).await
}

async fn ready_gate_middleware(
    State(state): State<ServerState>,
    request: Request,
    next: Next,
) -> Response {
    let path = request.uri().path();
    let is_api = path == "/api" || path.starts_with("/api/");
    if is_api && path != "/api/events" {
        state.store.ready().await;
    }
    next.run(request).await
}

fn json_ok<T: Serialize>(value: &T) -> Response {
    match json::to_string(value) {
        Ok(body) => json_raw(StatusCode::OK, body),
        Err(err) => refused(
            StatusCode::INTERNAL_SERVER_ERROR,
            &format!("serialization failed: {err}"),
        ),
    }
}

fn json_raw(status: StatusCode, body: String) -> Response {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/json; charset=utf-8")
        .body(Body::from(body))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

fn refused(status: StatusCode, message: &str) -> Response {
    let body = json::to_string(&ErrorPayload { error: message })
        .unwrap_or_else(|_| "{\"error\":\"error\"}".to_string());
    json_raw(status, body)
}

async fn static_or_not_found(State(state): State<ServerState>, request: Request) -> Response {
    let path = request.uri().path();
    if path == "/api" || path.starts_with("/api/") {
        return StatusCode::NOT_FOUND.into_response();
    }
    let method = request.method().clone();
    if method != Method::GET && method != Method::HEAD {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let Ok(decoded) = percent_decode_str(path).decode_utf8() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if decoded.contains('\0') || decoded.contains('\\') {
        return StatusCode::NOT_FOUND.into_response();
    }
    let rel = decoded.trim_start_matches('/');
    let rel = if rel.is_empty() { "index.html" } else { rel };
    if rel.split('/').any(|seg| seg == "..") {
        return StatusCode::NOT_FOUND.into_response();
    }

    let assets_root = state.store.assets();
    let candidate = assets_root.join(rel);
    if !within(&full_path(&candidate), &full_path(assets_root)) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Ok(meta) = tokio::fs::metadata(&candidate).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !meta.is_file() {
        return StatusCode::NOT_FOUND.into_response();
    }
    if let (Ok(canon_file), Ok(canon_root)) =
        (fs::canonicalize(&candidate), fs::canonicalize(assets_root))
    {
        if !within(&canon_file, &canon_root) {
            return StatusCode::NOT_FOUND.into_response();
        }
    }

    let mime = static_mime(&candidate);
    if method == Method::HEAD {
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, mime)
            .header(header::CACHE_CONTROL, "no-cache")
            .header(header::CONTENT_LENGTH, meta.len())
            .body(Body::empty())
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
    }

    match tokio::fs::read(&candidate).await {
        Ok(bytes) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, mime)
            .header(header::CACHE_CONTROL, "no-cache")
            .body(Body::from(Bytes::from(bytes)))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

fn static_mime(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("html") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        Some("ttf") => "font/ttf",
        Some("otf") => "font/otf",
        Some("ico") => "image/x-icon",
        _ => "application/octet-stream",
    }
}

async fn get_presentation(State(state): State<ServerState>) -> Response {
    json_raw(StatusCode::OK, state.store.deck_json())
}

async fn get_theme(State(state): State<ServerState>) -> Response {
    match state.store.theme() {
        Some(theme) => json_ok(&theme),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

#[derive(Deserialize)]
struct ElementQuery {
    slide: Option<String>,
    layout: Option<String>,
    index: isize,
}

async fn get_element(
    State(state): State<ServerState>,
    Query(query): Query<ElementQuery>,
) -> Response {
    if query.index < 0 {
        return StatusCode::NOT_FOUND.into_response();
    }
    let idx = query.index as usize;
    let Some(pres) = state.store.presentation() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let detail = if let Some(layout) = query.layout.as_deref() {
        inspect::layout_detail_at(&pres, layout, idx)
    } else if let Some(slide) = query.slide.as_deref() {
        inspect::detail_at(&pres, slide, idx)
    } else {
        None
    };
    match detail {
        Some(d) => json_ok(&d),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

#[derive(Deserialize)]
struct MediaQuery {
    path: String,
    #[allow(dead_code)]
    v: Option<String>,
    fill: Option<String>,
    at: Option<String>,
}

async fn get_media(State(state): State<ServerState>, Query(query): Query<MediaQuery>) -> Response {
    let Some(content_type) = PresentationStore::served_type(&query.path) else {
        return StatusCode::NOT_FOUND.into_response();
    };

    let raw_bytes: Vec<u8> = if let Some(commit) = query.at.as_deref() {
        let Some(files) = state.comparison.media(&query.path, commit) else {
            return StatusCode::NOT_FOUND.into_response();
        };
        let path_owned = query.path.clone();
        match tokio::task::spawn_blocking(move || files.read_all_bytes(Path::new(&path_owned))).await
        {
            Ok(Ok(bytes)) => bytes,
            Ok(Err(err)) => {
                return refused(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    &format!("couldn't read media: {err}"),
                );
            }
            Err(err) => {
                return refused(StatusCode::INTERNAL_SERVER_ERROR, &err.to_string());
            }
        }
    } else {
        if state.store.try_get_media(&query.path).is_none() {
            return StatusCode::NOT_FOUND.into_response();
        }
        match tokio::fs::read(&query.path).await {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                return StatusCode::NOT_FOUND.into_response();
            }
            Err(err) => {
                return refused(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    &format!("couldn't read media: {err}"),
                );
            }
        }
    };

    let mut builder = Response::builder()
        .status(StatusCode::OK)
        .header(
            header::CONTENT_SECURITY_POLICY,
            "sandbox; default-src 'none'; style-src 'unsafe-inline'",
        )
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff");

    if let Some(fill) = query.fill.as_deref() {
        if is_svg(&query.path) {
            if !svg_paint::is_hex(fill) {
                return StatusCode::BAD_REQUEST.into_response();
            }
            let text = match std::str::from_utf8(&raw_bytes) {
                Ok(s) => s.strip_prefix('\u{FEFF}').unwrap_or(s),
                Err(_) => {
                    return refused(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "SVG file is not valid UTF-8",
                    );
                }
            };
            match svg_paint::recolor(text, fill) {
                Ok(recolored) => {
                    builder = builder.header(header::CONTENT_TYPE, content_type);
                    return builder
                        .body(Body::from(recolored))
                        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
                }
                Err(msg) => {
                    return refused(StatusCode::UNPROCESSABLE_ENTITY, &msg);
                }
            }
        }
    }

    builder
        .header(header::CONTENT_TYPE, content_type)
        .body(Body::from(Bytes::from(raw_bytes)))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

async fn get_versions(State(state): State<ServerState>) -> Response {
    let root = state.store.root().to_path_buf();
    match tokio::task::spawn_blocking(move || Revisions::versions(&root, 50)).await {
        Ok(versions) => json_ok(&versions),
        Err(err) => refused(StatusCode::INTERNAL_SERVER_ERROR, &err.to_string()),
    }
}

#[derive(Deserialize)]
struct CompareQuery {
    base: Option<String>,
    head: Option<String>,
}

async fn get_compare(
    State(state): State<ServerState>,
    Query(query): Query<CompareQuery>,
) -> Response {
    let comparison = Arc::clone(&state.comparison);
    match tokio::task::spawn_blocking(move || {
        comparison.answer(query.base.as_deref(), query.head.as_deref())
    })
    .await
    {
        Ok(Ok(json)) => json_raw(StatusCode::OK, json),
        Ok(Err(err)) => refused(err.status, &err.message),
        Err(err) => refused(StatusCode::INTERNAL_SERVER_ERROR, &err.to_string()),
    }
}

#[derive(Deserialize)]
struct RevisionQuery {
    base: String,
}

async fn get_revision(
    State(state): State<ServerState>,
    Query(query): Query<RevisionQuery>,
) -> Response {
    let comparison = Arc::clone(&state.comparison);
    match tokio::task::spawn_blocking(move || comparison.deck(&query.base)).await {
        Ok(Ok(deck)) => json_ok(&deck),
        Ok(Err(err)) => refused(err.status, &err.message),
        Err(err) => refused(StatusCode::INTERNAL_SERVER_ERROR, &err.to_string()),
    }
}

#[derive(Deserialize)]
struct HistoryQuery {
    slide: String,
    before: Option<String>,
    after: Option<String>,
}

struct AbortOnDrop(Arc<AtomicBool>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

async fn get_history(
    State(state): State<ServerState>,
    Query(query): Query<HistoryQuery>,
) -> Response {
    let aborted = Arc::new(AtomicBool::new(false));
    let _guard = AbortOnDrop(Arc::clone(&aborted));
    let comparison = Arc::clone(&state.comparison);
    match tokio::task::spawn_blocking(move || {
        comparison.step(
            query.slide,
            query.before.as_deref(),
            query.after.as_deref(),
            Some(&aborted),
        )
    })
    .await
    {
        Ok(Ok(step)) => json_ok(&step),
        Ok(Err(err)) => {
            if let Some(slide) = err.slide.as_deref() {
                let body = json::to_string(&SlideErrorPayload {
                    error: &err.message,
                    slide,
                })
                .unwrap_or_else(|_| "{\"error\":\"not found\"}".to_string());
                json_raw(err.status, body)
            } else {
                refused(err.status, &err.message)
            }
        }
        Err(err) => refused(StatusCode::INTERNAL_SERVER_ERROR, &err.to_string()),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SaveStatusPayload {
    unsaved: bool,
    next: i32,
    slides: Vec<String>,
    shared: bool,
    edited: bool,
}

async fn get_save(State(state): State<ServerState>) -> Response {
    let save_cache = Arc::clone(&state.save_cache);
    match tokio::task::spawn_blocking(move || save_cache.status()).await {
        Ok(Ok(status)) => {
            let edited = status.edited();
            json_ok(&SaveStatusPayload {
                unsaved: status.unsaved,
                next: status.next,
                slides: status.slides,
                shared: status.shared,
                edited,
            })
        }
        Ok(Err(msg)) => refused(StatusCode::CONFLICT, &msg),
        Err(err) => refused(StatusCode::INTERNAL_SERVER_ERROR, &err.to_string()),
    }
}

async fn get_save_draft(State(state): State<ServerState>, RawQuery(raw): RawQuery) -> Response {
    let files: Vec<String> = form_urlencoded::parse(raw.as_deref().unwrap_or("").as_bytes())
        .filter(|(k, _)| k == "files")
        .map(|(_, v)| v.into_owned())
        .collect();
    let store = Arc::clone(&state.store);
    let comparison = Arc::clone(&state.comparison);
    let res = tokio::task::spawn_blocking(move || {
        store.refresh();
        let only = if files.is_empty() {
            None
        } else {
            Some(files.as_slice())
        };
        if store.deck().error.is_none() {
            if let Some(presentation) = store.presentation() {
                return Saves::save_box(
                    store.root(),
                    &presentation,
                    only,
                    Some(|commit: &str| comparison.diff(commit, &presentation)),
                );
            }
        }
        Ok(SaveBox {
            message: String::new(),
            mixed: None,
            parts: Vec::new(),
        })
    })
    .await;
    match res {
        Ok(Ok(box_val)) => json_ok(&box_val),
        Ok(Err(msg)) => refused(StatusCode::CONFLICT, &msg),
        Err(err) => refused(StatusCode::INTERNAL_SERVER_ERROR, &err.to_string()),
    }
}

async fn post_save(
    State(state): State<ServerState>,
    Json(request): Json<SaveRequest>,
) -> Response {
    let store = Arc::clone(&state.store);
    let save_cache = Arc::clone(&state.save_cache);
    let res = tokio::task::spawn_blocking(move || {
        store.refresh();
        let pres = if store.deck().error.is_none() {
            store.presentation()
        } else {
            None
        };
        let saved = Saves::save(
            store.root(),
            request.message.as_deref(),
            pres.as_deref(),
            request.files.as_deref(),
        )?;
        save_cache.invalidate();
        Ok::<_, String>(saved)
    })
    .await;
    match res {
        Ok(Ok(saved)) => json_ok(&saved),
        Ok(Err(msg)) => refused(StatusCode::CONFLICT, &msg),
        Err(err) => refused(StatusCode::INTERNAL_SERVER_ERROR, &err.to_string()),
    }
}

struct SseState {
    store: Arc<PresentationStore>,
    _viewer: Option<ViewerGuard>,
    events_stream: WatchStream<(i64, i64, i64)>,
    shutdown_rx: watch::Receiver<bool>,
    seen: i64,
    seen_assets: i64,
    seen_head: i64,
    sent_initial: bool,
}

async fn get_events(State(state): State<ServerState>) -> Response {
    let viewer = state.viewers.as_ref().map(|v| v.connect());
    let seen = state.store.version();
    let seen_assets = state.store.asset_version();
    let seen_head = state.store.head_version();
    let events_stream = WatchStream::from_changes(state.store.subscribe_events());

    let sse_state = SseState {
        store: Arc::clone(&state.store),
        _viewer: viewer,
        events_stream,
        shutdown_rx: state.shutdown_rx.clone(),
        seen,
        seen_assets,
        seen_head,
        sent_initial: false,
    };

    let body_stream = stream::unfold(sse_state, |mut st| async move {
        use tokio_stream::StreamExt;
        if !st.sent_initial {
            st.sent_initial = true;
            let chunk = Bytes::from(format!("data: {}\n\n", st.seen));
            return Some((Ok::<Bytes, Infallible>(chunk), st));
        }

        loop {
            if *st.shutdown_rx.borrow() {
                return None;
            }
            let assets = st.store.asset_version();
            if assets != st.seen_assets {
                st.seen_assets = assets;
                let chunk = Bytes::from(format!("event: assets\ndata: {assets}\n\n"));
                return Some((Ok(chunk), st));
            }
            let head = st.store.head_version();
            if head != st.seen_head {
                st.seen_head = head;
                let chunk = Bytes::from(format!("event: head\ndata: {head}\n\n"));
                return Some((Ok(chunk), st));
            }
            let ver = st.store.version();
            if ver != st.seen {
                st.seen = ver;
                let chunk = Bytes::from(format!("data: {ver}\n\n"));
                return Some((Ok(chunk), st));
            }

            tokio::select! {
                _ = st.shutdown_rx.changed() => {
                    if *st.shutdown_rx.borrow() {
                        return None;
                    }
                }
                ev = st.events_stream.next() => {
                    if ev.is_none() {
                        return None;
                    }
                }
                _ = tokio::time::sleep(Duration::from_millis(200)) => {}
            }
        }
    });

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/event-stream")
        .header(header::CACHE_CONTROL, "no-cache")
        .body(Body::from_stream(body_stream))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

async fn post_edit(
    State(state): State<ServerState>,
    Json(request): Json<EditRequest>,
) -> Response {
    let store = Arc::clone(&state.store);
    tokio::task::spawn_blocking(move || edit_sync(&store, request))
        .await
        .unwrap_or_else(|err| refused(StatusCode::INTERNAL_SERVER_ERROR, &err.to_string()))
}

fn edit_sync(store: &PresentationStore, request: EditRequest) -> Response {
    with_loaded(store, |presentation| {
        if request.edits.is_empty() {
            return refused(StatusCode::BAD_REQUEST, "the edit carries no values");
        }
        let mut grouped: IndexMap<Option<String>, Vec<ValueEdit>> = IndexMap::new();
        for edit in request.edits {
            grouped.entry(edit.file.clone()).or_default().push(edit);
        }
        let mut files: Vec<(PathBuf, Option<String>, Vec<ValueEdit>)> =
            Vec::with_capacity(grouped.len());
        for (group_key, group_edits) in grouped {
            let listing = group_key.as_deref() == Some(presentation.origin.file.as_str());
            let path = if listing {
                Some(Path::new(&presentation.root).join("presentation.yaml"))
            } else if let Some(key) = group_key.as_deref() {
                theme_file(&presentation.theme, key)
            } else if let Some(slide_id) = request.slide.as_deref() {
                if presentation.find(slide_id).is_some() {
                    Some(slide_file(presentation, slide_id))
                } else {
                    None
                }
            } else {
                None
            };
            let Some(path) = path else {
                let msg = match group_key.as_deref() {
                    None => format!("no slide {}", request.slide.as_deref().unwrap_or("")),
                    Some(key) => {
                        format!("the mouse writes only the theme's theme.yaml and layouts, not {key}")
                    }
                };
                return refused(StatusCode::NOT_FOUND, &msg);
            };
            if listing && !group_edits.iter().all(renamed) {
                return refused(
                    StatusCode::BAD_REQUEST,
                    "the mouse writes only presentation.yaml's fields and section names",
                );
            }
            if !listing
                && !group_edits
                    .iter()
                    .all(|edit| writable(edit, group_key.is_some()))
            {
                let msg = if group_key.is_none() {
                    "the mouse writes frames, line ends, text, fills, outlines, styles, and alignments, adds text boxes, and deletes elements"
                } else {
                    "the mouse writes a layout's frames, areas, fills, and outlines, and deletes its elements"
                };
                return refused(StatusCode::BAD_REQUEST, msg);
            }
            if let Some(msg) = group_edits
                .iter()
                .find_map(|edit| unnamed(edit, &presentation.theme))
            {
                return refused(StatusCode::BAD_REQUEST, &msg);
            }
            let cleared: Vec<ValueEdit> = group_edits
                .into_iter()
                .map(|mut edit| {
                    edit.file = None;
                    edit
                })
                .collect();
            files.push((path, group_key, cleared));
        }
        patch_files(store, presentation, &files)
    })
}

enum WriteErr {
    Patch(PatchError),
    Io(String),
}

impl From<PatchError> for WriteErr {
    fn from(err: PatchError) -> Self {
        Self::Patch(err)
    }
}

fn with_loaded<F>(store: &PresentationStore, run: F) -> Response
where
    F: FnOnce(&Presentation) -> Response,
{
    let _gate = files_gate().lock().unwrap_or_else(|e| e.into_inner());
    let Some(presentation) = store.presentation() else {
        return refused(
            StatusCode::CONFLICT,
            "the presentation doesn't load; fix its error first",
        );
    };
    if store.deck().error.is_some() {
        return refused(
            StatusCode::CONFLICT,
            "the presentation doesn't load; fix its error first",
        );
    }
    run(&presentation)
}

fn write_tx<T, F>(store: &PresentationStore, presentation: &Presentation, apply: F) -> Response
where
    T: Serialize,
    F: FnOnce(&mut FileTransaction) -> Result<(T, Vec<PathBuf>), WriteErr>,
{
    let mut transaction = FileTransaction::new();
    let (undo, recorded) = match apply(&mut transaction) {
        Ok(res) => res,
        Err(err) => {
            transaction.restore();
            store.refresh();
            return match err {
                WriteErr::Patch(patch) => refused(
                    if patch.conflict {
                        StatusCode::CONFLICT
                    } else {
                        StatusCode::UNPROCESSABLE_ENTITY
                    },
                    &patch.message,
                ),
                WriteErr::Io(msg) => refused(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    &format!("couldn't write the file: {msg}"),
                ),
            };
        }
    };
    let pres_root = Path::new(&presentation.root);
    for path in recorded {
        if let Some(before) = transaction.before.get(&path) {
            PageEdits::wrote(pres_root, &path, before.as_deref());
        }
    }
    store.refresh();
    json_ok(&WritePayload {
        version: store.version(),
        undo,
    })
}

fn patch_files(
    store: &PresentationStore,
    presentation: &Presentation,
    files: &[(PathBuf, Option<String>, Vec<ValueEdit>)],
) -> Response {
    let context = MarkupContext::for_presentation(presentation);
    write_tx(store, presentation, |transaction| {
        let mut undo: Vec<ValueEdit> = Vec::new();
        for (path, name, edits) in files {
            let back = Patcher::apply_to_file(path, edits, &context, Some(transaction))?;
            let mapped = back.into_iter().map(|mut edit| {
                edit.file = name.clone();
                edit
            });
            undo.splice(0..0, mapped);
        }
        let recorded: Vec<PathBuf> = transaction.before.keys().cloned().collect();
        Ok((undo, recorded))
    })
}

fn theme_file(theme: &Theme, file: &str) -> Option<PathBuf> {
    if file == format!("{}/theme.yaml", theme.display) {
        return Some(Path::new(&theme.root).join("theme.yaml"));
    }
    theme
        .layouts
        .keys()
        .find(|id| file == format!("{}/layouts/{id}.yaml", theme.display))
        .map(|layout| {
            Path::new(&theme.root)
                .join("layouts")
                .join(format!("{layout}.yaml"))
        })
}

async fn post_move(
    State(state): State<ServerState>,
    Json(slide_move): Json<SlideMove>,
) -> Response {
    let store = Arc::clone(&state.store);
    let save_cache = Arc::clone(&state.save_cache);
    tokio::task::spawn_blocking(move || move_sync(&store, slide_move, &save_cache))
        .await
        .unwrap_or_else(|err| refused(StatusCode::INTERNAL_SERVER_ERROR, &err.to_string()))
}

fn move_sync(
    store: &PresentationStore,
    slide_move: SlideMove,
    save_cache: &SaveCache,
) -> Response {
    with_loaded(store, |presentation| {
        if !is_slide_stem(&slide_move.slide) {
            return refused(
                StatusCode::BAD_REQUEST,
                &format!("{} isn't a slide's file stem", slide_move.slide),
            );
        }
        if let Some(pick) = slide_move.pick.as_deref() {
            if slide_move.delete || slide_move.restore.is_some() {
                return refused(
                    StatusCode::BAD_REQUEST,
                    &format!(
                        "pick {pick} waits on you to keep one of its variants, or none, rather than deleting it"
                    ),
                );
            }
        }
        let list = Path::new(&presentation.root).join("presentation.yaml");
        let file = slide_file(presentation, &slide_move.slide);
        let author = CommentEditor::author(Path::new(&presentation.root));
        let now = Local::now().naive_local();
        let snap = save_cache.snapshot();

        write_tx(store, presentation, |transaction| {
            let undo: Option<SlideMove>;
            if slide_move.delete {
                let slide_before = transaction
                    .read(&file)
                    .map_err(|e| WriteErr::Io(e.to_string()))?
                    .ok_or_else(|| {
                        WriteErr::Io(format!("Could not find file '{}'.", file.display()))
                    })?;
                let comments = CommentEditor::remove_slide(
                    presentation,
                    &slide_move.slide,
                    &author,
                    now,
                    snap.as_ref(),
                    Some(transaction),
                )?;
                let mut back = Patcher::move_in_file(&list, &slide_move, Some(transaction))?
                    .expect("move_in_file returns undo");
                back.restore = Some(slide_before);
                back.comments = if comments.is_empty() {
                    None
                } else {
                    Some(comments)
                };
                undo = Some(back);
                transaction.write(&file, None, "the move")?;
            } else if let Some(text) = slide_move.restore.as_deref() {
                if file.exists() {
                    return Err(PatchError::conflict(format!(
                        "slides/{}.yaml exists again, so restoring it was dropped",
                        slide_move.slide
                    ))
                    .into());
                }
                transaction.write(&file, Some(text), "the move")?;
                undo = Patcher::move_in_file(&list, &slide_move, Some(transaction))?;
                if let Some(comments) = &slide_move.comments {
                    if !comments.is_empty() {
                        store.refresh();
                        let refreshed = store.presentation().ok_or_else(|| {
                            PatchError::conflict(
                                "the presentation doesn't load; fix its error first",
                            )
                        })?;
                        for comment in comments {
                            let change = CommentChange {
                                reopen: Some(comment.id.clone()),
                                ..Default::default()
                            };
                            CommentEditor::apply(
                                &refreshed,
                                &change,
                                "",
                                now,
                                None,
                                Some(transaction),
                            )?;
                        }
                    }
                }
            } else {
                undo = Patcher::move_in_file(&list, &slide_move, Some(transaction))?;
            }
            let recorded = if slide_move.delete || slide_move.restore.is_some() {
                vec![list, file]
            } else {
                vec![list]
            };
            Ok((undo, recorded))
        })
    })
}

async fn post_comments(
    State(state): State<ServerState>,
    Json(change): Json<CommentChange>,
) -> Response {
    let store = Arc::clone(&state.store);
    let save_cache = Arc::clone(&state.save_cache);
    tokio::task::spawn_blocking(move || comment_sync(&store, change, &save_cache))
        .await
        .unwrap_or_else(|err| refused(StatusCode::INTERNAL_SERVER_ERROR, &err.to_string()))
}

fn comment_sync(
    store: &PresentationStore,
    change: CommentChange,
    save_cache: &SaveCache,
) -> Response {
    with_loaded(store, |presentation| {
        let invalid_many = change
            .many
            .as_ref()
            .is_some_and(|list| list.iter().any(|each| each.kinds() != 1 || each.many.is_some()));
        if change.kinds() != 1 || invalid_many {
            return refused(
                StatusCode::BAD_REQUEST,
                "a change adds, removes, rewords, replies to, restores, resolves, or reopens one comment, or several at once",
            );
        }
        let author = CommentEditor::author(Path::new(&presentation.root));
        let now = Local::now().naive_local();
        let snap = save_cache.snapshot();
        write_tx(store, presentation, |transaction| {
            let undo = CommentEditor::apply(
                presentation,
                &change,
                &author,
                now,
                snap.as_ref(),
                Some(transaction),
            )?;
            Ok((undo, Vec::new()))
        })
    })
}

async fn post_picks(
    State(state): State<ServerState>,
    Json(change): Json<PickChange>,
) -> Response {
    let store = Arc::clone(&state.store);
    let save_cache = Arc::clone(&state.save_cache);
    tokio::task::spawn_blocking(move || pick_sync(&store, change, &save_cache))
        .await
        .unwrap_or_else(|err| refused(StatusCode::INTERNAL_SERVER_ERROR, &err.to_string()))
}

fn pick_sync(store: &PresentationStore, change: PickChange, save_cache: &SaveCache) -> Response {
    with_loaded(store, |presentation| {
        let bad_reopen = change
            .reopen
            .as_ref()
            .is_some_and(|r| r.files.keys().any(|slide| !is_slide_stem(slide)));
        if (change.pick.is_none() == change.reopen.is_none()) || bad_reopen {
            return refused(
                StatusCode::BAD_REQUEST,
                "a change resolves a pick or reopens one",
            );
        }
        let author = CommentEditor::author(Path::new(&presentation.root));
        let now = Local::now().naive_local();
        let snap = save_cache.snapshot();
        write_tx(store, presentation, |transaction| {
            let (undo, wrote) = PickEditor::apply(
                presentation,
                &change,
                &author,
                now,
                snap.as_ref(),
                Some(transaction),
            )?;
            Ok((undo, wrote.into_keys().collect()))
        })
    })
}

async fn post_revert(
    State(state): State<ServerState>,
    Json(request): Json<RevertRequest>,
) -> Response {
    let store = Arc::clone(&state.store);
    let comparison = Arc::clone(&state.comparison);
    tokio::task::spawn_blocking(move || {
        let plan = match comparison.prepare_revert(&request) {
            Ok(plan) => plan,
            Err(err) => return refused(err.status, &err.message),
        };
        let _gate = files_gate().lock().unwrap_or_else(|e| e.into_inner());
        let file = slide_file(&plan.presentation, &plan.slide);
        patch_files(&store, &plan.presentation, &[(file, None, plan.edits)])
    })
    .await
    .unwrap_or_else(|err| refused(StatusCode::INTERNAL_SERVER_ERROR, &err.to_string()))
}

async fn post_trace(
    State(state): State<ServerState>,
    Json(trace): Json<TracePayload>,
) -> Response {
    let Some(pres) = state.store.presentation() else {
        return refused(
            StatusCode::NOT_FOUND,
            &format!("the presentation includes no book {}", trace.book),
        );
    };
    let Some(book) = pres.books.get(&trace.book) else {
        return refused(
            StatusCode::NOT_FOUND,
            &format!("the presentation includes no book {}", trace.book),
        );
    };
    let book_root = book.root.clone();
    match tokio::task::spawn_blocking(move || {
        LibretaReader::shared().open(&book_root, &trace.line, &trace.column)
    })
    .await
    {
        Ok(Ok(page)) => json_ok(&LibretaPageOut::from(&page)),
        Ok(Err(err)) => refused(StatusCode::UNPROCESSABLE_ENTITY, &err.to_string()),
        Err(err) => refused(StatusCode::INTERNAL_SERVER_ERROR, &err.to_string()),
    }
}

async fn post_export(
    State(state): State<ServerState>,
    AxumPath(format): AxumPath<String>,
) -> Response {
    if !matches!(format.as_str(), "html" | "pptx" | "pdf") {
        return refused(
            StatusCode::NOT_FOUND,
            &format!("there is no {format} export; choose html, pptx, or pdf"),
        );
    }
    let store = Arc::clone(&state.store);
    let _ = tokio::task::spawn_blocking(move || store.refresh()).await;
    let Some(presentation) = state.store.presentation() else {
        return refused(
            StatusCode::CONFLICT,
            "the presentation doesn't load; fix its error first",
        );
    };
    let deck = state.store.deck();
    if deck.error.is_some() {
        return refused(
            StatusCode::CONFLICT,
            "the presentation doesn't load; fix its error first",
        );
    }
    let folder_name = Path::new(presentation.root.trim_end_matches(['/', '\\']))
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("deck");
    let stem = PreviewServer::download_stem(&presentation.name, folder_name);
    let file_name = format!("{stem}.{format}");

    if format == "html" {
        let progress = Arc::clone(&state.progress);
        let assets = state.store.assets().to_path_buf();
        let _gate = state.progress.gate.lock().await;
        let _clear = StageClearGuard(&state.progress);
        let built = tokio::task::spawn_blocking(move || {
            let report = |stage: &str, fraction: Option<f64>| {
                progress.set_stage(Some(stage.to_string()));
                progress.set_fraction(fraction);
            };
            let options = HtmlOptions { progress: Some(&report), ..Default::default() };
            let html = HtmlExport::build(&presentation, &assets, &options)?;
            Ok::<_, String>((html, HtmlExport::warnings(&presentation)))
        })
        .await
        .unwrap_or_else(|err| Err(err.to_string()));
        return match built {
            Ok((html, warnings)) => {
                download(html.into_bytes(), "text/html; charset=utf-8", &file_name, &warnings)
            }
            Err(err) => refused(StatusCode::INTERNAL_SERVER_ERROR, &err),
        };
    }

    if format == "pptx" {
        // The deck would leave a slide that doesn't load out, with nothing in it to say so.
        let broken: Vec<&str> =
            presentation.slides.iter().filter(|slide| slide.error.is_some()).map(|slide| slide.id.as_str()).collect();
        if !broken.is_empty() {
            return refused(StatusCode::CONFLICT, &format!("{} doesn't load; fix it first", broken.join(", ")));
        }
        let _gate = state.progress.gate.lock().await;
        let _clear = StageClearGuard(&state.progress);
        let (progress, headless) = (Arc::clone(&state.progress), Arc::clone(&state.headless));
        let name = file_name.clone();
        let built = tokio::task::spawn_blocking(move || pptx(&presentation, &name, &headless, &progress))
            .await
            .unwrap_or_else(|err| Err(err.to_string()));
        return match built {
            Ok((bytes, findings)) => download(bytes, PPTX_TYPE, &file_name, &findings),
            Err(err) => refused(StatusCode::INTERNAL_SERVER_ERROR, &err),
        };
    }

    let warnings = PickEditor::warnings(&presentation);
    let _gate = state.progress.gate.lock().await;
    state.progress.set_stage(Some("Printing PDF".to_string()));
    let _clear = StageClearGuard(&state.progress);

    match state.headless.print(&deck.size).await {
        Ok(pdf_bytes) => download(pdf_bytes, "application/pdf", &file_name, &warnings),
        Err(err) => refused(
            StatusCode::SERVICE_UNAVAILABLE,
            &format!("headless Chromium failed: {err}"),
        ),
    }
}

/// Exports over the presentation's last export, kept in the temporary folder, so pressing Export again rewrites only the
/// slides that changed. Answers the deck and what the page lists beside it.
fn pptx(
    presentation: &Presentation,
    name: &str,
    headless: &HeadlessBrowser,
    progress: &ExportProgress,
) -> Result<(Vec<u8>, Vec<String>), String> {
    let root = full_path(Path::new(&presentation.root));
    let key = hex(&Sha256::digest(root.to_string_lossy().as_bytes()));
    let deck = Temporary::folder(&["exports", &key[..12]]).join(name);
    progress.set_fraction(Some(0.0));
    let heard = |fraction: f64| progress.set_fraction(Some(fraction));
    let runtime = tokio::runtime::Handle::current();
    let rasterize = |pictures: &[SvgRequest]| {
        runtime.block_on(headless.rasterize_async(pictures)).map_err(|error| format!("headless Chromium failed: {error}"))
    };
    let options = ExportOptions { progress: Some(&heard), fresh: false, only: None, rasterize: &rasterize };
    let report = Exporter::write(presentation, &deck, ToolHosts::default_host()?.as_ref(), &options)?;
    let bytes = std::fs::read(&report.file).map_err(|error| format!("{}: {error}", report.file.display()))?;
    let mut findings = PickEditor::warnings(presentation);
    findings.extend(report.gaps);
    Ok((bytes, findings))
}

/// A file to save under `file_name`, with what the export couldn't carry over for the page to list beside it.
fn download(bytes: Vec<u8>, content_type: &str, file_name: &str, findings: &[String]) -> Response {
    let mut builder = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CONTENT_DISPOSITION, content_disposition(file_name));
    if !findings.is_empty() {
        if let Ok(listed) = json::to_string(findings) {
            let encoded = utf8_percent_encode(&listed, UNRESERVED).to_string();
            builder = builder.header("Pintura-Findings", encoded);
        }
    }
    builder
        .body(Body::from(bytes))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

const PPTX_TYPE: &str = "application/vnd.openxmlformats-officedocument.presentationml.presentation";

struct StageClearGuard<'a>(&'a ExportProgress);

impl Drop for StageClearGuard<'_> {
    fn drop(&mut self) {
        self.0.set_stage(None);
        self.0.set_fraction(None);
    }
}

fn content_disposition(file_name: &str) -> String {
    if file_name.is_ascii() {
        let safe = file_name.replace(['"', '\\', '\r', '\n'], "_");
        format!("attachment; filename=\"{safe}\"")
    } else {
        let ascii_fallback: String = file_name
            .chars()
            .map(|c| {
                if c.is_ascii() && !matches!(c, '"' | '\\' | '\r' | '\n') {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let encoded = utf8_percent_encode(file_name, UNRESERVED).to_string();
        format!("attachment; filename=\"{ascii_fallback}\"; filename*=UTF-8''{encoded}")
    }
}

fn plain_text(status: StatusCode, message: &str) -> Response {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(Body::from(message.to_string()))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

fn png_response(bytes: Vec<u8>) -> Response {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "image/png")
        .body(Body::from(Bytes::from(bytes)))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

#[derive(Deserialize)]
struct ScreenshotQuery {
    slide: String,
    base: Option<String>,
}

async fn get_screenshot(
    State(state): State<ServerState>,
    Query(query): Query<ScreenshotQuery>,
) -> Response {
    let store = Arc::clone(&state.store);
    let _ = tokio::task::spawn_blocking(move || store.refresh()).await;

    if let Some(base) = query.base.as_deref() {
        if query.slide == "theme" {
            return plain_text(
                StatusCode::BAD_REQUEST,
                "--diff compares slides, not the theme view",
            );
        }
        let target = if query.slide == "all" {
            None
        } else {
            Some(query.slide.as_str())
        };
        return match state.headless.compare(target, base).await {
            Ok((Some(png), _)) => png_response(png),
            Ok((None, Some(problem))) => plain_text(StatusCode::NOT_FOUND, &problem),
            Ok((None, None)) => plain_text(StatusCode::NOT_FOUND, ""),
            Err(err) => plain_text(
                StatusCode::SERVICE_UNAVAILABLE,
                &format!("headless Chromium failed: {err}"),
            ),
        };
    }

    if query.slide == "theme" {
        return match state.headless.theme_screenshot().await {
            Ok(png) => png_response(png),
            Err(err) => plain_text(
                StatusCode::SERVICE_UNAVAILABLE,
                &format!("headless Chromium failed: {err}"),
            ),
        };
    }

    if query.slide != "all" {
        let deck = state.store.deck();
        let found = deck
            .slides
            .iter()
            .chain(deck.variants.iter())
            .any(|candidate| candidate.id == query.slide);
        if !found {
            return plain_text(
                StatusCode::NOT_FOUND,
                &format!("no slide '{}'", query.slide),
            );
        }
    }

    let target = if query.slide == "all" {
        None
    } else {
        Some(query.slide.as_str())
    };
    match state.headless.screenshot(target).await {
        Ok(png) => png_response(png),
        Err(err) => plain_text(
            StatusCode::SERVICE_UNAVAILABLE,
            &format!("headless Chromium failed: {err}"),
        ),
    }
}

#[derive(Deserialize)]
struct MeasureQuery {
    slides: Option<String>,
    base: Option<String>,
}

async fn get_measure(
    State(state): State<ServerState>,
    Query(query): Query<MeasureQuery>,
) -> Response {
    let store = Arc::clone(&state.store);
    let _ = tokio::task::spawn_blocking(move || store.refresh()).await;

    let wanted: Option<Vec<String>> = query.slides.as_deref().map(|s| {
        s.split(',')
            .filter(|part| !part.is_empty())
            .map(str::to_string)
            .collect()
    });
    match state
        .headless
        .measure(wanted.as_deref(), query.base.as_deref())
        .await
    {
        Ok(measurement) => json_ok(&measurement),
        Err(err) => plain_text(
            StatusCode::SERVICE_UNAVAILABLE,
            &format!("headless Chromium failed: {err}"),
        ),
    }
}

#[derive(Deserialize)]
struct FindingsQuery {
    slide: String,
}

async fn get_findings(
    State(state): State<ServerState>,
    Query(query): Query<FindingsQuery>,
) -> Response {
    let store = Arc::clone(&state.store);
    let _ = tokio::task::spawn_blocking(move || store.refresh_if_dirty()).await;

    let Some(presentation) = state.store.presentation() else {
        return json_ok(&Vec::<Finding>::new());
    };

    let slide = query.slide;
    let measurement = match state
        .headless
        .measure(Some(std::slice::from_ref(&slide)), None)
        .await
    {
        Ok(m) => m,
        Err(err) => {
            return plain_text(
                StatusCode::SERVICE_UNAVAILABLE,
                &format!("headless Chromium failed: {err}"),
            );
        }
    };

    match tokio::task::spawn_blocking(move || {
        let findings = Checks::all(
            &presentation,
            &measurement,
            FontSetting::default_setting(),
            false,
        );
        findings
            .into_iter()
            .filter(|f| f.slide.as_deref() == Some(slide.as_str()))
            .collect::<Vec<_>>()
    })
    .await
    {
        Ok(filtered) => json_ok(&filtered),
        Err(err) => plain_text(StatusCode::INTERNAL_SERVER_ERROR, &err.to_string()),
    }
}

async fn get_export_progress(State(state): State<ServerState>) -> Response {
    json_ok(&state.progress.snapshot())
}

fn writable(edit: &ValueEdit, theme: bool) -> bool {
    if edit.path.is_empty() {
        return !theme
            && edit.source.is_some()
            && edit.restore.is_some()
            && edit.numbers.is_none()
            && edit.paragraphs.is_none()
            && !edit.delete
            && edit.value.is_none();
    }
    let parts: Vec<&str> = edit.path.split('.').collect();
    if edit.delete {
        return parts[0] == "elements"
            && parts.len() > 1
            && edit.numbers.is_none()
            && edit.paragraphs.is_none()
            && edit.restore.is_none()
            && edit.value.is_none();
    }
    let owned = matches!(parts[0], "title" | "elements")
        || (parts[0] == "placeholders" && parts.len() > 1)
        || (theme && parts[0] == "areas" && parts.len() == 2);
    let last = *parts.last().expect("non-empty path has at least one part");
    let painted = parts[0] == "elements"
        && (matches!(last, "fill" | "stroke")
            || edit.path.ends_with(".stroke.color")
            || edit.path.ends_with(".stroke.width"));
    let worded = !theme
        && parts.len() == if parts[0] == "title" { 2 } else { 3 }
        && (matches!(last, "align" | "valign") || (last == "style" && parts[0] == "elements"));

    owned
        && if edit.restore.is_some() {
            edit.path != "elements"
        } else if edit.numbers.is_some() {
            matches!(last, "frame" | "from" | "to") || parts[0] == "areas"
        } else if edit.value.is_some() {
            painted || worded
        } else {
            !theme
                && edit.paragraphs.is_some()
                && (last == "text"
                    || edit.path == "title"
                    || (parts[0] == "placeholders" && parts.len() == 2))
        }
}

fn renamed(edit: &ValueEdit) -> bool {
    static SECTION_OR_FIELD: OnceLock<Regex> = OnceLock::new();
    let re = SECTION_OR_FIELD.get_or_init(|| {
        Regex::new(r"^(fields\.[^.]+|slides\[[0-9]+\]\.section)$").expect("valid regex")
    });
    re.is_match(&edit.path)
        && edit.source.is_some()
        && (edit.value.is_some() ^ edit.restore.is_some())
        && edit.numbers.is_none()
        && edit.paragraphs.is_none()
        && !edit.delete
        && edit.formats.is_none()
}

fn unnamed(edit: &ValueEdit, theme: &Theme) -> Option<String> {
    const ALIGNMENTS: &[&str] = &["left", "center", "right", "justify"];
    const VERTICAL: &[&str] = &["top", "middle", "bottom"];
    let value = edit.value.as_deref()?;
    if edit.path.ends_with(".style") && !theme.styles.styles.contains_key(value) {
        Some(format!("the theme names no style {value}"))
    } else if edit.path.ends_with(".align") && !ALIGNMENTS.contains(&value) {
        Some(format!(
            "text aligns {}, not {value}",
            ALIGNMENTS.join(", ")
        ))
    } else if edit.path.ends_with(".valign") && !VERTICAL.contains(&value) {
        Some(format!(
            "text sits at the {}, not {value}",
            VERTICAL.join(", ")
        ))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;

    fn req_with(method: Method, uri: &str, headers: &[(&str, &str)]) -> (Method, Uri, HeaderMap) {
        let mut map = HeaderMap::new();
        for (k, v) in headers {
            map.insert(
                header::HeaderName::from_bytes(k.as_bytes()).unwrap(),
                header::HeaderValue::from_str(v).unwrap(),
            );
        }
        (method, uri.parse::<Uri>().unwrap(), map)
    }

    async fn send_http(
        port: u16,
        method: Method,
        path: &str,
        host: &str,
    ) -> (u16, String, Vec<u8>) {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let req = format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
        stream.write_all(req.as_bytes()).await.unwrap();
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).await.unwrap();
        let split = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .expect("HTTP response header boundary");
        let head = String::from_utf8_lossy(&raw[..split]).to_string();
        let status: u16 = head
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        let body = raw[split + 4..].to_vec();
        (status, head, body)
    }

    #[test]
    fn from_this_machine_checks_host_sec_fetch_site_and_origin() {
        let (m, u, h) = req_with(Method::GET, "/api/presentation", &[("host", "localhost:5180")]);
        assert!(PreviewServer::from_this_machine(&m, &u, &h));

        let (m, u, h) = req_with(Method::GET, "/api/presentation", &[("host", "[::1]:5180")]);
        assert!(PreviewServer::from_this_machine(&m, &u, &h));

        let (m, u, h) = req_with(Method::GET, "/api/presentation", &[("host", "::1")]);
        assert!(PreviewServer::from_this_machine(&m, &u, &h));

        let (m, u, h) = req_with(Method::GET, "/api/presentation", &[("host", "127.0.0.1:5180")]);
        assert!(PreviewServer::from_this_machine(&m, &u, &h));

        let (m, u, h) = req_with(Method::GET, "/api/presentation", &[]);
        assert!(!PreviewServer::from_this_machine(&m, &u, &h));

        let (m, u, h) = req_with(Method::GET, "/api/presentation", &[("host", "unrelated.example")]);
        assert!(!PreviewServer::from_this_machine(&m, &u, &h));

        let (m, u, h) = req_with(
            Method::GET,
            "/",
            &[("host", "localhost:5180"), ("sec-fetch-site", "cross-site")],
        );
        assert!(PreviewServer::from_this_machine(&m, &u, &h));

        let (m, u, h) = req_with(
            Method::GET,
            "/api/presentation",
            &[("host", "localhost:5180"), ("sec-fetch-site", "cross-site")],
        );
        assert!(!PreviewServer::from_this_machine(&m, &u, &h));

        let (m, u, h) = req_with(
            Method::POST,
            "/api/edit",
            &[("host", "localhost:5180"), ("sec-fetch-site", "same-site")],
        );
        assert!(!PreviewServer::from_this_machine(&m, &u, &h));

        let (m, u, h) = req_with(
            Method::POST,
            "/api/edit",
            &[
                ("host", "localhost:5180"),
                ("origin", "https://unrelated.example"),
            ],
        );
        assert!(!PreviewServer::from_this_machine(&m, &u, &h));

        let (m, u, h) = req_with(
            Method::POST,
            "/api/edit",
            &[
                ("host", "localhost:5180"),
                ("origin", "http://[::1]:5180"),
                ("sec-fetch-site", "same-origin"),
            ],
        );
        assert!(PreviewServer::from_this_machine(&m, &u, &h));
    }

    #[test]
    fn choose_port_and_free_port_succeed() {
        let p = PreviewServer::free_port().unwrap();
        assert!(p > 0);
        let listener = StdTcpListener::bind(("127.0.0.1", 0)).unwrap();
        let taken = listener.local_addr().unwrap().port();
        assert!(PreviewServer::choose_port(taken, true).is_err());
        let stepped = PreviewServer::choose_port(taken, false).unwrap();
        assert_ne!(stepped, taken);
        drop(listener);
    }

    #[test]
    fn interface_folder_points_to_wwwroot() {
        let folder = PreviewServer::interface_folder();
        assert!(folder.join("index.html").is_file());
    }

    #[tokio::test]
    async fn server_serves_static_api_and_405() {
        let ws = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf();
        let example = ws.join("presentations/example");
        let assets = PreviewServer::interface_folder();
        let store =
            PresentationStore::new(&example, &assets, PresentationStore::null_log(), None, false);
        let server = PreviewServer::start(Arc::clone(&store), None, 0)
            .await
            .unwrap();
        let port = server.port();
        let host = format!("localhost:{port}");

        // Static /
        let (status, head, _) = send_http(port, Method::GET, "/", &host).await;
        assert_eq!(status, 200);
        assert!(head.to_ascii_lowercase().contains("cache-control: no-cache"));

        // Negative element index -> 404
        let (status, _, _) =
            send_http(port, Method::GET, "/api/element?slide=cover&index=-1", &host).await;
        assert_eq!(status, 404);

        // GET /api/export/html -> 405
        let (status, _, _) = send_http(port, Method::GET, "/api/export/html", &host).await;
        assert_eq!(status, 405);

        // Path traversal -> 404
        let (status, _, _) = send_http(port, Method::GET, "/../Cargo.toml", &host).await;
        assert_eq!(status, 404);

        server.stop().await;
    }
}
