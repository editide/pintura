use std::fmt;
use std::path::Path;
use std::process::Command;
use std::path::PathBuf;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use pintura_scene::Measurement;
use serde_json::Value;
use tokio::sync::Mutex;

use crate::cdp::{CdpClient, CdpError, CdpSession, ViewportClip};
use crate::discovery::{BrowserDiscovery, DiscoveryError, LaunchedBrowser};
use crate::ws::base64_encode;

const DEVICE_SCALE: f64 = 2.0;
const VIEWPORT_WIDTH: u32 = 1280;
const VIEWPORT_HEIGHT: u32 = 800;
const THEME_WIDTH: u32 = 1440;
const WAIT_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug)]
pub enum BrowserError {
    Discovery(DiscoveryError),
    Cdp(CdpError),
    Json(serde_json::Error),
}

impl fmt::Display for BrowserError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Discovery(e) => write!(f, "{e}"),
            Self::Cdp(e) => write!(f, "{e}"),
            Self::Json(e) => write!(f, "JSON error: {e}"),
        }
    }
}

impl std::error::Error for BrowserError {}

impl From<DiscoveryError> for BrowserError {
    fn from(err: DiscoveryError) -> Self {
        Self::Discovery(err)
    }
}

impl From<CdpError> for BrowserError {
    fn from(err: CdpError) -> Self {
        Self::Cdp(err)
    }
}

impl From<serde_json::Error> for BrowserError {
    fn from(err: serde_json::Error) -> Self {
        Self::Json(err)
    }
}

struct BrowserRuntime {
    launched: LaunchedBrowser,
    client: Arc<CdpClient>,
    page: Option<CdpSession>,
    loaded_assets: Option<i64>,
}

/// RAII guard that closes a temporary CDP target even when an async operation returns early.
struct TargetGuard {
    client: Arc<CdpClient>,
    target_id: Option<String>,
}

impl TargetGuard {
    fn new(session: &CdpSession) -> Self {
        Self {
            client: Arc::clone(&session.client),
            target_id: Some(session.target_id.clone()),
        }
    }

    async fn close(mut self) {
        if let Some(id) = self.target_id.take() {
            let _ = self.client.close_target(&id).await;
        }
    }
}

impl Drop for TargetGuard {
    fn drop(&mut self) {
        if let Some(id) = self.target_id.take() {
            let client = Arc::clone(&self.client);
            if let Ok(handle) = tokio::runtime::Handle::try_current() {
                handle.spawn(async move {
                    let _ = client.close_target(&id).await;
                });
            }
        }
    }
}

/// Headless Chromium on the server's own headless page, launched on the first request and kept
/// until the server stops. Requests take turns, since they share one page.
pub struct HeadlessBrowser {
    url_fn: Box<dyn Fn() -> String + Send + Sync>,
    asset_version_fn: Option<Box<dyn Fn() -> i64 + Send + Sync>>,
    gate: Mutex<()>,
    runtime: StdMutex<Option<BrowserRuntime>>,
}

impl HeadlessBrowser {
    pub const INSTALL_ARGUMENT: &'static str = "--install-browser";

    pub fn new(url: impl Into<String>) -> Self {
        let url = url.into();
        Self::with_url_fn(move || url.clone(), None)
    }

    pub fn with_url_fn<F>(
        url_fn: F,
        asset_version_fn: Option<Box<dyn Fn() -> i64 + Send + Sync>>,
    ) -> Self
    where
        F: Fn() -> String + Send + Sync + 'static,
    {
        Self {
            url_fn: Box::new(url_fn),
            asset_version_fn,
            gate: Mutex::new(()),
            runtime: StdMutex::new(None),
        }
    }

    /// One slide at twice its size in points, or with a `None` slide a contact sheet of them all.
    pub async fn screenshot(&self, slide: Option<&str>) -> Result<Vec<u8>, BrowserError> {
        let id_json = slide.map(serde_json::to_string).transpose()?;
        let _gate = self.gate.lock().await;
        let page = self.ensure_page().await?;
        let res = async {
            match id_json {
                None => {
                    page.evaluate("pintura.showSheet()").await?;
                }
                Some(ref arg) => {
                    page.evaluate(&format!("pintura.showSlide({arg})")).await?;
                }
            }
            page.set_emulated_media_reduced_motion(true).await?;
            let clip = element_clip(&page, "#root > *").await?;
            page.capture_screenshot(Some(clip)).await
        }
        .await;
        self.invalidate_if_disconnected(&res);
        res.map_err(BrowserError::from)
    }

