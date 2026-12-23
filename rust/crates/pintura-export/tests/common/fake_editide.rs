#![allow(dead_code)]

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;

#[derive(Debug, Clone)]
pub struct Seen {
    pub route: String,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

impl Seen {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

#[derive(Clone)]
enum Reply {
    Answer { status: u16, body: Vec<u8>, headers: Vec<(String, String)> },
    HangUp,
}

#[derive(Default)]
struct State {
    replies: HashMap<String, VecDeque<Reply>>,
    seen: Vec<Seen>,
}

/// editide's API on a local port, as lists of answers keyed by method and path, with every request it saw. A route's
/// last answer repeats, and a route without one answers 404.
pub struct FakeEditide {
    pub url: String,
    state: Arc<Mutex<State>>,
}

impl FakeEditide {
    pub fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let state = Arc::new(Mutex::new(State::default()));
        let served = Arc::clone(&state);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let served = Arc::clone(&served);
                thread::spawn(move || serve(stream, &served));
            }
        });
        Self { url, state }
    }

    pub fn answer(self, route: &str, status: u16, body: impl AsRef<[u8]>) -> Self {
        self.answer_with(route, status, body, &[])
    }

    pub fn answer_with(self, route: &str, status: u16, body: impl AsRef<[u8]>, headers: &[(&str, &str)]) -> Self {
        let headers = headers.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect();
        self.reply(route, Reply::Answer { status, body: body.as_ref().to_vec(), headers })
    }

    /// Closes the connection in place of answering.
    pub fn hang_up(self, route: &str) -> Self {
        self.reply(route, Reply::HangUp)
    }

    fn reply(self, route: &str, reply: Reply) -> Self {
        self.state.lock().unwrap().replies.entry(route.to_string()).or_default().push_back(reply);
        self
    }

    pub fn seen(&self) -> Vec<Seen> {
        self.state.lock().unwrap().seen.clone()
    }

    pub fn count(&self, route: &str) -> usize {
        self.seen().iter().filter(|seen| seen.route == route).count()
    }
}

fn serve(stream: TcpStream, state: &Mutex<State>) {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    if reader.read_line(&mut line).unwrap_or(0) == 0 {
        return;
    }
    let route = line.split_whitespace().take(2).collect::<Vec<_>>().join(" ");
    let mut headers = HashMap::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let Some((name, value)) = line.trim().split_once(':') else { break };
        headers.insert(name.to_ascii_lowercase(), value.trim().to_string());
    }
    let mut body = vec![0; headers.get("content-length").map_or(0, |length| length.parse().unwrap())];
    reader.read_exact(&mut body).unwrap();
    let reply = {
        let mut state = state.lock().unwrap();
        state.seen.push(Seen { route: route.clone(), headers, body });
        let queue = state.replies.entry(route).or_default();
        if queue.len() > 1 { queue.pop_front() } else { queue.front().cloned() }
    };
    let (status, body, headers) = match reply {
        Some(Reply::Answer { status, body, headers }) => (status, body, headers),
        Some(Reply::HangUp) => return,
        None => (404, Vec::new(), Vec::new()),
    };
    let mut head = format!("HTTP/1.1 {status} Status\r\nContent-Length: {}\r\nConnection: close\r\n", body.len());
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    let mut stream = reader.into_inner();
    let _ = stream.write_all(format!("{head}\r\n").as_bytes()).and_then(|()| stream.write_all(&body));
}
