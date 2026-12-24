use std::fmt;
use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};

const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
const MAX_HANDSHAKE_BYTES: usize = 64 * 1024;
const MAX_FRAME_BYTES: usize = 256 * 1024 * 1024;

#[derive(Debug)]
pub enum WsError {
    Io(io::Error),
    InvalidUrl(String),
    Handshake(String),
    Protocol(String),
    Base64(String),
}

impl fmt::Display for WsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "WebSocket I/O error: {e}"),
            Self::InvalidUrl(msg) => write!(f, "invalid WebSocket URL: {msg}"),
            Self::Handshake(msg) => write!(f, "WebSocket handshake failed: {msg}"),
            Self::Protocol(msg) => write!(f, "WebSocket protocol error: {msg}"),
            Self::Base64(msg) => write!(f, "base64 decode error: {msg}"),
        }
    }
}

impl std::error::Error for WsError {}

impl From<io::Error> for WsError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WsMessage {
    Text(String),
    Binary(Vec<u8>),
    Ping(Vec<u8>),
    Pong(Vec<u8>),
    Close(Option<(u16, String)>),
}

pub struct WsStream {
    reader: WsReader,
    writer: WsWriter,
}

pub struct WsReader {
    stream: OwnedReadHalf,
    buf: Vec<u8>,
    pos: usize,
    frag_opcode: Option<u8>,
    frag_payload: Vec<u8>,
}

pub struct WsWriter {
    stream: OwnedWriteHalf,
}

impl WsStream {
    pub async fn connect(url: &str) -> Result<Self, WsError> {
        let (host, port, host_header, path) = parse_ws_url(url)?;
        let mut stream = TcpStream::connect((host.as_str(), port)).await?;
        let _ = stream.set_nodelay(true);

        let nonce: [u8; 16] = random_bytes();
        let key = base64_encode(&nonce);
        let expected_accept = compute_accept_key(&key);

        let request = format!(
            "GET {path} HTTP/1.1\r\n\
             Host: {host_header}\r\n\
             Upgrade: websocket\r\n\
             Connection: Upgrade\r\n\
             Sec-WebSocket-Key: {key}\r\n\
             Sec-WebSocket-Version: 13\r\n\
             \r\n"
        );
        stream.write_all(request.as_bytes()).await?;
        stream.flush().await?;

        let mut buf = Vec::with_capacity(4096);
        let mut tmp = [0u8; 4096];
        let header_end = loop {
            if let Some(idx) = find_header_end(&buf) {
                break idx;
            }
            if buf.len() >= MAX_HANDSHAKE_BYTES {
                return Err(WsError::Handshake(
                    "HTTP response headers exceeded 64 KiB".to_string(),
                ));
            }
            let n = stream.read(&mut tmp).await?;
            if n == 0 {
                return Err(WsError::Handshake(
                    "EOF before WebSocket handshake completed".to_string(),
                ));
            }
            buf.extend_from_slice(&tmp[..n]);
        };

        let header_bytes = &buf[..header_end];
        let header_text = std::str::from_utf8(header_bytes).map_err(|_| {
            WsError::Handshake("WebSocket handshake headers were not valid UTF-8".to_string())
        })?;
        validate_handshake_headers(header_text, &expected_accept)?;

        let trailing = buf[header_end + 4..].to_vec();
        let (read_half, write_half) = stream.into_split();
        Ok(Self {
            reader: WsReader {
                stream: read_half,
                buf: trailing,
                pos: 0,
                frag_opcode: None,
                frag_payload: Vec::new(),
            },
            writer: WsWriter { stream: write_half },
        })
    }

    pub fn split(self) -> (WsReader, WsWriter) {
        (self.reader, self.writer)
    }

    pub async fn send_text(&mut self, text: &str) -> Result<(), WsError> {
        self.writer.send_text(text).await
    }

    pub async fn send_pong(&mut self, payload: &[u8]) -> Result<(), WsError> {
        self.writer.send_pong(payload).await
    }

    pub async fn send_close(&mut self, code: u16, reason: &str) -> Result<(), WsError> {
        self.writer.send_close(code, reason).await
    }

