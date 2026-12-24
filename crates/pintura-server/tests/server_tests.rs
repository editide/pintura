mod common;

use std::fs::{self, OpenOptions};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime};

#[cfg(unix)]
use common::RestorePermissions;
use common::{DeckFixture, Served, TWO_COMMENTS, git, git_commit};
use indexmap::IndexMap;
use pintura_loader::{BookError, BookLine, BookReader, BookView};
use pintura_server::PresentationStore;
use serde_json::json;
use tokio::io::AsyncBufReadExt;

#[tokio::test]
async fn page_files_are_revalidated_on_every_load_so_an_edit_is_never_served_stale() {
    let deck = DeckFixture::new();
    deck.write("assets/charts.js", "// charts");
    let assets = deck.path_to("assets");
    let served = Served::start_with(&deck, Some(&assets), false).await;

    let response = served.get("/charts.js").await;

    assert_eq!(response.status, 200);
    let cache_control = response
        .header("cache-control")
        .expect("Cache-Control header present");
    assert!(
        cache_control.to_ascii_lowercase().contains("no-cache"),
        "expected no-cache, got {cache_control}"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn an_edit_inside_a_linked_folder_reloads_the_presentation() {
    let deck = DeckFixture::new();
    deck.chart("type: clustered_column\ndata: revenue.csv\n");
    fs::rename(deck.path_to("deck/charts"), deck.path_to("shared")).unwrap();
    std::os::unix::fs::symlink(deck.path_to("shared"), deck.path_to("deck/charts")).unwrap();

    let store = PresentationStore::new(
        deck.deck_dir(),
        deck.deck_dir(),
        PresentationStore::null_log(),
        None,
        false,
    );
    let before = store.version();

    deck.write(
        "shared/revenue.csv",
        "segment,2024,2025\nSpace,3796,4086\nAI,2620,1",
    );
    for _ in 0..400 {
        if store.version() != before {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    assert!(store.version() > before);
}

#[tokio::test]
async fn a_commit_moves_the_head_version_so_the_page_compares_again_though_no_slide_changed() {
    let deck = DeckFixture::new();
    git_commit(&deck.root);
    deck.write("deck/slides/two.yaml", "layout: content\ntitle: Changed");

    let store = PresentationStore::new(
        deck.deck_dir(),
        deck.deck_dir(),
        PresentationStore::null_log(),
        None,
        false,
    );
    let before = store.head_version();

    git(&deck.root, &["commit", "-q", "-a", "-m", "second"]);
    for _ in 0..400 {
        if store.head_version() != before {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    assert!(store.head_version() > before);
}

#[tokio::test]
async fn a_slide_id_reaching_outside_the_slides_folder_is_refused_before_anything_is_written() {
    let cases = [
        ("../../outside", false),
        ("..\\..\\outside", false),
        ("../presentation", true),
        ("outside\ntheme: ../elsewhere", false),
    ];

    for (id, delete) in cases {
        let deck = DeckFixture::new();
        let served = Served::start(&deck).await;
        let list = deck.read("deck/presentation.yaml");
        let move_req = if delete {
            json!({
                "slide": id,
                "from": { "section": "Results" },
                "to": null,
                "delete": true
            })
        } else {
            json!({
                "slide": id,
                "from": null,
                "to": { "section": "Results" },
                "restore": "layout: content\n"
            })
        };

        let response = served.post_json("/api/move", &move_req).await;

        assert_eq!(response.status, 400, "case ({id}, {delete})");
        assert_eq!(deck.read("deck/presentation.yaml"), list);
        assert!(!has_file_named(&deck.root, "outside.yaml"));
    }
}

fn has_file_named(dir: &Path, name: &str) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if has_file_named(&path, name) {
                return true;
            }
        } else if path.file_name().and_then(|n| n.to_str()) == Some(name) {
            return true;
        }
    }
    false
}

#[tokio::test]
async fn an_absolute_slide_id_is_refused_before_anything_is_written() {
    let deck = DeckFixture::new();
    let served = Served::start(&deck).await;
    let list = deck.read("deck/presentation.yaml");
    let target = deck.path_to("outside-absolute");
    let move_req = json!({
        "slide": target.to_string_lossy(),
        "from": null,
        "to": { "section": "Results" },
        "restore": "layout: content\n"
    });

    let response = served.post_json("/api/move", &move_req).await;

    assert_eq!(response.status, 400);
    assert_eq!(deck.read("deck/presentation.yaml"), list);
    assert!(!Path::new(&format!("{}.yaml", target.display())).exists());
}

#[test]
fn a_slide_listed_by_a_path_is_an_error_on_any_system() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/presentation.yaml",
        "name: Test deck\ntheme: ../theme\nslides: [one, ..\\theme\\theme]",
    );

    let err = deck.try_load().unwrap_err();

    assert_eq!(err.problem, "list slides by file stem: write theme");
}

#[tokio::test]
async fn only_this_machines_own_pages_reach_the_server() {
    let deck = DeckFixture::new();
    deck.write("index.html", "<!doctype html>");
    let served = Served::start(&deck).await;
    let port = served.port;
    let edit_body = serde_json::to_vec(&json!({
        "slide": "one",
        "edits": [{ "path": "title.frame", "source": null, "numbers": [60.0, 180.0, 840.0, 90.0] }]
    }))
    .unwrap();

    let foreign_host = served
        .request(
            "GET",
            "/api/presentation",
            &[("Host", "unrelated.example")],
            None,
        )
        .await;
    let foreign_origin = served
        .request(
            "POST",
            "/api/edit",
            &[
                ("Content-Type", "application/json"),
                ("Origin", "https://unrelated.example"),
            ],
            Some(&edit_body),
        )
        .await;
    let cross_site = served
        .request(
            "POST",
            "/api/edit",
            &[
                ("Content-Type", "application/json"),
                ("Sec-Fetch-Site", "cross-site"),
            ],
            Some(&edit_body),
        )
        .await;
    let cross_site_read = served
        .request(
            "GET",
            "/api/screenshot?slide=one",
            &[("Sec-Fetch-Site", "cross-site")],
            None,
        )
        .await;
    let cross_site_page = served
        .request("GET", "/", &[("Sec-Fetch-Site", "cross-site")], None)
        .await;
    let export_by_get = served.request("GET", "/api/export/html", &[], None).await;
    let local_host = format!("localhost:{port}");
    let local = served
        .request("GET", "/api/presentation", &[("Host", &local_host)], None)
        .await;
    let own_origin = format!("http://localhost:{port}");
    let own = served
        .request(
            "POST",
            "/api/edit",
            &[
                ("Content-Type", "application/json"),
                ("Origin", &own_origin),
                ("Sec-Fetch-Site", "same-origin"),
            ],
            Some(&edit_body),
        )
        .await;

    assert_eq!(foreign_host.status, 403);
    assert_eq!(foreign_origin.status, 403);
    assert_eq!(cross_site.status, 403);
    assert_eq!(cross_site_read.status, 403);
    assert_eq!(cross_site_page.status, 200);
    assert_eq!(export_by_get.status, 405);
    assert_eq!(local.status, 200);
    assert_eq!(own.status, 200);
}

#[tokio::test]
async fn a_picture_is_served_sandboxed_so_an_svg_runs_no_script() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/media/icon.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>"#,
    );
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\nelements:\n  - { id: icon, picture: ../media/icon.svg, frame: [0, 0, 24, 24] }",
    );
    let served = Served::start(&deck).await;
    let picture_url = served
        .store
        .deck()
        .slides[1]
        .items
        .as_ref()
        .unwrap()
        .iter()
        .find(|item| item.id == "icon")
        .unwrap()
        .picture
        .clone()
        .unwrap();

    let response = served.get(&format!("/{picture_url}")).await;

    assert_eq!(response.status, 200);
    let csp = response.header_values("content-security-policy");
    assert_eq!(csp.len(), 1);
    assert!(csp[0].starts_with("sandbox"), "csp was {}", csp[0]);
    let nosniff = response.header_values("x-content-type-options");
    assert_eq!(nosniff, vec!["nosniff"]);
}

