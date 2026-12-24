use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::{Arc, Mutex as StdMutex, Weak};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{Mutex, broadcast, mpsc, oneshot};

use crate::ws::{WsError, WsMessage, WsReader, WsStream, WsWriter, base64_decode};

const CDP_CALL_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug)]
pub enum CdpError {
    Ws(WsError),
    Disconnected(String),
    Timeout(String),
    Protocol { code: i64, message: String },
    Js(String),
    InvalidResponse(String),
}

impl fmt::Display for CdpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ws(e) => write!(f, "{e}"),
            Self::Disconnected(msg) => write!(f, "CDP disconnected: {msg}"),
            Self::Timeout(msg) => write!(f, "CDP timeout: {msg}"),
            Self::Protocol { code, message } => write!(f, "CDP error {code}: {message}"),
            Self::Js(msg) => write!(f, "JS evaluation failed: {msg}"),
            Self::InvalidResponse(msg) => write!(f, "invalid CDP response: {msg}"),
        }
    }
}

impl std::error::Error for CdpError {}

impl From<WsError> for CdpError {
    fn from(err: WsError) -> Self {
        Self::Ws(err)
    }
}

#[derive(Debug, Clone)]
pub struct CdpEvent {
    pub session_id: Option<String>,
    pub method: String,
    pub params: Value,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewportClip {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub scale: f64,
}

type PendingMap = HashMap<u64, oneshot::Sender<Result<Value, CdpError>>>;

pub struct CdpClient {
    next_id: AtomicU64,
    connected: AtomicBool,
    writer_tx: mpsc::UnboundedSender<WsMessage>,
    pending: Mutex<PendingMap>,
    detached_sessions: Mutex<HashSet<String>>,
    events_tx: broadcast::Sender<CdpEvent>,
    reader_task: StdMutex<Option<tokio::task::JoinHandle<()>>>,
    writer_task: StdMutex<Option<tokio::task::JoinHandle<()>>>,
}

impl CdpClient {
    pub async fn connect(ws_url: &str) -> Result<Arc<Self>, CdpError> {
        let stream = WsStream::connect(ws_url).await?;
        let (reader, writer) = stream.split();

        let (writer_tx, writer_rx) = mpsc::unbounded_channel::<WsMessage>();
        let (events_tx, _) = broadcast::channel::<CdpEvent>(256);

        let client = Arc::new(Self {
            next_id: AtomicU64::new(1),
            connected: AtomicBool::new(true),
            writer_tx,
            pending: Mutex::new(HashMap::new()),
            detached_sessions: Mutex::new(HashSet::new()),
            events_tx,
            reader_task: StdMutex::new(None),
            writer_task: StdMutex::new(None),
        });

        let w_client = Arc::downgrade(&client);
        let w_handle = tokio::spawn(async move {
            writer_loop(writer, writer_rx, w_client).await;
        });

        let r_client = Arc::downgrade(&client);
        let r_handle = tokio::spawn(async move {
            reader_loop(reader, r_client).await;
        });

        *client.writer_task.lock().unwrap() = Some(w_handle);
        *client.reader_task.lock().unwrap() = Some(r_handle);

        Ok(client)
    }

    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Acquire)
    }

    pub fn subscribe(&self) -> broadcast::Receiver<CdpEvent> {
        self.events_tx.subscribe()
    }

    pub async fn is_session_detached(&self, session_id: &str) -> bool {
        !self.is_connected() || self.detached_sessions.lock().await.contains(session_id)
    }

    pub async fn call(
        &self,
        session_id: Option<&str>,
        method: &str,
        params: Value,
    ) -> Result<Value, CdpError> {
        if !self.is_connected() {
            return Err(CdpError::Disconnected(
                "browser WebSocket is closed".to_string(),
            ));
        }

        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        {
            let mut pending = self.pending.lock().await;
            if !self.is_connected() {
                return Err(CdpError::Disconnected(
                    "browser WebSocket is closed".to_string(),
                ));
            }
            pending.insert(id, tx);
        }

        let mut payload = serde_json::Map::new();
        payload.insert("id".to_string(), json!(id));
        payload.insert("method".to_string(), json!(method));
        payload.insert("params".to_string(), params);
        if let Some(sid) = session_id {
            payload.insert("sessionId".to_string(), json!(sid));
        }

        let text = serde_json::to_string(&Value::Object(payload))
            .map_err(|e| CdpError::InvalidResponse(e.to_string()))?;

        if self.writer_tx.send(WsMessage::Text(text)).is_err() {
            self.pending.lock().await.remove(&id);
            self.connected.store(false, Ordering::Release);
            return Err(CdpError::Disconnected(
                "CDP writer channel closed".to_string(),
            ));
        }

        match tokio::time::timeout(CDP_CALL_TIMEOUT, rx).await {
            Ok(Ok(res)) => res,
            Ok(Err(_)) => Err(CdpError::Disconnected(format!(
                "CDP connection dropped during {method}"
            ))),
            Err(_) => {
                self.pending.lock().await.remove(&id);
                Err(CdpError::Timeout(format!(
                    "CDP call {method} timed out after {}s",
                    CDP_CALL_TIMEOUT.as_secs()
                )))
            }
        }
    }

    pub async fn create_target(&self, url: &str) -> Result<String, CdpError> {
        let res = self
            .call(None, "Target.createTarget", json!({ "url": url }))
            .await?;
        res.get("targetId")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| CdpError::InvalidResponse("Target.createTarget missing targetId".into()))
    }

    pub async fn attach_to_target(&self, target_id: &str) -> Result<String, CdpError> {
        let res = self
            .call(
                None,
                "Target.attachToTarget",
                json!({ "targetId": target_id, "flatten": true }),
            )
            .await?;
        res.get("sessionId")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| {
                CdpError::InvalidResponse("Target.attachToTarget missing sessionId".into())
            })
    }

    pub async fn close_target(&self, target_id: &str) -> Result<(), CdpError> {
        let _ = self
            .call(None, "Target.closeTarget", json!({ "targetId": target_id }))
            .await?;
        Ok(())
    }

    pub async fn open_session(self: &Arc<Self>, url: &str) -> Result<CdpSession, CdpError> {
        let target_id = self.create_target(url).await?;
        let session_id = match self.attach_to_target(&target_id).await {
            Ok(sid) => sid,
            Err(err) => {
                let _ = self.close_target(&target_id).await;
                return Err(err);
            }
        };
        let session = CdpSession {
            client: Arc::clone(self),
            target_id,
            session_id,
        };
        if let Err(err) = session.page_enable().await {
            let _ = self.close_target(&session.target_id).await;
            return Err(err);
        }
        if let Err(err) = session.runtime_enable().await {
            let _ = self.close_target(&session.target_id).await;
            return Err(err);
        }
        Ok(session)
    }

    pub async fn browser_close(&self) -> Result<(), CdpError> {
        let res = self.call(None, "Browser.close", json!({})).await;
        let _ = self.writer_tx.send(WsMessage::Close(Some((1000, String::new()))));
        res.map(|_| ())
    }

    pub async fn shutdown(&self) {
        self.connected.store(false, Ordering::Release);
        let _ = self.writer_tx.send(WsMessage::Close(Some((1000, String::new()))));
        self.fail_pending("CDP client shut down").await;
        if let Some(handle) = self.reader_task.lock().unwrap().take() {
            handle.abort();
        }
        if let Some(handle) = self.writer_task.lock().unwrap().take() {
            handle.abort();
        }
    }

    async fn fail_pending(&self, reason: &str) {
        let mut pending = self.pending.lock().await;
        for (_, tx) in pending.drain() {
            let _ = tx.send(Err(CdpError::Disconnected(reason.to_string())));
        }
    }
}