    pub async fn recv(&mut self) -> Result<Option<WsMessage>, WsError> {
        loop {
            match self.reader.next_message().await? {
                Some(WsMessage::Ping(payload)) => {
                    self.writer.send_pong(&payload).await?;
                }
                other => return Ok(other),
            }
        }
    }
}

impl WsWriter {
    pub async fn send_text(&mut self, text: &str) -> Result<(), WsError> {
        self.write_frame(0x1, text.as_bytes()).await
    }

    pub async fn send_binary(&mut self, data: &[u8]) -> Result<(), WsError> {
        self.write_frame(0x2, data).await
    }

    pub async fn send_ping(&mut self, payload: &[u8]) -> Result<(), WsError> {
        if payload.len() > 125 {
            return Err(WsError::Protocol(
                "control frame payload exceeds 125 bytes".to_string(),
            ));
        }
        self.write_frame(0x9, payload).await
    }

    pub async fn send_pong(&mut self, payload: &[u8]) -> Result<(), WsError> {
        if payload.len() > 125 {
            return Err(WsError::Protocol(
                "control frame payload exceeds 125 bytes".to_string(),
            ));
        }
        self.write_frame(0xA, payload).await
    }

    pub async fn send_close(&mut self, code: u16, reason: &str) -> Result<(), WsError> {
        let reason_bytes = reason.as_bytes();
        let mut payload = Vec::with_capacity(2 + reason_bytes.len().min(123));
        payload.extend_from_slice(&code.to_be_bytes());
        let max_reason = 123.min(reason_bytes.len());
        payload.extend_from_slice(&reason_bytes[..max_reason]);
        self.write_frame(0x8, &payload).await
    }

    async fn write_frame(&mut self, opcode: u8, payload: &[u8]) -> Result<(), WsError> {
        let mask: [u8; 4] = random_bytes();
        let len = payload.len();
        let mut frame = Vec::with_capacity(14 + len);
        frame.push(0x80 | (opcode & 0x0F));
        if len < 126 {
            frame.push(0x80 | (len as u8));
        } else if len <= u16::MAX as usize {
            frame.push(0x80 | 126);
            frame.extend_from_slice(&(len as u16).to_be_bytes());
        } else {
            frame.push(0x80 | 127);
            frame.extend_from_slice(&(len as u64).to_be_bytes());
        }
        frame.extend_from_slice(&mask);
        let start = frame.len();
        frame.extend_from_slice(payload);
        for (i, byte) in frame[start..].iter_mut().enumerate() {
            *byte ^= mask[i & 3];
        }
        self.stream.write_all(&frame).await?;
        self.stream.flush().await?;
        Ok(())
    }
}