#[test]
fn replacing_a_pictures_file_changes_the_version_and_its_address() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/media/icon.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg"><rect fill="red"/></svg>"#,
    );
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\nelements:\n  - { id: icon, picture: ../media/icon.svg, frame: [0, 0, 24, 24] }",
    );
    let store = PresentationStore::new(
        deck.deck_dir(),
        deck.deck_dir(),
        PresentationStore::null_log(),
        None,
        false,
    );
    let before = store.version();
    let url = store
        .deck()
        .slides[1]
        .items
        .as_ref()
        .unwrap()
        .iter()
        .find(|item| item.id == "icon")
        .unwrap()
        .picture
        .clone()
        .unwrap();

    deck.write(
        "deck/media/icon.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg"><rect fill="blue"/></svg>"#,
    );
    let f = OpenOptions::new()
        .write(true)
        .open(deck.path_to("deck/media/icon.svg"))
        .unwrap();
    let _ = f.set_modified(SystemTime::now() + Duration::from_secs(5));
    drop(f);
    store.refresh();

    assert!(store.version() > before);
    let updated_url = store
        .deck()
        .slides[1]
        .items
        .as_ref()
        .unwrap()
        .iter()
        .find(|item| item.id == "icon")
        .unwrap()
        .picture
        .clone()
        .unwrap();
    assert_ne!(updated_url, url);
}

