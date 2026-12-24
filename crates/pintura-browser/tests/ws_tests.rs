use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use pintura_browser::{WsMessage, WsStream, base64_decode, base64_encode, compute_accept_key, sha1};

#[test]
fn sha1_and_base64_match_rfc6455_example() {
    // RFC 6455 Section 1.3 test vector
    let key = "dGhlIHNhbXBsZSBub25jZQ==";
    assert_eq!(compute_accept_key(key), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");

    let raw = b"hello pintura";
    let enc = base64_encode(raw);
    assert_eq!(base64_decode(&enc).unwrap(), raw);

    // SHA-1 empty input vector
    let empty_sha = sha1(b"");
    let hex: String = empty_sha.iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(hex, "da39a3ee5e6b4b0d3255bfef95601890afd80709");
}

fn encode_server_frame(fin: bool, opcode: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.push(if fin { 0x80 } else { 0x00 } | (opcode & 0x0F));
    if payload.len() < 126 {
        out.push(payload.len() as u8);
    } else if payload.len() <= u16::MAX as usize {
        out.push(126);
        out.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    } else {
        out.push(127);
        out.extend_from_slice(&(payload.len() as u64).to_be_bytes());
    }
    out.extend_from_slice(payload);
    out
}

async fn read_masked_client_frame<R: AsyncReadExt + Unpin>(reader: &mut R) -> (u8, Vec<u8>) {
    let mut hdr = [0u8; 2];
    reader.read_exact(&mut hdr).await.unwrap();
    assert_ne!(hdr[1] & 0x80, 0, "client frame must be masked");
    let opcode = hdr[0] & 0x0F;
    let len_code = hdr[1] & 0x7F;
    let len = match len_code {
        0..=125 => len_code as usize,
        126 => {
            let mut ext = [0u8; 2];
            reader.read_exact(&mut ext).await.unwrap();
            u16::from_be_bytes(ext) as usize
        }
        127 => {
            let mut ext = [0u8; 8];
            reader.read_exact(&mut ext).await.unwrap();
            u64::from_be_bytes(ext) as usize
        }
        _ => unreachable!(),
    };
    let mut mask = [0u8; 4];
    reader.read_exact(&mut mask).await.unwrap();
    let mut payload = vec![0u8; len];
    reader.read_exact(&mut payload).await.unwrap();
    for (i, b) in payload.iter_mut().enumerate() {
        *b ^= mask[i & 3];
    }
    (opcode, payload)
}

#[tokio::test]
async fn ws_client_retains_trailing_bytes_handles_fragmented_frames_and_interleaved_ping() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server = tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.unwrap();
        let mut req_buf = Vec::new();
        let mut tmp = [0u8; 1024];
        loop {
            let n = sock.read(&mut tmp).await.unwrap();
            assert!(n > 0);
            req_buf.extend_from_slice(&tmp[..n]);
            if req_buf.windows(4).any(|w| w == b"\r\n\r\n") {
                break;
            }
        }
        let req_text = String::from_utf8(req_buf).unwrap();
        let key = req_text
            .lines()
            .find_map(|line| {
                let (k, v) = line.split_once(':')?;
                if k.trim().eq_ignore_ascii_case("sec-websocket-key") {
                    Some(v.trim().to_string())
                } else {
                    None
                }
            })
            .unwrap();
        let accept = compute_accept_key(&key);

        // Concatenate the HTTP 101 response AND the first frame in a single write
        // so the client must retain trailing bytes past \r\n\r\n.
        let mut handshake_and_first = format!(
            "HTTP/1.1 101 Switching Protocols\r\n\
             Upgrade: websocket\r\n\
             Connection: Upgrade\r\n\
             Sec-WebSocket-Accept: {accept}\r\n\r\n"
        )
        .into_bytes();
        handshake_and_first.extend_from_slice(&encode_server_frame(true, 0x1, b"immediate"));
        sock.write_all(&handshake_and_first).await.unwrap();

        // Fragmented text frame with an interleaved Ping control frame in between.
        let mut batch = Vec::new();
        batch.extend_from_slice(&encode_server_frame(false, 0x1, b"hello "));
        batch.extend_from_slice(&encode_server_frame(true, 0x9, b"ping-1"));
        batch.extend_from_slice(&encode_server_frame(true, 0x0, b"world"));
        sock.write_all(&batch).await.unwrap();

        // Expect client's masked Pong("ping-1")
        let (op, pong_payload) = read_masked_client_frame(&mut sock).await;
        assert_eq!(op, 0xA);
        assert_eq!(pong_payload, b"ping-1");

        // Expect client's text echo
        let (op, text_payload) = read_masked_client_frame(&mut sock).await;
        assert_eq!(op, 0x1);
        assert_eq!(text_payload, b"client-msg");

        // Send a 64-bit extended length payload (> 65535 bytes)
        let big = vec![b'x'; 70_000];
        sock.write_all(&encode_server_frame(true, 0x1, &big))
            .await
            .unwrap();

        // Send Close frame
        let mut close_payload = 1000u16.to_be_bytes().to_vec();
        close_payload.extend_from_slice(b"done");
        sock.write_all(&encode_server_frame(true, 0x8, &close_payload))
            .await
            .unwrap();
    });

    let mut ws = WsStream::connect(&format!("ws://{addr}/devtools/browser/test"))
        .await
        .unwrap();

    assert_eq!(
        ws.recv().await.unwrap(),
        Some(WsMessage::Text("immediate".to_string()))
    );
    assert_eq!(
        ws.recv().await.unwrap(),
        Some(WsMessage::Text("hello world".to_string()))
    );

    ws.send_text("client-msg").await.unwrap();

    assert_eq!(
        ws.recv().await.unwrap(),
        Some(WsMessage::Text("x".repeat(70_000)))
    );
    assert_eq!(
        ws.recv().await.unwrap(),
        Some(WsMessage::Close(Some((1000, "done".to_string()))))
    );

    server.await.unwrap();
}