impl WsReader {
    pub async fn next_message(&mut self) -> Result<Option<WsMessage>, WsError> {
        loop {
            let Some(header) = self.read_exact_opt(2).await? else {
                if self.frag_opcode.is_some() {
                    return Err(WsError::Protocol(
                        "EOF inside fragmented WebSocket message".to_string(),
                    ));
                }
                return Ok(None);
            };
            let b0 = header[0];
            let b1 = header[1];
            let fin = (b0 & 0x80) != 0;
            let rsv = b0 & 0x70;
            if rsv != 0 {
                return Err(WsError::Protocol(format!(
                    "unsupported WebSocket RSV bits: {rsv:#x}"
                )));
            }
            let opcode = b0 & 0x0F;
            let masked = (b1 & 0x80) != 0;
            let len_code = b1 & 0x7F;

            let payload_len: usize = match len_code {
                0..=125 => len_code as usize,
                126 => {
                    let ext = self.read_exact(2).await?;
                    u16::from_be_bytes([ext[0], ext[1]]) as usize
                }
                127 => {
                    let ext = self.read_exact(8).await?;
                    let raw = u64::from_be_bytes([
                        ext[0], ext[1], ext[2], ext[3], ext[4], ext[5], ext[6], ext[7],
                    ]);
                    if raw > MAX_FRAME_BYTES as u64 {
                        return Err(WsError::Protocol(format!(
                            "WebSocket frame length {raw} exceeds maximum {MAX_FRAME_BYTES}"
                        )));
                    }
                    raw as usize
                }
                _ => unreachable!(),
            };

            if payload_len > MAX_FRAME_BYTES {
                return Err(WsError::Protocol(format!(
                    "WebSocket frame length {payload_len} exceeds maximum {MAX_FRAME_BYTES}"
                )));
            }

            let mask_key = if masked {
                let m = self.read_exact(4).await?;
                Some([m[0], m[1], m[2], m[3]])
            } else {
                None
            };

            let mut payload = self.read_exact(payload_len).await?;
            if let Some(mask) = mask_key {
                for (i, byte) in payload.iter_mut().enumerate() {
                    *byte ^= mask[i & 3];
                }
            }

            let is_control = (opcode & 0x08) != 0;
            if is_control {
                if !fin || payload.len() > 125 {
                    return Err(WsError::Protocol(
                        "invalid WebSocket control frame".to_string(),
                    ));
                }
                match opcode {
                    0x8 => {
                        let close = if payload.len() >= 2 {
                            let code = u16::from_be_bytes([payload[0], payload[1]]);
                            let reason = String::from_utf8(payload[2..].to_vec()).map_err(|_| {
                                WsError::Protocol("close reason was not UTF-8".to_string())
                            })?;
                            Some((code, reason))
                        } else if payload.is_empty() {
                            None
                        } else {
                            return Err(WsError::Protocol(
                                "1-byte close frame payload is invalid".to_string(),
                            ));
                        };
                        return Ok(Some(WsMessage::Close(close)));
                    }
                    0x9 => return Ok(Some(WsMessage::Ping(payload))),
                    0xA => return Ok(Some(WsMessage::Pong(payload))),
                    other => {
                        return Err(WsError::Protocol(format!(
                            "unknown WebSocket control opcode {other:#x}"
                        )));
                    }
                }
            }

            match opcode {
                0x1 | 0x2 => {
                    if self.frag_opcode.is_some() {
                        return Err(WsError::Protocol(
                            "unexpected data frame while fragmented message is in progress"
                                .to_string(),
                        ));
                    }
                    if fin {
                        return Ok(Some(decode_data_frame(opcode, payload)?));
                    }
                    self.frag_opcode = Some(opcode);
                    self.frag_payload = payload;
                }
                0x0 => {
                    let Some(start_opcode) = self.frag_opcode else {
                        return Err(WsError::Protocol(
                            "unexpected continuation frame without initial frame".to_string(),
                        ));
                    };
                    if self.frag_payload.len() + payload.len() > MAX_FRAME_BYTES {
                        return Err(WsError::Protocol(
                            "fragmented WebSocket message exceeds maximum size".to_string(),
                        ));
                    }
                    self.frag_payload.extend_from_slice(&payload);
                    if fin {
                        self.frag_opcode = None;
                        let full = std::mem::take(&mut self.frag_payload);
                        return Ok(Some(decode_data_frame(start_opcode, full)?));
                    }
                }
                other => {
                    return Err(WsError::Protocol(format!(
                        "unknown WebSocket data opcode {other:#x}"
                    )));
                }
            }
        }
    }

    async fn read_exact_opt(&mut self, n: usize) -> Result<Option<Vec<u8>>, WsError> {
        if n == 0 {
            return Ok(Some(Vec::new()));
        }
        if self.available() == 0 {
            self.compact();
            let read = self.stream.read_buf(&mut self.buf).await?;
            if read == 0 {
                return Ok(None);
            }
        }
        while self.available() < n {
            self.compact();
            let read = self.stream.read_buf(&mut self.buf).await?;
            if read == 0 {
                return Err(WsError::Protocol(
                    "unexpected EOF reading WebSocket frame".to_string(),
                ));
            }
        }
        let out = self.buf[self.pos..self.pos + n].to_vec();
        self.pos += n;
        Ok(Some(out))
    }

    async fn read_exact(&mut self, n: usize) -> Result<Vec<u8>, WsError> {
        if n == 0 {
            return Ok(Vec::new());
        }
        while self.available() < n {
            self.compact();
            let read = self.stream.read_buf(&mut self.buf).await?;
            if read == 0 {
                return Err(WsError::Protocol(
                    "unexpected EOF reading WebSocket frame".to_string(),
                ));
            }
        }
        let out = self.buf[self.pos..self.pos + n].to_vec();
        self.pos += n;
        Ok(out)
    }

