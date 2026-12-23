use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::time::Duration;

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use pintura_edit::{Checks, Finding, FontSetting};
use pintura_loader::{load_at_revision, load_presentation};
use pintura_model::{Presentation, Revisions, SlideSelection, Temporary, full_path, json};
use pintura_scene::Measurement;
use pintura_server::{HeadlessServer, InstanceRegistry};
use serde::Serialize;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

use crate::cli::{CommandLineOptions, HeadlessCommand};
use crate::inspection::HeadlessRunner;

const QUERY_COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CheckReport {
    errors: usize,
    warnings: usize,
    findings: Vec<Finding>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CheckDiffReport {
    since: String,
    errors: usize,
    warnings: usize,
    findings: Vec<Finding>,
    gone: Vec<Finding>,
}

/// `--screenshot` and `--check`, which need the slides drawn. A server already running the
/// presentation lends its headless browser; otherwise a headless server is started, and kept
/// for the next command.
pub struct BrowserCommands;

impl BrowserCommands {
    // Long enough for the first run to start Chromium.
    pub const TIMEOUT: Duration = Duration::from_secs(600);

    pub fn run(
        root: &Path,
        options: &CommandLineOptions,
        registry: &InstanceRegistry,
        output: &mut dyn Write,
    ) -> Result<i32, String> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        runtime.block_on(Self::run_async(root, options, registry, output))
    }

    pub async fn run_async(
        root: &Path,
        options: &CommandLineOptions,
        registry: &InstanceRegistry,
        output: &mut dyn Write,
    ) -> Result<i32, String> {
        if options.command == Some(HeadlessCommand::Check) {
            if let Some(revision) = options.revision.as_deref() {
                return Self::check_since(root, revision, options, registry, output).await;
            }
        }

        let presentation = match load_presentation(root, None, None, None) {
            Ok(p) => p,
            Err(err) if options.command == Some(HeadlessCommand::Check) => {
                return report(&[Finding::from_load_error(&err, "presentation")], options.json, output);
            }
            Err(err) => return Err(err.to_string()),
        };

        if options
            .revision
            .as_deref()
            .is_some_and(|r| r.contains(".."))
        {
            return Err(
                "--screenshot --diff draws a revision beside the working tree, so it takes one revision rather than two"
                    .to_string(),
            );
        }

        let mut slide = options.slide.clone();
        // A slide the change removed is only in the revision, which the page answers for.
        if options.command == Some(HeadlessCommand::Screenshot) {
            let raw = slide.as_deref().ok_or("slide argument missing")?;
            if raw != "all" && raw != "theme" {
                slide = Some(if options.revision.is_none() {
                    HeadlessRunner::find_slide(&presentation, raw)?.id.clone()
                } else {
                    HeadlessRunner::slide_named(&presentation, raw)
                        .map(|s| s.id.clone())
                        .unwrap_or_else(|| raw.to_string())
                });
            }
        }

        let url = HeadlessServer::find(root, registry)
            .await
            .map_err(|e| e.to_string())?;
        let client = BrowserClient::new(url, Self::TIMEOUT);

        match options.command {
            Some(HeadlessCommand::Screenshot) => {
                Self::screenshot(
                    &client,
                    root,
                    slide.as_deref().ok_or("slide argument missing")?,
                    options.revision.as_deref(),
                    options.output.as_deref(),
                    output,
                )
                .await
            }
            _ => Self::check(&client, &presentation, options, output).await,
        }
    }

    async fn screenshot(
        client: &BrowserClient,
        root: &Path,
        slide: &str,
        revision: Option<&str>,
        path: Option<&str>,
        output: &mut dyn Write,
    ) -> Result<i32, String> {
        let mut query = format!("slide={}", encode_query(slide));
        if let Some(rev) = revision {
            query.push_str("&base=");
            query.push_str(&encode_query(rev));
        }
        let png = client.get(&format!("api/screenshot?{query}")).await?;

        let out_path = match path {
            Some(p) => full_path(Path::new(p)),
            None => {
                let normalized_root = full_path(root);
                let folder_name = normalized_root
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("deck");
                let file_name = if revision.is_none() {
                    format!("{slide}.png")
                } else {
                    format!("{slide}.diff.png")
                };
                Temporary::folder(&["screenshots", folder_name, &file_name])
            }
        };
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(&out_path, &png).map_err(|e| e.to_string())?;
        writeln!(output, "{}", out_path.display()).map_err(|e| e.to_string())?;
        Ok(0)
    }

    async fn check(
        client: &BrowserClient,
        presentation: &Presentation,
        options: &CommandLineOptions,
        output: &mut dyn Write,
    ) -> Result<i32, String> {
        let measurement = Self::measure(client, "").await?;
        let findings = Checks::all(
            presentation,
            &measurement,
            FontSetting::default_setting(),
            options.export,
        );
        let filtered = named(findings, presentation, options.slides.as_ref())?;
        report(&filtered, options.json, output)
    }

    async fn check_since(
        root: &Path,
        revision: &str,
        options: &CommandLineOptions,
        registry: &InstanceRegistry,
        output: &mut dyn Write,
    ) -> Result<i32, String> {
        let (first, second) = match revision.split_once("..") {
            Some((left, right)) => (if left.is_empty() { "HEAD" } else { left }, Some(right)),
            None => (if revision.is_empty() { "HEAD" } else { revision }, None),
        };
        let mut named_pres: Option<Presentation> = None;

        let before = Self::findings_for_side(
            root,
            Some(first),
            options.export,
            registry,
            &mut named_pres,
        )
        .await?;
        let after = Self::findings_for_side(
            root,
            second,
            options.export,
            registry,
            &mut named_pres,
        )
        .await?;

        let (mut introduced, mut gone) = Checks::since(&before, &after);

        // The working tree names the slides, as the page and --list number them.
        if let Some(only) = options.slides.as_ref() {
            let names = named_pres.or_else(|| load_presentation(root, None, None, None).ok());
            if let Some(names) = names {
                introduced = named(introduced, &names, Some(only))?;
                gone = named(gone, &names, Some(only))?;
            }
        }

        let commit = Revisions::commit(root, first).map_err(|e| e.to_string())?;
        let short = &commit[..commit.len().min(7)];
        let since = format!("{first} ({short})");
        let errors = introduced.iter().filter(|f| f.level == "error").count();
        let warnings = introduced.len() - errors;

        if options.json {
            let payload = CheckDiffReport {
                since,
                errors,
                warnings,
                findings: introduced,
                gone,
            };
            let text = json::to_string(&payload).map_err(|e| e.to_string())?;
            writeln!(output, "{text}").map_err(|e| e.to_string())?;
        } else {
            write_findings(&introduced, output).map_err(|e| e.to_string())?;
            let cleared = if gone.is_empty() {
                String::new()
            } else {
                let word = if gone.len() == 1 {
                    "finding"
                } else {
                    "findings"
                };
                format!("; {} {word} gone", gone.len())
            };
            if introduced.is_empty() {
                writeln!(output, "no findings introduced since {since}{cleared}")
                    .map_err(|e| e.to_string())?;
            } else {
                let err_word = if errors == 1 { "error" } else { "errors" };
                let warn_word = if warnings == 1 { "warning" } else { "warnings" };
                writeln!(
                    output,
                    "{errors} {err_word}, {warnings} {warn_word} introduced since {since}{cleared}"
                )
                .map_err(|e| e.to_string())?;
            }
        }

        Ok(if errors > 0 { 1 } else { 0 })
    }

    async fn findings_for_side(
        root: &Path,
        name: Option<&str>,
        export: bool,
        registry: &InstanceRegistry,
        named_pres: &mut Option<Presentation>,
    ) -> Result<Vec<Finding>, String> {
        let (presentation, query) = match name {
            None => match load_presentation(root, None, None, None) {
                Ok(p) => {
                    *named_pres = Some(p.clone());
                    (p, String::new())
                }
                Err(err) => return Ok(vec![Finding::from_load_error(&err, "presentation")]),
            },
            Some(rev) => {
                let commit = Revisions::commit(root, rev).map_err(|e| e.to_string())?;
                match load_at_revision(root, &commit, None, None) {
                    Ok(p) => (p, format!("?base={commit}")),
                    Err(err) => return Ok(vec![Finding::from_load_error(&err, "presentation")]),
                }
            }
        };

        let url = HeadlessServer::find(root, registry)
            .await
            .map_err(|e| e.to_string())?;
        let client = BrowserClient::new(url, Self::TIMEOUT);
        let measurement = Self::measure(&client, &query).await?;
        Ok(Checks::all(
            &presentation,
            &measurement,
            FontSetting::default_setting(),
            export,
        ))
    }

    async fn measure(client: &BrowserClient, query: &str) -> Result<Measurement, String> {
        let bytes = client.get(&format!("api/measure{query}")).await?;
        serde_json::from_slice::<Measurement>(&bytes).map_err(|e| e.to_string())
    }
}

