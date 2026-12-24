use std::cell::OnceCell;
use std::error::Error;
use std::fs;
use std::io::Read;
use std::path::Path;
use std::thread;
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use ureq::Agent;
use ureq::http::{Method, Request, StatusCode, Uri};
use ureq::tls::{RootCerts, TlsConfig};

use crate::account::{Account, AccountPlan};
use crate::node::Object;
use crate::tools::{ToolHost, ToolSession, Tools, hex};

/// The oldest editide API the fixtures pass on.
const MINIMUM: [u32; 3] = [1, 0, 7];

const PPTX_TYPE: &str = "application/vnd.openxmlformats-officedocument.presentationml.presentation";

const THROTTLED: Duration = Duration::from_secs(5 * 60);

const PAUSE: Duration = Duration::from_secs(1);

const TRANSIENT_RETRIES: u32 = 3;

/// editide's tools on its API: a deck is uploaded once, each call names it, and saving downloads it. editide bills the
/// slides an export writes. Sessions are left to expire.
pub struct EditideTools {
    agent: Agent,
    /// The API's address, ending in a slash.
    base: String,
    key: String,
    wait: Box<dyn Fn(Duration)>,
    version: OnceCell<String>,
}

/// A request to send, and to send again on a retry.
struct Call<'a> {
    method: Method,
    route: String,
    body: Option<(String, Vec<u8>)>,
    doing: String,
    tool: Option<&'a str>,
    /// Whether to retry on 5xx and transport failures. A throttled call is retried regardless, as it did nothing.
    retry: bool,
}

struct Answer {
    status: StatusCode,
    body: Vec<u8>,
}

impl EditideTools {
    pub fn new(url: &str, key: &str, wait: Box<dyn Fn(Duration)>) -> Result<Self, String> {
        // A followed redirect would carry the key to wherever it points.
        let agent = Agent::config_builder()
            .tls_config(TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build())
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(5 * 60)))
            .user_agent(concat!("Pintura/", env!("CARGO_PKG_VERSION")))
            .build()
            .new_agent();
        Ok(Self { agent, base: Self::address(url)?, key: key.to_string(), wait, version: OnceCell::new() })
    }

    pub fn connect(url: &str) -> Result<Self, String> {
        let key = Account::default_account().key().ok_or_else(|| {
            format!(
                "exporting, importing, and diffing a deck run on editide: sign in with `pintura --login`, or set {}",
                Account::KEY_VARIABLE
            )
        })?;
        Self::connect_with(url, &key)
    }

    pub fn connect_with(url: &str, key: &str) -> Result<Self, String> {
        Self::new(url, key, Box::new(thread::sleep))
    }

    /// The API's address, refused unless it's https, or http on this machine for testing, since the key goes with every
    /// call.
    pub fn address(url: &str) -> Result<String, String> {
        let refused = || {
            format!(
                "{url} isn't an https address, so the API key would travel to it unencrypted; set EDITIDE_URL to one, \
                 or to http://localhost for testing"
            )
        };
        let uri: Uri = url.parse().map_err(|_| refused())?;
        let host = uri.host().unwrap_or_default().to_ascii_lowercase();
        let local =
            host == "localhost" || host == "[::1]" || host.parse().is_ok_and(|ip: std::net::Ipv4Addr| ip.is_loopback());
        let scheme = uri.scheme_str().unwrap_or_default();
        if host.is_empty() || !(scheme == "https" || scheme == "http" && local) {
            return Err(refused());
        }
        let port = match (scheme, uri.port_u16()) {
            (_, None) | ("https", Some(443)) | ("http", Some(80)) => String::new(),
            (_, Some(port)) => format!(":{port}"),
        };
        let folder = uri.path().rfind('/').map_or("/", |slash| &uri.path()[..=slash]);
        Ok(format!("{scheme}://{host}{port}{folder}"))
    }

    /// The key's plan, as `whoami` answers it.
    pub fn plan(&self) -> Result<AccountPlan, String> {
        let answer = self.send(&Call::get("api/auth/whoami", "checking your plan"))?;
        let text = |key: &str| answer[key].as_str().unwrap_or_default().to_string();
        Ok(AccountPlan {
            product: text("product"),
            tier: text("tier"),
            slides_used: answer["slides_delivered_this_period"].as_i64().unwrap_or(0),
            slides_included: answer["tier_definition"]["monthly_slides_included"].as_i64().unwrap_or(0),
        })
    }

    /// The API's version, refusing one older than [`MINIMUM`].
    fn checked(&self) -> Result<&str, String> {
        if let Some(version) = self.version.get() {
            return Ok(version);
        }
        let answer = self.send(&Call::get("version", "asking editide's version"))?;
        let reported = answer["version"].as_str().unwrap_or_default();
        let numbers: Option<Vec<u32>> =
            reported.split('-').next().unwrap_or_default().split('.').map(|part| part.parse().ok()).collect();
        if numbers.is_none_or(|numbers| numbers.len() < 2 || numbers.as_slice() < MINIMUM.as_slice()) {
            let [major, minor, patch] = MINIMUM;
            return Err(format!(
                "editide at {} runs version {reported}, older than the {major}.{minor}.{patch} this Pintura needs",
                self.base
            ));
        }
        Ok(self.version.get_or_init(|| reported.to_string()))
    }

    /// Sends a request and answers its JSON body.
    fn send(&self, call: &Call) -> Result<Value, String> {
        let answer = self.raw(call)?;
        match answer.json() {
            Some(json) if answer.status.is_success() => Ok(json),
            json => Err(failure(answer.status, json.as_ref(), &answer.body, &call.doing, call.tool)),
        }
    }

    /// Sends a request, retrying while editide throttles, for up to five minutes, and on the failures `call` allows.
    fn raw(&self, call: &Call) -> Result<Answer, String> {
        let mut waited = Duration::ZERO;
        let mut transient = 0;
        loop {
            let again = call.retry && transient < TRANSIENT_RETRIES;
            match self.once(call) {
                Err(_) if again => {}
                Err(error) => {
                    return Err(format!("{} failed: couldn't reach editide at {} ({error})", call.doing, self.base));
                }
                Ok((answer, retry_after)) => {
                    if answer.status == StatusCode::TOO_MANY_REQUESTS {
                        let delay = retry_after.unwrap_or(PAUSE).max(PAUSE);
                        if waited + delay <= THROTTLED {
                            (self.wait)(delay);
                            waited += delay;
                            continue;
                        }
                    }
                    if !(again && answer.status.is_server_error()) {
                        return Ok(answer);
                    }
                }
            }
            (self.wait)(PAUSE * (1 << transient));
            transient += 1;
        }
    }

    fn once(&self, call: &Call) -> Result<(Answer, Option<Duration>), Box<dyn Error>> {
        let request = Request::builder()
            .method(&call.method)
            .uri(format!("{}{}", self.base, call.route))
            .header("X-Api-Key", &self.key);
        let mut response = match &call.body {
            Some((kind, bytes)) => self.agent.run(request.header("Content-Type", kind).body(bytes.as_slice())?)?,
            None => self.agent.run(request.body(())?)?,
        };
        let retry_after = response.headers().get("Retry-After").and_then(|value| delay(value.to_str().ok()?));
        let mut body = Vec::new();
        response.body_mut().as_reader().read_to_end(&mut body)?;
        Ok((Answer { status: response.status(), body }, retry_after))
    }
}