    fn available(&self) -> usize {
        self.buf.len().saturating_sub(self.pos)
    }

    fn compact(&mut self) {
        if self.pos > 0 {
            if self.pos >= self.buf.len() {
                self.buf.clear();
            } else {
                self.buf.copy_within(self.pos.., 0);
                self.buf.truncate(self.buf.len() - self.pos);
            }
            self.pos = 0;
        }
    }
}

fn decode_data_frame(opcode: u8, payload: Vec<u8>) -> Result<WsMessage, WsError> {
    match opcode {
        0x1 => {
            let text = String::from_utf8(payload)
                .map_err(|_| WsError::Protocol("text frame was not valid UTF-8".to_string()))?;
            Ok(WsMessage::Text(text))
        }
        0x2 => Ok(WsMessage::Binary(payload)),
        _ => unreachable!(),
    }
}

fn parse_ws_url(url: &str) -> Result<(String, u16, String, String), WsError> {
    let rest = url
        .strip_prefix("ws://")
        .ok_or_else(|| WsError::InvalidUrl(format!("expected ws:// scheme in '{url}'")))?;
    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if authority.is_empty() {
        return Err(WsError::InvalidUrl(format!("missing host in '{url}'")));
    }
    let (host, port) = if let Some(after_bracket) = authority.strip_prefix('[') {
        let end = after_bracket
            .find(']')
            .ok_or_else(|| WsError::InvalidUrl(format!("unclosed IPv6 host in '{url}'")))?;
        let host = &after_bracket[..end];
        let port_part = &after_bracket[end + 1..];
        let port = if let Some(p) = port_part.strip_prefix(':') {
            p.parse::<u16>()
                .map_err(|_| WsError::InvalidUrl(format!("invalid port in '{url}'")))?
        } else if port_part.is_empty() {
            80
        } else {
            return Err(WsError::InvalidUrl(format!("invalid authority in '{url}'")));
        };
        (host.to_string(), port)
    } else if let Some((h, p)) = authority.rsplit_once(':') {
        let port = p
            .parse::<u16>()
            .map_err(|_| WsError::InvalidUrl(format!("invalid port in '{url}'")))?;
        (h.to_string(), port)
    } else {
        (authority.to_string(), 80)
    };
    Ok((host, port, authority.to_string(), path.to_string()))
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn validate_handshake_headers(header_text: &str, expected_accept: &str) -> Result<(), WsError> {
    let mut lines = header_text.split("\r\n");
    let status_line = lines
        .next()
        .ok_or_else(|| WsError::Handshake("empty HTTP response".to_string()))?;
    let mut parts = status_line.split_whitespace();
    let version = parts.next().unwrap_or("");
    let status = parts.next().unwrap_or("");
    if (!version.eq_ignore_ascii_case("HTTP/1.1") && !version.eq_ignore_ascii_case("HTTP/1.0"))
        || status != "101"
    {
        return Err(WsError::Handshake(format!(
            "expected 101 Switching Protocols, got '{status_line}'"
        )));
    }

    let mut upgrade_ok = false;
    let mut connection_ok = false;
    let mut accept_value: Option<String> = None;

    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            let name_lc = name.trim().to_ascii_lowercase();
            let val = value.trim();
            match name_lc.as_str() {
                "upgrade" => {
                    if val
                        .split(',')
                        .any(|t| t.trim().eq_ignore_ascii_case("websocket"))
                    {
                        upgrade_ok = true;
                    }
                }
                "connection" => {
                    if val
                        .split(',')
                        .any(|t| t.trim().eq_ignore_ascii_case("upgrade"))
                    {
                        connection_ok = true;
                    }
                }
                "sec-websocket-accept" => {
                    accept_value = Some(val.to_string());
                }
                _ => {}
            }
        }
    }

    if !upgrade_ok {
        return Err(WsError::Handshake(
            "missing Upgrade: websocket header".to_string(),
        ));
    }
    if !connection_ok {
        return Err(WsError::Handshake(
            "missing Connection: Upgrade header".to_string(),
        ));
    }
    match accept_value {
        Some(actual) if actual == expected_accept => Ok(()),
        Some(actual) => Err(WsError::Handshake(format!(
            "Sec-WebSocket-Accept mismatch: expected '{expected_accept}', got '{actual}'"
        ))),
        None => Err(WsError::Handshake(
            "missing Sec-WebSocket-Accept header".to_string(),
        )),
    }
}