#[tokio::test]
async fn edits_and_comments_keep_a_windows_checkouts_line_endings() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\r\ntitle:\r\n  text: Results\r\n",
    );
    deck.write(
        "deck/comments.yaml",
        &format!("{TWO_COMMENTS}\n").replace('\n', "\r\n"),
    );
    let served = Served::start(&deck).await;
    let edit = json!({
        "slide": "two",
        "edits": [{ "path": "title.frame", "source": null, "numbers": [60.0, 180.0, 840.0, 90.0] }]
    });
    let add = json!({
        "add": { "slide": "two", "element": "title", "at": [10, 5], "text": "Hi" }
    });

    let edited = served.post_json("/api/edit", &edit).await;
    let commented = served.post_json("/api/comments", &add).await;

    assert_eq!(edited.status, 200);
    assert_eq!(commented.status, 200);
    let slide_text = deck.read("deck/slides/two.yaml");
    assert!(slide_text.contains("frame:"));
    assert!(!slide_text.replace("\r\n", "").contains('\n'));
    let comments_text = deck.read("deck/comments.yaml");
    assert!(!comments_text.replace("\r\n", "").contains('\n'));
}

struct HeldBooks {
    asked: (Mutex<bool>, Condvar),
    released: (Mutex<bool>, Condvar),
}

impl HeldBooks {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            asked: (Mutex::new(false), Condvar::new()),
            released: (Mutex::new(false), Condvar::new()),
        })
    }

    fn wait_asked(&self, timeout: Duration) -> bool {
        let (lock, cv) = &self.asked;
        let mut guard = lock.lock().unwrap();
        let deadline = Instant::now() + timeout;
        while !*guard {
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            let (next, _) = cv.wait_timeout(guard, deadline - now).unwrap();
            guard = next;
        }
        true
    }

    fn release(&self) {
        let (lock, cv) = &self.released;
        let mut guard = lock.lock().unwrap();
        *guard = true;
        cv.notify_all();
    }
}

impl BookReader for HeldBooks {
    fn lines(&self, _root: &str) -> Result<IndexMap<String, BookLine>, BookError> {
        {
            let (lock, cv) = &self.asked;
            let mut guard = lock.lock().unwrap();
            *guard = true;
            cv.notify_all();
        }
        let (lock, cv) = &self.released;
        let mut guard = lock.lock().unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !*guard {
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            let (next, _) = cv.wait_timeout(guard, deadline - now).unwrap();
            guard = next;
        }
        Ok(IndexMap::new())
    }

    fn view(&self, _root: &str, id: &str) -> Result<BookView, BookError> {
        Ok(BookView {
            id: id.to_string(),
            columns: Vec::new(),
            rows: Vec::new(),
        })
    }

    fn page(&self, _root: &str) -> Result<String, BookError> {
        Ok("<html></html>".to_string())
    }
}

#[tokio::test]
async fn the_preview_opens_before_its_first_load_ends_and_answers_once_it_does() {
    let mut deck = DeckFixture::new();
    let books = HeldBooks::new();
    deck.books = Some(books.clone());
    deck.write("book/book.yaml", "name: Acme");
    deck.write(
        "deck/presentation.yaml",
        "name: Test deck\ntheme: ../theme\nbooks:\n  - id: acme\n    path: ../book\nslides:\n  - two\n",
    );
    let served = Served::start_with(&deck, None, true).await;

    assert!(books.wait_asked(Duration::from_secs(10)));
    let port = served.port;
    let mut handle = tokio::spawn(async move {
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let req = format!(
            "GET /api/presentation HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
        );
        stream.write_all(req.as_bytes()).await.unwrap();
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).await.unwrap();
        String::from_utf8_lossy(&raw).into_owned()
    });

    let answered_while_waiting = tokio::time::timeout(Duration::from_millis(300), &mut handle)
        .await
        .is_ok();
    books.release();
    let answered = tokio::time::timeout(Duration::from_secs(10), handle)
        .await
        .expect("presentation request timed out")
        .unwrap();

    assert!(!answered_while_waiting);
    assert!(answered.contains("\"two\""), "response was:\n{answered}");
}

#[tokio::test]
async fn a_page_holding_the_event_stream_open_doesnt_hold_up_stopping_the_server() {
    let deck = DeckFixture::new();
    let mut served = Served::start(&deck).await;
    let (status, chunked, mut reader) = served.open_sse_stream("/api/events").await;
    assert_eq!(status, 200);
    if chunked {
        let mut size_line = String::new();
        reader.read_line(&mut size_line).await.unwrap();
    }
    let mut first_line = String::new();
    reader.read_line(&mut first_line).await.unwrap();
    assert!(first_line.starts_with("data:"), "line was {first_line}");

    let start = Instant::now();
    served.stop().await;

    assert!(start.elapsed() < Duration::from_secs(15));
}

#[cfg(unix)]
#[test]
fn a_file_that_cant_be_read_is_its_slides_error_and_the_preview_keeps_serving() {
    let deck = DeckFixture::new();
    deck.chart("type: clustered_column\ndata: revenue.csv\n");
    let store = PresentationStore::new(
        deck.deck_dir(),
        deck.deck_dir(),
        PresentationStore::null_log(),
        None,
        false,
    );
    let _held = RestorePermissions::unreadable(&deck.path_to("deck/charts/revenue.csv"));

    store.refresh();

    let d = store.deck();
    assert!(d.error.is_none());
    let err = d.slides[0].error.as_deref().expect("slide error");
    assert!(err.contains("can't read"), "unexpected error: {err}");
}