    /// The preview's theme view, whole, at the width of a laptop screen. Opened on a page of its own
    /// and closed after, since its live connection would otherwise keep the server from going idle.
    pub async fn theme_screenshot(&self) -> Result<Vec<u8>, BrowserError> {
        let _gate = self.gate.lock().await;
        let client = self.ensure_browser().await?;
        let preview = client.open_session("about:blank").await?;
        let guard = TargetGuard::new(&preview);

        let res = async {
            preview
                .set_device_metrics_override(THEME_WIDTH, 900, 1.0, false)
                .await?;
            preview
                .add_script_to_evaluate_on_new_document(
                    "localStorage.setItem('pintura.view', JSON.stringify({ view: 'theme', nav: false }))",
                )
                .await?;
            let base_url = (self.url_fn)();
            preview.navigate(&format!("{base_url}/")).await?;
            preview
                .wait_for_function(
                    "document.querySelector('#theme-view .theme-section') !== null",
                    WAIT_TIMEOUT,
                )
                .await?;
            let height_val = preview
                .evaluate(
                    r#"(async () => {
                        await document.fonts.ready;
                        await Promise.all([...document.images]
                            .filter((image) => !image.complete)
                            .map((image) => new Promise((done) => { image.onload = image.onerror = done; })));
                        const view = document.getElementById('theme-view');
                        return Math.ceil(view.getBoundingClientRect().top + view.scrollHeight);
                    })()"#,
                )
                .await?;
            let height = height_val
                .as_f64()
                .map(|h| h.ceil().max(1.0) as u32)
                .ok_or_else(|| {
                    CdpError::InvalidResponse("theme view height was not a number".to_string())
                })?;
            preview
                .set_device_metrics_override(THEME_WIDTH, height, 1.0, false)
                .await?;
            preview.set_emulated_media_reduced_motion(true).await?;
            let clip = element_clip(&preview, "#theme-view").await?;
            preview.capture_screenshot(Some(clip)).await
        }
        .await;

        guard.close().await;
        self.invalidate_if_disconnected(&res);
        res.map_err(BrowserError::from)
    }

    /// Every slide printed to a page of its size in points, keeping its text as text. The page
    /// draws a point as a pixel, which prints at three quarters of a point, so the print is scaled
    /// back up by a third.
    pub async fn print(&self, size: &[f64]) -> Result<Vec<u8>, BrowserError> {
        if size.len() < 2 {
            return Err(BrowserError::Cdp(CdpError::InvalidResponse(
                "slide size must have width and height".to_string(),
            )));
        }
        let _gate = self.gate.lock().await;
        let page = self.ensure_page().await?;
        let res = async {
            page.evaluate("pintura.showPrint()").await?;
            page.print_to_pdf(size[0] / 72.0, size[1] / 72.0, 96.0 / 72.0)
                .await
        }
        .await;
        self.invalidate_if_disconnected(&res);
        res.map_err(BrowserError::from)
    }

    /// The slide, or with a `None` slide every slide the change touched, as the revision drew it
    /// beside the working tree, with the changes marked; `None` with the reason when there's
    /// nothing to draw.
    pub async fn compare(
        &self,
        slide: Option<&str>,
        revision: &str,
    ) -> Result<(Option<Vec<u8>>, Option<String>), BrowserError> {
        let _gate = self.gate.lock().await;
        let page = self.ensure_page().await?;
        let id_json = serde_json::to_string(&slide)?;
        let rev_json = serde_json::to_string(revision)?;
        let res = async {
            let val = page
                .evaluate(&format!("pintura.showCompare({id_json}, {rev_json})"))
                .await?;
            if let Value::String(problem) = val {
                return Ok((None, Some(problem)));
            }
            page.set_emulated_media_reduced_motion(true).await?;
            let clip = element_clip(&page, "#root > *").await?;
            let png = page.capture_screenshot(Some(clip)).await?;
            Ok((Some(png), None))
        }
        .await;
        self.invalidate_if_disconnected(&res);
        res.map_err(BrowserError::from)
    }

    pub async fn measure(
        &self,
        slides: Option<&[String]>,
        revision: Option<&str>,
    ) -> Result<Measurement, BrowserError> {
        let _gate = self.gate.lock().await;
        let page = self.ensure_page().await?;
        let ids_json = serde_json::to_string(&slides)?;
        let rev_json = serde_json::to_string(&revision)?;
        let res = page
            .evaluate(&format!("pintura.measure({ids_json}, {rev_json})"))
            .await;
        self.invalidate_if_disconnected(&res);
        let value = res?;
        Ok(serde_json::from_value(value)?)
    }

    /// Rasterizes SVGs on this browser instance, avoiding a second browser launch inside a running
    /// server.
    pub async fn rasterize_async(
        &self,
        pictures: &[(Vec<u8>, u32, u32)],
    ) -> Result<Vec<Vec<u8>>, BrowserError> {
        if pictures.is_empty() {
            return Ok(Vec::new());
        }
        let _gate = self.gate.lock().await;
        let client = self.ensure_browser().await?;
        let scratch = client.open_session("about:blank").await?;
        let guard = TargetGuard::new(&scratch);
        let res = rasterize_on(&scratch, pictures).await;
        guard.close().await;
        self.invalidate_if_disconnected(&res);
        res.map_err(BrowserError::from)
    }

    /// Each SVG drawn as a PNG of the size asked, in pixels, with its transparency.
    pub async fn rasterize(
        pictures: &[(Vec<u8>, u32, u32)],
    ) -> Result<Vec<Vec<u8>>, BrowserError> {
        if pictures.is_empty() {
            return Ok(Vec::new());
        }
        let binary = find_browser().await?;
        let mut launched = LaunchedBrowser::launch(&binary).await?;
        let client = match CdpClient::connect(&launched.ws_url).await {
            Ok(c) => c,
            Err(err) => {
                launched.shutdown().await;
                return Err(BrowserError::from(err));
            }
        };
        let res = async {
            let session = client.open_session("about:blank").await?;
            let guard = TargetGuard::new(&session);
            let out = rasterize_on(&session, pictures).await;
            guard.close().await;
            out
        }
        .await;
        let _ = client.browser_close().await;
        client.shutdown().await;
        launched.shutdown().await;
        res.map_err(BrowserError::from)
    }

    pub async fn dispose(&self) {
        let _gate = self.gate.lock().await;
        let rt = self.runtime.lock().ok().and_then(|mut g| g.take());
        if let Some(mut rt) = rt {
            let _ = rt.client.browser_close().await;
            rt.client.shutdown().await;
            rt.launched.shutdown().await;
        }
    }

    async fn ensure_browser(&self) -> Result<Arc<CdpClient>, BrowserError> {
        let stale = {
            let mut guard = self.runtime.lock().unwrap();
            if let Some(rt) = guard.as_ref() {
                if rt.client.is_connected() {
                    return Ok(Arc::clone(&rt.client));
                }
            }
            guard.take()
        };
        if let Some(mut old) = stale {
            old.client.shutdown().await;
            old.launched.shutdown().await;
        }

        let binary = find_browser().await?;
        let mut launched = LaunchedBrowser::launch(&binary).await?;
        let client = match CdpClient::connect(&launched.ws_url).await {
            Ok(c) => c,
            Err(err) => {
                launched.shutdown().await;
                return Err(BrowserError::from(err));
            }
        };
        let mut guard = self.runtime.lock().unwrap();
        *guard = Some(BrowserRuntime {
            launched,
            client: Arc::clone(&client),
            page: None,
            loaded_assets: None,
        });
        Ok(client)
    }

    async fn ensure_page(&self) -> Result<CdpSession, BrowserError> {
        let client = self.ensure_browser().await?;
        let existing_page = {
            let guard = self.runtime.lock().unwrap();
            guard.as_ref().and_then(|rt| rt.page.clone())
        };

        let need_new_page = match existing_page {
            Some(ref page) => page.is_closed().await,
            None => true,
        };

        let page = if need_new_page {
            let new_page = client.open_session("about:blank").await?;
            if let Err(err) = new_page
                .set_device_metrics_override(VIEWPORT_WIDTH, VIEWPORT_HEIGHT, DEVICE_SCALE, false)
                .await
            {
                let _ = new_page.close().await;
                return Err(err.into());
            }
            let mut guard = self.runtime.lock().unwrap();
            if let Some(rt) = guard.as_mut() {
                rt.page = Some(new_page.clone());
                rt.loaded_assets = None;
            }
            new_page
        } else {
            existing_page.unwrap()
        };

        let current_assets = self.asset_version_fn.as_ref().map(|f| f());
        let loaded_assets = {
            let guard = self.runtime.lock().unwrap();
            guard.as_ref().and_then(|rt| rt.loaded_assets)
        };
        let need_reload = loaded_assets.is_none()
            || (current_assets.is_some() && loaded_assets != current_assets);

        if need_reload {
            let base_url = (self.url_fn)();
            page.navigate(&format!("{base_url}/headless.html")).await?;
            page.wait_for_function("Boolean(window.pintura)", WAIT_TIMEOUT)
                .await?;
            let mut guard = self.runtime.lock().unwrap();
            if let Some(rt) = guard.as_mut() {
                rt.loaded_assets = Some(current_assets.unwrap_or(0));
            }
        }

        Ok(page)
    }

    fn invalidate_if_disconnected<T>(&self, res: &Result<T, CdpError>) {
        if let Err(CdpError::Disconnected(_) | CdpError::Ws(_)) = res {
            if let Ok(mut guard) = self.runtime.lock() {
                if let Some(rt) = guard.as_mut() {
                    rt.page = None;
                    rt.loaded_assets = None;
                }
            }
        }
    }
}