impl ToolHost for EditideTools {
    fn version(&self) -> Result<String, String> {
        Ok(format!("{} {}", self.base, self.checked()?))
    }

    /// The API keeps 25 attachments a presentation.
    fn most_pictures(&self) -> Option<usize> {
        Some(25)
    }

    fn open<'a>(&'a self, deck: &Path) -> Result<Box<dyn ToolSession + 'a>, String> {
        self.checked()?;
        let answer = self.send(&Call::upload("api/presentations", deck, PPTX_TYPE, "uploading the deck")?)?;
        Ok(Box::new(Session { editide: self, id: named(&answer, "file_id", "uploading the deck")? }))
    }
}

impl Call<'_> {
    fn get(route: &str, doing: &str) -> Self {
        Self {
            method: Method::GET,
            route: route.to_string(),
            body: None,
            doing: doing.to_string(),
            tool: None,
            retry: true,
        }
    }

    fn upload(route: &str, file: &Path, kind: &str, doing: &str) -> Result<Self, String> {
        let bytes = fs::read(file).map_err(|error| format!("{}: {error}", file.display()))?;
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        Ok(Self {
            method: Method::POST,
            route: route.to_string(),
            body: Some(form(&name, kind, &bytes)),
            doing: doing.to_string(),
            tool: None,
            retry: true,
        })
    }
}

impl Answer {
    fn json(&self) -> Option<Value> {
        serde_json::from_slice(&self.body).ok().filter(|json: &Value| !json.is_null())
    }
}

struct Session<'a> {
    editide: &'a EditideTools,
    id: String,
}

impl Tools for Session<'_> {
    fn call(&self, tool: &str, mut input: Object) -> Result<Value, String> {
        input.insert("presentation_id".to_string(), json!(self.id));
        let doing = format!("calling {tool}");
        let answer = self.editide.send(&Call {
            method: Method::POST,
            route: format!("api/tools/{tool}"),
            body: Some(("application/json; charset=utf-8".to_string(), Value::Object(input).to_string().into_bytes())),
            doing: doing.clone(),
            tool: Some(tool),
            retry: safe_to_repeat(tool),
        })?;
        if answer["success"] != true {
            return Err(failure(StatusCode::OK, Some(&answer), &[], &doing, Some(tool)));
        }
        data(answer).map_err(|error| format!("{tool} failed: {error}"))
    }
}