impl Drop for CdpClient {
    fn drop(&mut self) {
        self.connected.store(false, Ordering::Release);
        if let Ok(mut guard) = self.reader_task.lock() {
            if let Some(handle) = guard.take() {
                handle.abort();
            }
        }
        if let Ok(mut guard) = self.writer_task.lock() {
            if let Some(handle) = guard.take() {
                handle.abort();
            }
        }
    }
}

async fn writer_loop(
    mut writer: WsWriter,
    mut rx: mpsc::UnboundedReceiver<WsMessage>,
    client: Weak<CdpClient>,
) {
    while let Some(msg) = rx.recv().await {
        let res = match msg {
            WsMessage::Text(text) => writer.send_text(&text).await,
            WsMessage::Binary(data) => writer.send_binary(&data).await,
            WsMessage::Ping(payload) => writer.send_ping(&payload).await,
            WsMessage::Pong(payload) => writer.send_pong(&payload).await,
            WsMessage::Close(info) => {
                let (code, reason) = info.unwrap_or((1000, String::new()));
                let _ = writer.send_close(code, &reason).await;
                break;
            }
        };
        if res.is_err() {
            if let Some(client) = client.upgrade() {
                client.connected.store(false, Ordering::Release);
            }
            break;
        }
    }
}

async fn reader_loop(mut reader: WsReader, client: Weak<CdpClient>) {
    let reason = loop {
        match reader.next_message().await {
            Ok(Some(WsMessage::Text(text))) => {
                let Some(client) = client.upgrade() else {
                    return;
                };
                handle_incoming_text(&text, &client).await;
            }
            Ok(Some(WsMessage::Ping(payload))) => {
                let Some(client) = client.upgrade() else {
                    return;
                };
                let _ = client.writer_tx.send(WsMessage::Pong(payload));
            }
            Ok(Some(WsMessage::Pong(_))) | Ok(Some(WsMessage::Binary(_))) => {
                if client.strong_count() == 0 {
                    return;
                }
            }
            Ok(Some(WsMessage::Close(_))) => {
                break "WebSocket closed by Chromium".to_string();
            }
            Ok(None) => {
                break "WebSocket EOF from Chromium".to_string();
            }
            Err(err) => {
                break format!("WebSocket read error: {err}");
            }
        }
    };
    if let Some(client) = client.upgrade() {
        client.connected.store(false, Ordering::Release);
        client.fail_pending(&reason).await;
    }
}