async fn find_browser() -> Result<PathBuf, DiscoveryError> {
    tokio::task::spawn_blocking(BrowserDiscovery::find_or_fetch)
        .await
        .map_err(|error| DiscoveryError::NotFound(error.to_string()))?
}

impl Drop for HeadlessBrowser {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.runtime.lock() {
            if let Some(rt) = guard.take() {
                drop(rt);
            }
        }
    }
}

async fn element_clip(session: &CdpSession, selector: &str) -> Result<ViewportClip, CdpError> {
    let sel_json = serde_json::to_string(selector)
        .map_err(|e| CdpError::InvalidResponse(e.to_string()))?;
    let val = session
        .evaluate(&format!(
            r#"(() => {{
                const el = document.querySelector({sel_json});
                if (!el) throw new Error('element not found: ' + {sel_json});
                const r = el.getBoundingClientRect();
                return {{
                    x: r.left + window.scrollX,
                    y: r.top + window.scrollY,
                    width: r.width,
                    height: r.height,
                    scale: 1
                }};
            }})()"#
        ))
        .await?;
    serde_json::from_value(val).map_err(|e| CdpError::InvalidResponse(e.to_string()))
}

async fn rasterize_on(
    session: &CdpSession,
    pictures: &[(Vec<u8>, u32, u32)],
) -> Result<Vec<Vec<u8>>, CdpError> {
    let frame_id = session.get_frame_tree().await?;
    session
        .set_default_background_color_override(Some((0, 0, 0, 0.0)))
        .await?;
    let mut pngs = Vec::with_capacity(pictures.len());
    for (svg, width, height) in pictures {
        session
            .set_device_metrics_override(*width, *height, 1.0, false)
            .await?;
        let encoded = base64_encode(svg);
        let html = format!(
            "<body style=\"margin: 0\"><img style=\"display: block; width: 100vw; height: 100vh\" src=\"data:image/svg+xml;base64,{encoded}\"></body>"
        );
        session.set_document_content(&frame_id, &html).await?;
        session
            .evaluate("document.images[0].decode().catch(() => {})")
            .await?;
        pngs.push(session.capture_screenshot(None).await?);
    }
    let _ = session.set_default_background_color_override(None).await;
    Ok(pngs)
}

pub struct FontFolders;

impl FontFolders {
    pub fn files() -> Vec<String> {
        if !cfg!(target_os = "linux") {
            return Vec::new();
        }
        let Ok(output) = Command::new("fc-list")
            .args(["--format", "%{file}\n"])
            .output()
        else {
            return Vec::new();
        };
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect()
    }

    pub fn windows_fonts_visible(files: &[String]) -> bool {
        files.iter().any(|file| {
            Path::new(file)
                .to_string_lossy()
                .to_ascii_lowercase()
                .starts_with("/mnt/c/windows/fonts/")
        })
    }
}