pub fn compute_accept_key(sec_websocket_key: &str) -> String {
    let mut input = Vec::with_capacity(sec_websocket_key.len() + WS_GUID.len());
    input.extend_from_slice(sec_websocket_key.as_bytes());
    input.extend_from_slice(WS_GUID.as_bytes());
    let digest = sha1(&input);
    base64_encode(&digest)
}

pub fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h0: u32 = 0x67452301;
    let mut h1: u32 = 0xEFCDAB89;
    let mut h2: u32 = 0x98BADCFE;
    let mut h3: u32 = 0x10325476;
    let mut h4: u32 = 0xC3D2E1F0;

    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }

        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }

        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    let mut out = [0u8; 20];
    out[0..4].copy_from_slice(&h0.to_be_bytes());
    out[4..8].copy_from_slice(&h1.to_be_bytes());
    out[8..12].copy_from_slice(&h2.to_be_bytes());
    out[12..16].copy_from_slice(&h3.to_be_bytes());
    out[16..20].copy_from_slice(&h4.to_be_bytes());
    out
}

pub fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as usize;
        let b1 = chunk.get(1).copied().unwrap_or(0) as usize;
        let b2 = chunk.get(2).copied().unwrap_or(0) as usize;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[(triple >> 18) & 0x3F] as char);
        out.push(TABLE[(triple >> 12) & 0x3F] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(triple >> 6) & 0x3F] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[triple & 0x3F] as char
        } else {
            '='
        });
    }
    out
}

pub fn base64_decode(input: &str) -> Result<Vec<u8>, WsError> {
    let clean: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if clean.len() % 4 != 0 {
        return Err(WsError::Base64(format!(
            "invalid base64 length {}",
            clean.len()
        )));
    }
    if clean.is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::with_capacity((clean.len() / 4) * 3);
    for (idx, chunk) in clean.chunks_exact(4).enumerate() {
        let is_last = idx + 1 == clean.len() / 4;
        let v0 = decode_b64_char(chunk[0])?;
        let v1 = decode_b64_char(chunk[1])?;
        let pad2 = chunk[2] == b'=';
        let pad3 = chunk[3] == b'=';
        if (pad2 && !pad3) || ((pad2 || pad3) && !is_last) {
            return Err(WsError::Base64("invalid base64 padding".to_string()));
        }
        let v2 = if pad2 { 0 } else { decode_b64_char(chunk[2])? };
        let v3 = if pad3 { 0 } else { decode_b64_char(chunk[3])? };
        let triple = ((v0 as u32) << 18) | ((v1 as u32) << 12) | ((v2 as u32) << 6) | (v3 as u32);
        out.push((triple >> 16) as u8);
        if !pad2 {
            out.push(((triple >> 8) & 0xFF) as u8);
        }
        if !pad3 {
            out.push((triple & 0xFF) as u8);
        }
    }
    Ok(out)
}

fn decode_b64_char(b: u8) -> Result<u8, WsError> {
    match b {
        b'A'..=b'Z' => Ok(b - b'A'),
        b'a'..=b'z' => Ok(b - b'a' + 26),
        b'0'..=b'9' => Ok(b - b'0' + 52),
        b'+' => Ok(62),
        b'/' => Ok(63),
        other => Err(WsError::Base64(format!(
            "unexpected base64 byte {other:#x}"
        ))),
    }
}

fn random_bytes<const N: usize>() -> [u8; N] {
    #[cfg(unix)]
    {
        use std::io::Read;
        if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
            let mut buf = [0u8; N];
            if f.read_exact(&mut buf).is_ok() {
                return buf;
            }
        }
    }
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64;
    let mut state = now ^ ((std::process::id() as u64) << 32) ^ COUNTER.fetch_add(1, Ordering::Relaxed);
    let mut out = [0u8; N];
    for chunk in out.chunks_mut(8) {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        let bytes = z.to_le_bytes();
        for (dst, src) in chunk.iter_mut().zip(bytes.iter()) {
            *dst = *src;
        }
    }
    out
}