#[tokio::test]
async fn ws_client_rejects_bad_accept_key_and_non_101_status() {
    // 1. Non-101 status
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let srv = tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.unwrap();
        let mut buf = [0u8; 1024];
        let _ = sock.read(&mut buf).await;
        sock.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n")
            .await
            .unwrap();
    });
    let err = WsStream::connect(&format!("ws://{addr}/"))
        .await
        .err()
        .expect("403 must fail handshake");
    assert!(err.to_string().contains("101 Switching Protocols"), "{err}");
    srv.await.unwrap();

    // 2. Wrong Sec-WebSocket-Accept
    let listener2 = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr2 = listener2.local_addr().unwrap();
    let srv2 = tokio::spawn(async move {
        let (mut sock, _) = listener2.accept().await.unwrap();
        let mut buf = [0u8; 1024];
        let _ = sock.read(&mut buf).await;
        sock.write_all(
            b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: wrong==\r\n\r\n",
        )
        .await
        .unwrap();
    });
    let err2 = WsStream::connect(&format!("ws://{addr2}/"))
        .await
        .err()
        .expect("mismatched accept must fail handshake");
    assert!(err2.to_string().contains("Sec-WebSocket-Accept mismatch"), "{err2}");
    srv2.await.unwrap();
}

#[tokio::test]
async fn ws_client_rejects_unexpected_continuation_frame() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let srv = tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.unwrap();
        let mut req_buf = Vec::new();
        let mut tmp = [0u8; 1024];
        loop {
            let n = sock.read(&mut tmp).await.unwrap();
            req_buf.extend_from_slice(&tmp[..n]);
            if req_buf.windows(4).any(|w| w == b"\r\n\r\n") {
                break;
            }
        }
        let req_text = String::from_utf8(req_buf).unwrap();
        let key = req_text
            .lines()
            .find_map(|line| {
                let (k, v) = line.split_once(':')?;
                if k.trim().eq_ignore_ascii_case("sec-websocket-key") {
                    Some(v.trim().to_string())
                } else {
                    None
                }
            })
            .unwrap();
        let accept = compute_accept_key(&key);
        let mut resp = format!(
            "HTTP/1.1 101 Switching Protocols\r\n\
             Upgrade: websocket\r\n\
             Connection: Upgrade\r\n\
             Sec-WebSocket-Accept: {accept}\r\n\r\n"
        )
        .into_bytes();
        resp.extend_from_slice(&encode_server_frame(true, 0x0, b"orphan"));
        sock.write_all(&resp).await.unwrap();
    });

    let mut ws = WsStream::connect(&format!("ws://{addr}/"))
        .await
        .unwrap();
    let err = ws.recv().await.unwrap_err();
    assert!(
        err.to_string().contains("unexpected continuation frame"),
        "{err}"
    );
    srv.await.unwrap();
}