async fn handle_incoming_text(text: &str, client: &Arc<CdpClient>) {
    let Ok(mut value) = serde_json::from_str::<Value>(text) else {
        return;
    };
    let Some(obj) = value.as_object_mut() else {
        return;
    };

    if let Some(id) = obj.get("id").and_then(Value::as_u64) {
        let tx = client.pending.lock().await.remove(&id);
        if let Some(tx) = tx {
            if let Some(err_obj) = obj.get("error") {
                let code = err_obj.get("code").and_then(Value::as_i64).unwrap_or(-1);
                let message = err_obj
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown CDP error")
                    .to_string();
                let _ = tx.send(Err(CdpError::Protocol { code, message }));
            } else {
                let result = obj.remove("result").unwrap_or_else(|| json!({}));
                let _ = tx.send(Ok(result));
            }
        }
        return;
    }

    if let Some(method) = obj.get("method").and_then(Value::as_str).map(str::to_string) {
        let session_id = obj
            .get("sessionId")
            .and_then(Value::as_str)
            .map(str::to_string);
        let params = obj.remove("params").unwrap_or_else(|| json!({}));

        if method == "Target.detachedFromTarget" {
            if let Some(sid) = params.get("sessionId").and_then(Value::as_str) {
                client.detached_sessions.lock().await.insert(sid.to_string());
            }
        } else if method == "Target.targetCrashed" {
            if let Some(sid) = &session_id {
                client.detached_sessions.lock().await.insert(sid.clone());
            }
        }

        let _ = client.events_tx.send(CdpEvent {
            session_id,
            method,
            params,
        });
    }
}

#[derive(Clone)]
pub struct CdpSession {
    pub client: Arc<CdpClient>,
    pub target_id: String,
    pub session_id: String,
}

impl CdpSession {
    pub async fn is_closed(&self) -> bool {
        self.client.is_session_detached(&self.session_id).await
    }

    pub async fn call(&self, method: &str, params: Value) -> Result<Value, CdpError> {
        self.client
            .call(Some(&self.session_id), method, params)
            .await
    }

    pub async fn page_enable(&self) -> Result<(), CdpError> {
        self.call("Page.enable", json!({})).await?;
        Ok(())
    }