impl ToolSession for Session<'_> {
    fn attach(&self, picture: &Path) -> Result<String, String> {
        let route = format!("api/presentations/{}/attachments", self.id);
        let doing = format!("uploading {}", picture.file_name().unwrap_or_default().to_string_lossy());
        let answer = self.editide.send(&Call::upload(&route, picture, "application/octet-stream", &doing)?)?;
        named(&answer, "attachment_id", &doing)
    }

    fn save(&self, output: &Path) -> Result<(), String> {
        let call = Call::get(&format!("api/presentations/{}", self.id), "downloading the deck");
        let answer = self.editide.raw(&call)?;
        if !answer.status.is_success() {
            return Err(failure(answer.status, answer.json().as_ref(), &answer.body, &call.doing, None));
        }
        fs::write(output, &answer.body).map_err(|error| format!("{}: {error}", output.display()))
    }
}

/// Whether repeating a tool call after a transient failure leaves the deck in the same state.
fn safe_to_repeat(tool: &str) -> bool {
    tool.starts_with("read_") || tool.starts_with("list_") || matches!(tool, "edit_theme" | "edit_sections")
}

fn named(answer: &Value, key: &str, doing: &str) -> Result<String, String> {
    answer[key].as_str().map(str::to_string).ok_or_else(|| format!("{doing} failed: editide answered no {key}"))
}

/// The wait `Retry-After` asks for, in seconds or as a date.
fn delay(retry_after: &str) -> Option<Duration> {
    if let Ok(seconds) = retry_after.trim().parse() {
        return Some(Duration::from_secs(seconds));
    }
    let until = DateTime::parse_from_rfc2822(retry_after.trim()).ok()?;
    Some((until.with_timezone(&Utc) - Utc::now()).to_std().unwrap_or(Duration::ZERO))
}

/// A multipart form of one file, as its content type and body.
fn form(name: &str, kind: &str, bytes: &[u8]) -> (String, Vec<u8>) {
    // Drawn from the content, so a retry sends the same body, and the content can't hold it by chance.
    let boundary = format!("pintura-{}", &hex(&Sha256::digest(bytes))[..32]);
    let name = name.replace('"', "%22").replace('\r', "%0D").replace('\n', "%0A");
    let mut body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\n\
         Content-Type: {kind}\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

/// The API's `data`, or its `message` when it has none: JSON when it reads as JSON, text otherwise.
fn data(mut answer: Value) -> Result<Value, String> {
    let data = answer["data"].take();
    if !data.is_null() && !data.is_string() {
        return Ok(data);
    }
    let text = data.as_str().or(answer["message"].as_str()).unwrap_or_default().trim();
    if text.starts_with(['{', '[']) {
        serde_json::from_str(text).map_err(|error| error.to_string())
    } else {
        Ok(json!(text))
    }
}

fn failure(status: StatusCode, json: Option<&Value>, body: &[u8], doing: &str, tool: Option<&str>) -> String {
    let told = json.and_then(|json| json["error"].as_str().or(json["message"].as_str()));
    let text = String::from_utf8_lossy(body);
    // An HTML page in place of the API's JSON says no more than its status's name.
    let said = told.unwrap_or(match text.trim() {
        page if page.starts_with('<') => status.canonical_reason().unwrap_or_default(),
        text => text,
    });
    let said = said.trim();
    let code = status.as_u16();
    match (status, tool) {
        (StatusCode::BAD_REQUEST | StatusCode::NOT_FOUND | StatusCode::OK, Some(tool)) => {
            format!("{tool} failed: {said}")
        }
        (StatusCode::UNAUTHORIZED, _) => format!(
            "{doing} failed: editide didn't accept the API key; sign in again with `pintura --login`, or check {}",
            Account::KEY_VARIABLE
        ),
        (StatusCode::PAYMENT_REQUIRED | StatusCode::FORBIDDEN, _) if told.is_some() => {
            format!("{doing} failed: {said}")
        }
        (StatusCode::NOT_FOUND, _) => {
            format!("{doing} failed: editide no longer has the deck, as its session expired; try again")
        }
        (StatusCode::TOO_MANY_REQUESTS, _) => {
            format!("{doing} failed: editide is still throttling after {} minutes ({said})", THROTTLED.as_secs() / 60)
        }
        _ if status.is_server_error() => format!("{doing} failed: editide answered {code} ({said}); try again shortly"),
        _ => format!("{doing} failed: editide answered {code} ({said})"),
    }
}