/// The findings on the slides `only` names, and errors on no slide, which fail the deck whichever
/// slides are named. Every slide is still checked, since consistency compares each with the rest.
fn named(
    findings: Vec<Finding>,
    presentation: &Presentation,
    only: Option<&SlideSelection>,
) -> Result<Vec<Finding>, String> {
    let Some(sel) = only else {
        return Ok(findings);
    };
    let picked: HashSet<String> = presentation
        .named(sel)
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|s| s.id.clone())
        .collect();
    Ok(findings
        .into_iter()
        .filter(|finding| match &finding.slide {
            None => finding.level == "error",
            Some(slide) => picked.contains(slide),
        })
        .collect())
}

/// Exits 1 on errors, as Libreta's `--check` does; warnings alone exit 0.
fn report(findings: &[Finding], json_out: bool, output: &mut dyn Write) -> Result<i32, String> {
    let errors = findings.iter().filter(|f| f.level == "error").count();
    let warnings = findings.len() - errors;
    if json_out {
        let payload = CheckReport {
            errors,
            warnings,
            findings: findings.to_vec(),
        };
        let text = json::to_string(&payload).map_err(|e| e.to_string())?;
        writeln!(output, "{text}").map_err(|e| e.to_string())?;
    } else {
        write_findings(findings, output).map_err(|e| e.to_string())?;
        if findings.is_empty() {
            writeln!(output, "no findings").map_err(|e| e.to_string())?;
        } else {
            let err_word = if errors == 1 { "error" } else { "errors" };
            let warn_word = if warnings == 1 { "warning" } else { "warnings" };
            writeln!(output, "{errors} {err_word}, {warnings} {warn_word}")
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(if errors > 0 { 1 } else { 0 })
}

fn write_findings(findings: &[Finding], output: &mut dyn Write) -> std::io::Result<()> {
    let width = findings
        .iter()
        .map(|f| f.where_at.chars().count())
        .max()
        .unwrap_or(0);
    for finding in findings {
        writeln!(
            output,
            "{:<8} {:<width$}  {finding}",
            finding.level, finding.where_at
        )?;
    }
    Ok(())
}

fn encode_query(value: &str) -> String {
    utf8_percent_encode(value, QUERY_COMPONENT).to_string()
}

pub struct BrowserClient {
    base_url: String,
    host_header: String,
    connect_addr: String,
    base_path: String,
    timeout: Duration,
}

impl BrowserClient {
    pub fn new(base_url: String, timeout: Duration) -> Self {
        let trimmed = base_url.trim_end_matches('/');
        let without_scheme = trimmed
            .strip_prefix("http://")
            .or_else(|| trimmed.strip_prefix("https://"))
            .unwrap_or(trimmed);
        let (authority, base_path) = match without_scheme.find('/') {
            Some(idx) => (&without_scheme[..idx], without_scheme[idx..].to_string()),
            None => (without_scheme, String::new()),
        };
        let connect_addr = if authority.contains(':') {
            authority.to_string()
        } else {
            format!("{authority}:80")
        };
        Self {
            base_url: format!("{trimmed}/"),
            host_header: authority.to_string(),
            connect_addr,
            base_path,
            timeout,
        }
    }

    pub async fn get(&self, path: &str) -> Result<Vec<u8>, String> {
        let rel = path.trim_start_matches('/');
        let request_path = if self.base_path.is_empty() {
            format!("/{rel}")
        } else {
            format!("{}/{rel}", self.base_path.trim_end_matches('/'))
        };

        let (status, body) = tokio::time::timeout(self.timeout, self.get_inner(&request_path))
            .await
            .map_err(|_| {
                format!(
                    "{} timed out after {}s on {path}",
                    self.base_url,
                    self.timeout.as_secs()
                )
            })??;

        if (200..300).contains(&status) {
            return Ok(body);
        }

        let reason = extract_error_reason(&body);
        if !reason.is_empty() {
            return Err(reason);
        }
        Err(format!(
            "{} answered {status} to {path}; restart it if it predates this command.",
            self.base_url
        ))
    }

    async fn get_inner(&self, request_path: &str) -> Result<(u16, Vec<u8>), String> {
        let mut stream = TcpStream::connect(&self.connect_addr)
            .await
            .map_err(|e| format!("failed to connect to {}: {e}", self.base_url))?;
        let req = format!(
            "GET {request_path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
            self.host_header
        );
        stream
            .write_all(req.as_bytes())
            .await
            .map_err(|e| format!("failed to send request to {}: {e}", self.base_url))?;
        stream
            .flush()
            .await
            .map_err(|e| format!("failed to flush request to {}: {e}", self.base_url))?;

        let mut reader = BufReader::new(stream);
        let mut status_line = String::new();
        reader
            .read_line(&mut status_line)
            .await
            .map_err(|e| format!("failed reading response from {}: {e}", self.base_url))?;
        let status: u16 = status_line
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| format!("invalid HTTP response from {}: {status_line}", self.base_url))?;

        let mut content_length: Option<usize> = None;
        let mut chunked = false;
        loop {
            let mut header_line = String::new();
            let n = reader
                .read_line(&mut header_line)
                .await
                .map_err(|e| format!("failed reading headers from {}: {e}", self.base_url))?;
            if n == 0 {
                break;
            }
            let line = header_line.trim_end_matches(['\r', '\n']);
            if line.is_empty() {
                break;
            }
            if let Some((name, value)) = line.split_once(':') {
                if name.eq_ignore_ascii_case("content-length") {
                    content_length = value.trim().parse::<usize>().ok();
                } else if name.eq_ignore_ascii_case("transfer-encoding")
                    && value.to_ascii_lowercase().contains("chunked")
                {
                    chunked = true;
                }
            }
        }

        let body = if chunked {
            read_chunked(&mut reader).await?
        } else if let Some(len) = content_length {
            let mut buf = vec![0u8; len];
            reader
                .read_exact(&mut buf)
                .await
                .map_err(|e| format!("failed reading response body from {}: {e}", self.base_url))?;
            buf
        } else {
            let mut buf = Vec::new();
            reader
                .read_to_end(&mut buf)
                .await
                .map_err(|e| format!("failed reading response body from {}: {e}", self.base_url))?;
            buf
        };

        Ok((status, body))
    }
}

async fn read_chunked<R: AsyncBufReadExt + AsyncReadExt + Unpin>(
    reader: &mut R,
) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    loop {
        let mut size_line = String::new();
        let n = reader
            .read_line(&mut size_line)
            .await
            .map_err(|e| format!("failed reading chunk size: {e}"))?;
        if n == 0 {
            break;
        }
        let size_hex = size_line
            .trim_end_matches(['\r', '\n'])
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let size = usize::from_str_radix(size_hex, 16)
            .map_err(|e| format!("invalid chunk size '{size_hex}': {e}"))?;
        if size == 0 {
            loop {
                let mut trailer = String::new();
                let t = reader
                    .read_line(&mut trailer)
                    .await
                    .map_err(|e| format!("failed reading chunk trailers: {e}"))?;
                if t == 0 || trailer.trim_end_matches(['\r', '\n']).is_empty() {
                    break;
                }
            }
            break;
        }
        let start = out.len();
        out.resize(start + size, 0);
        reader
            .read_exact(&mut out[start..])
            .await
            .map_err(|e| format!("failed reading chunk body: {e}"))?;
        let mut crlf = [0u8; 2];
        reader
            .read_exact(&mut crlf)
            .await
            .map_err(|e| format!("failed reading chunk terminator: {e}"))?;
    }
    Ok(out)
}

fn extract_error_reason(body: &[u8]) -> String {
    if let Ok(serde_json::Value::Object(map)) = serde_json::from_slice::<serde_json::Value>(body) {
        if let Some(err) = map.get("error").and_then(|v| v.as_str()) {
            let trimmed = err.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
        if let Some(detail) = map.get("detail").and_then(|v| v.as_str()) {
            let trimmed = detail.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    String::from_utf8_lossy(body).trim().to_string()
}