    pub async fn runtime_enable(&self) -> Result<(), CdpError> {
        self.call("Runtime.enable", json!({})).await?;
        Ok(())
    }

    pub async fn get_frame_tree(&self) -> Result<String, CdpError> {
        let res = self.call("Page.getFrameTree", json!({})).await?;
        res.get("frameTree")
            .and_then(|ft| ft.get("frame"))
            .and_then(|f| f.get("id"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| CdpError::InvalidResponse("Page.getFrameTree missing frame id".into()))
    }

    pub async fn add_script_to_evaluate_on_new_document(
        &self,
        source: &str,
    ) -> Result<String, CdpError> {
        let res = self
            .call(
                "Page.addScriptToEvaluateOnNewDocument",
                json!({ "source": source }),
            )
            .await?;
        Ok(res
            .get("identifier")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string())
    }

    pub async fn navigate(&self, url: &str) -> Result<(), CdpError> {
        let mut events = self.client.subscribe();
        let res = self.call("Page.navigate", json!({ "url": url })).await?;
        if let Some(error_text) = res.get("errorText").and_then(Value::as_str) {
            return Err(CdpError::Protocol {
                code: -1,
                message: format!("navigation to '{url}' failed: {error_text}"),
            });
        }
        let main_frame = res
            .get("frameId")
            .and_then(Value::as_str)
            .map(str::to_string);

        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(CdpError::Timeout(format!(
                    "Page.navigate to '{url}' timed out waiting for load"
                )));
            }
            match tokio::time::timeout(remaining, events.recv()).await {
                Ok(Ok(ev)) => {
                    if ev.session_id.as_deref() == Some(self.session_id.as_str()) {
                        if ev.method == "Page.loadEventFired" {
                            return Ok(());
                        }
                        if ev.method == "Page.frameStoppedLoading" {
                            if let Some(fid) = &main_frame {
                                if ev.params.get("frameId").and_then(Value::as_str) == Some(fid) {
                                    return Ok(());
                                }
                            }
                        }
                        if ev.method == "Target.targetCrashed" {
                            return Err(CdpError::Disconnected(
                                "page crashed during navigation".to_string(),
                            ));
                        }
                    } else if ev.method == "Target.detachedFromTarget"
                        && ev.params.get("sessionId").and_then(Value::as_str)
                            == Some(self.session_id.as_str())
                    {
                        return Err(CdpError::Disconnected(
                            "target detached during navigation".to_string(),
                        ));
                    }
                }
                Ok(Err(broadcast::error::RecvError::Lagged(_))) => {
                    // Check readyState in case load fired while lagged.
                    if let Ok(Value::String(state)) = self.evaluate("document.readyState").await {
                        if state == "complete" {
                            return Ok(());
                        }
                    }
                }
                Ok(Err(broadcast::error::RecvError::Closed)) => {
                    return Err(CdpError::Disconnected(
                        "CDP event stream closed during navigation".to_string(),
                    ));
                }
                Err(_) => {
                    return Err(CdpError::Timeout(format!(
                        "Page.navigate to '{url}' timed out waiting for load"
                    )));
                }
            }
        }
    }

    pub async fn set_document_content(&self, frame_id: &str, html: &str) -> Result<(), CdpError> {
        self.call(
            "Page.setDocumentContent",
            json!({ "frameId": frame_id, "html": html }),
        )
        .await?;
        Ok(())
    }

    pub async fn set_device_metrics_override(
        &self,
        width: u32,
        height: u32,
        device_scale_factor: f64,
        mobile: bool,
    ) -> Result<(), CdpError> {
        self.call(
            "Emulation.setDeviceMetricsOverride",
            json!({
                "width": width,
                "height": height,
                "deviceScaleFactor": device_scale_factor,
                "mobile": mobile,
            }),
        )
        .await?;
        Ok(())
    }

    pub async fn set_default_background_color_override(
        &self,
        color: Option<(u8, u8, u8, f64)>,
    ) -> Result<(), CdpError> {
        let params = match color {
            Some((r, g, b, a)) => json!({ "color": { "r": r, "g": g, "b": b, "a": a } }),
            None => json!({}),
        };
        self.call("Emulation.setDefaultBackgroundColorOverride", params)
            .await?;
        Ok(())
    }

    pub async fn set_emulated_media_reduced_motion(&self, reduce: bool) -> Result<(), CdpError> {
        let features = if reduce {
            json!([{ "name": "prefers-reduced-motion", "value": "reduce" }])
        } else {
            json!([])
        };
        self.call("Emulation.setEmulatedMedia", json!({ "features": features }))
            .await?;
        Ok(())
    }

    pub async fn capture_screenshot(
        &self,
        clip: Option<ViewportClip>,
    ) -> Result<Vec<u8>, CdpError> {
        let mut params = serde_json::Map::new();
        params.insert("format".to_string(), json!("png"));
        params.insert("captureBeyondViewport".to_string(), json!(true));
        params.insert("fromSurface".to_string(), json!(true));
        if let Some(c) = clip {
            params.insert("clip".to_string(), json!(c));
        }
        let res = self
            .call("Page.captureScreenshot", Value::Object(params))
            .await?;
        let data = res
            .get("data")
            .and_then(Value::as_str)
            .ok_or_else(|| CdpError::InvalidResponse("Page.captureScreenshot missing data".into()))?;
        base64_decode(data).map_err(CdpError::from)
    }

    pub async fn print_to_pdf(
        &self,
        paper_width_in: f64,
        paper_height_in: f64,
        scale: f64,
    ) -> Result<Vec<u8>, CdpError> {
        let res = self
            .call(
                "Page.printToPDF",
                json!({
                    "paperWidth": paper_width_in,
                    "paperHeight": paper_height_in,
                    "scale": scale,
                    "printBackground": true,
                    "marginTop": 0.0,
                    "marginBottom": 0.0,
                    "marginLeft": 0.0,
                    "marginRight": 0.0,
                    "preferCSSPageSize": false,
                }),
            )
            .await?;
        let data = res
            .get("data")
            .and_then(Value::as_str)
            .ok_or_else(|| CdpError::InvalidResponse("Page.printToPDF missing data".into()))?;
        base64_decode(data).map_err(CdpError::from)
    }

    pub async fn evaluate(&self, expression: &str) -> Result<Value, CdpError> {
        let res = self
            .call(
                "Runtime.evaluate",
                json!({
                    "expression": expression,
                    "awaitPromise": true,
                    "returnByValue": true,
                }),
            )
            .await?;
        if let Some(exc) = res.get("exceptionDetails") {
            let description = exc
                .get("exception")
                .and_then(|e| e.get("description"))
                .and_then(Value::as_str)
                .or_else(|| {
                    exc.get("exception")
                        .and_then(|e| e.get("value"))
                        .and_then(Value::as_str)
                })
                .or_else(|| exc.get("text").and_then(Value::as_str))
                .unwrap_or("JavaScript exception");
            return Err(CdpError::Js(description.to_string()));
        }
        let result = res
            .get("result")
            .ok_or_else(|| CdpError::InvalidResponse("Runtime.evaluate missing result".into()))?;
        if result.get("type").and_then(Value::as_str) == Some("undefined") {
            return Ok(Value::Null);
        }
        Ok(result.get("value").cloned().unwrap_or(Value::Null))
    }

    pub async fn wait_for_function(
        &self,
        expression: &str,
        timeout: Duration,
    ) -> Result<(), CdpError> {
        let deadline = Instant::now() + timeout;
        let wrapped = format!("Boolean(({expression}))");
        loop {
            match self.evaluate(&wrapped).await {
                Ok(Value::Bool(true)) => return Ok(()),
                Ok(_) => {}
                Err(CdpError::Disconnected(msg)) => return Err(CdpError::Disconnected(msg)),
                Err(CdpError::Ws(e)) => return Err(CdpError::Ws(e)),
                Err(_) => {}
            }
            if Instant::now() >= deadline {
                return Err(CdpError::Timeout(format!(
                    "timed out waiting for predicate: {expression}"
                )));
            }
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    }

    pub async fn close(self) -> Result<(), CdpError> {
        self.client.close_target(&self.target_id).await
    }
}
