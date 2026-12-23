mod common;
#[path = "../../pintura-export/tests/common/fake_editide.rs"]
mod fake_editide;

use std::io::Write;
use std::process::{Command, Output, Stdio};

use common::{DeckFixture, TempFolder, repo_root};
use fake_editide::FakeEditide;
use pintura_cli::{CheckRunner, HeadlessCommand, HeadlessRunner};
use pintura_model::SlideSelection;

fn pintura_bin() -> &'static str {
    env!("CARGO_BIN_EXE_pintura")
}

#[test]
fn binary_version_and_help_exit_zero() {
    let ver = Command::new(pintura_bin()).arg("--version").output().unwrap();
    assert_eq!(ver.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&ver.stdout).trim(), "1.0.0");

    let help = Command::new(pintura_bin()).arg("--help").output().unwrap();
    assert_eq!(help.status.code(), Some(0));
    let usage = String::from_utf8_lossy(&help.stdout);
    assert!(usage.starts_with("usage: pintura [<presentation>] [<command>] [options]"));
}

#[test]
fn export_json_prints_the_model_and_exits_one_when_a_slide_is_broken() {
    let deck = DeckFixture::new();
    let root = deck.folder.path_to("deck");
    let export = || Command::new(pintura_bin()).arg(&root).arg("--export-json").output().unwrap();

    let clean = export();
    deck.folder.write("deck/slides/two.yaml", "layout: missing\n");
    let broken = export();

    assert_eq!(clean.status.code(), Some(0));
    let model: serde_json::Value = serde_json::from_slice(&clean.stdout).unwrap();
    assert_eq!(model["name"], "Test deck");
    assert_eq!(broken.status.code(), Some(1));
    let model: serde_json::Value = serde_json::from_slice(&broken.stdout).unwrap();
    let slide = model["slides"].as_array().unwrap().iter().find(|slide| slide["id"] == "two").unwrap();
    assert!(slide["error"].as_str().unwrap().contains("unknown layout missing"));
    assert!(slide.get("items").is_none());
}

#[test]
fn import_writes_a_models_json_as_a_presentation_or_its_theme_alone() {
    let deck = DeckFixture::new();
    let json = deck.folder.path_to("model.json");
    let model = Command::new(pintura_bin()).arg(deck.folder.path_to("deck")).arg("--export-json").output().unwrap();
    std::fs::write(&json, model.stdout).unwrap();
    let import = |deck: &std::path::Path, folder: &std::path::Path, options: &[&str]| {
        Command::new(pintura_bin()).arg("--import").arg(deck).arg(folder).args(options).output().unwrap()
    };
    let (whole, theme) = (deck.folder.path_to("whole"), deck.folder.path_to("alone"));

    let imported = import(&json, &whole, &[]);
    let themed = import(&json, &theme, &["--theme"]);
    let refused = import(&json, &whole, &[]);
    let missing = import(&deck.folder.path_to("missing.json"), &deck.folder.path_to("out"), &[]);

    assert_eq!(imported.status.code(), Some(0));
    let report = String::from_utf8(imported.stdout).unwrap();
    assert!(report.starts_with(&format!("{}: 2 slides, 2 layouts\n", whole.display())), "{report}");
    assert!(whole.join("slides/two.yaml").is_file());
    assert_eq!(themed.status.code(), Some(0));
    assert!(theme.join("theme.yaml").is_file() && !theme.join("slides").exists());
    for (failed, message) in [(refused, "pick an empty folder"), (missing, "no file at ")] {
        assert_eq!(failed.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&failed.stderr).contains(message), "{message}");
    }
}

/// Runs the binary against `editide`, signed in by nothing but `key`, with its settings and cache under `home`.
fn run_against(editide: &FakeEditide, home: &TempFolder, key: Option<&str>, stdin: &str, args: &[&str]) -> Output {
    let mut command = Command::new(pintura_bin());
    command
        .args(args)
        .env("EDITIDE_URL", &editide.url)
        .env_remove("EDITIDE_API_KEY")
        .env("HOME", &home.root)
        .env("LOCALAPPDATA", &home.root)
        .env("XDG_CONFIG_HOME", &home.root)
        .env("PINTURA_CACHE", home.path_to("cache"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(key) = key {
        command.env("EDITIDE_API_KEY", key);
    }
    let mut child = command.spawn().unwrap();
    // A command that reads no input may have exited already.
    let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
    child.wait_with_output().unwrap()
}

fn said(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn binary_signs_in_with_a_key_from_standard_input_and_out_again() {
    let home = TempFolder::new();
    let editide = FakeEditide::new().answer(
        "GET /api/auth/whoami",
        200,
        r#"{ "product": "api", "tier": "max", "slides_delivered_this_period": 3,
             "tier_definition": { "monthly_slides_included": 750 } }"#,
    );
    let run = |key, stdin, args: &[&str]| run_against(&editide, &home, key, stdin, args);

    let nothing = run(None, "\n", &["--login"]);
    let signed_out = run(None, "", &["--whoami"]);
    let login = run(None, " key-1 \n", &["--login"]);
    let shown = run(None, "", &["--whoami"]);
    let shadowed = run(Some("key-2"), "key-1\n", &["--login"]);
    let logout = run(None, "", &["--logout"]);
    let after = run(None, "", &["--whoami"]);

    assert_eq!(nothing.status.code(), Some(1));
    assert!(said(&nothing.stderr).contains("no key given; make one at https://app.editide.com/dashboard/keys"));
    for out in [&signed_out, &after] {
        assert_eq!(out.status.code(), Some(1));
        let expected = "Not signed in: sign in with `pintura --login`, or set EDITIDE_API_KEY.\n";
        assert_eq!(said(&out.stderr), expected);
    }
    assert_eq!(said(&login.stdout), "Signed in on editide's api max plan.\n");
    assert_eq!(
        said(&shown.stdout),
        "api max, with the key from pintura --login\n3 of 750 slides exported this billing period\n"
    );
    assert!(said(&shadowed.stdout).contains("EDITIDE_API_KEY is set, though"));
    assert_eq!(said(&logout.stdout), "Signed out.\n");
    let keys: Vec<String> = editide.seen().iter().map(|seen| seen.headers["x-api-key"].clone()).collect();
    assert_eq!(keys, ["key-1", "key-1", "key-1"]);
}

#[test]
fn binary_refuses_to_keep_a_key_editide_rejects() {
    let home = TempFolder::new();
    let editide = FakeEditide::new().answer("GET /api/auth/whoami", 401, r#"{ "error": "Invalid API key" }"#);

    let login = run_against(&editide, &home, None, "key-1\n", &["--login"]);

    assert_eq!(login.status.code(), Some(1));
    assert!(said(&login.stderr).contains("editide didn't accept the API key"));
    assert!(!home.path_to("pintura/account.json").exists());
}

#[test]
fn binary_deck_commands_ask_for_a_key_and_pass_on_what_editide_refuses() {
    let deck = DeckFixture::new();
    let home = TempFolder::new();
    let root = deck.folder.path_to("deck").to_string_lossy().into_owned();
    let pptx = repo_root().join("src/Pintura.Tests/fixtures/pptx/example.pptx").to_string_lossy().into_owned();
    let out = deck.folder.path_to("out").to_string_lossy().into_owned();
    let exported = deck.folder.path_to("out.pptx").to_string_lossy().into_owned();
    let cases = [
        vec!["--import", pptx.as_str(), out.as_str()],
        vec![root.as_str(), "--diff", pptx.as_str()],
        vec![root.as_str(), "--export", exported.as_str()],
    ];
    for args in cases {
        let editide = FakeEditide::new()
            .answer("GET /version", 200, r#"{ "version": "1.0.7" }"#)
            .answer("POST /api/presentations", 403, r#"{ "error": "This key can't open decks" }"#);

        let keyless = run_against(&editide, &home, None, "", &args);
        let asked = editide.seen().len();
        let refused = run_against(&editide, &home, Some("key-1"), "", &args);

        assert_eq!(asked, 0, "{args:?}");
        for (out, message) in [(keyless, "sign in with `pintura --login`"), (refused, "This key can't open decks")] {
            assert_eq!(out.status.code(), Some(1), "{args:?}");
            assert!(said(&out.stderr).contains(message), "{args:?}: {}", said(&out.stderr));
        }
        assert!(!deck.folder.path_to("out").exists() && !deck.folder.path_to("out.pptx").exists());
    }
}

#[test]
fn binary_refuses_an_unknown_option() {
    let deck = DeckFixture::new();

    let out = Command::new(pintura_bin()).arg(deck.folder.path_to("deck")).arg("--pdf").output().unwrap();

    assert_eq!(out.status.code(), Some(1));
    assert!(said(&out.stderr).contains("Unknown option '--pdf'."), "{}", said(&out.stderr));
}

#[test]
fn binary_url_without_running_server_exits_one() {
    let deck = DeckFixture::new();
    let cache = TempFolder::new();
    let root = deck.folder.path_to("deck");
    let out = Command::new(pintura_bin())
        .arg(&root)
        .arg("--url")
        .env("PINTURA_CACHE", &cache.root)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("no server is running"),
        "expected no server message, got: {stderr}"
    );
}

#[test]
fn binary_preview_server_starts_serves_and_answers_url() {
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::process::{Child, Stdio};

    struct ChildGuard(Option<Child>);
    impl Drop for ChildGuard {
        fn drop(&mut self) {
            if let Some(mut child) = self.0.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }

    let deck = DeckFixture::new();
    let cache = TempFolder::new();
    let root = deck.folder.path_to("deck");

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);

    let mut child = Command::new(pintura_bin())
        .arg(&root)
        .arg("--port")
        .arg(port.to_string())
        .arg("--no-open")
        .env("PINTURA_CACHE", &cache.root)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let stdout = child.stdout.take().unwrap();
    let _guard = ChildGuard(Some(child));

    let mut reader = BufReader::new(stdout);
    let mut lines = Vec::new();
    let expected_serving = format!("watching for changes, serving http://localhost:{port}");
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).unwrap();
        assert!(n > 0, "preview server exited early; output: {lines:?}");
        let trimmed = line.trim_end().to_string();
        lines.push(trimmed.clone());
        if trimmed.contains(&expected_serving) {
            break;
        }
    }

    let url_out = Command::new(pintura_bin())
        .arg(&root)
        .arg("--url")
        .env("PINTURA_CACHE", &cache.root)
        .output()
        .unwrap();
    assert_eq!(url_out.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&url_out.stdout).trim(),
        format!("http://localhost:{port}")
    );

    let reuse_out = Command::new(pintura_bin())
        .arg(&root)
        .arg("--no-open")
        .env("PINTURA_CACHE", &cache.root)
        .output()
        .unwrap();
    assert_eq!(reuse_out.status.code(), Some(0));
    assert!(
        String::from_utf8_lossy(&reuse_out.stdout).contains("already serving"),
        "stdout: {}",
        String::from_utf8_lossy(&reuse_out.stdout)
    );

    let conflict_port = if port == 65535 { port - 1 } else { port + 1 };
    let conflict_out = Command::new(pintura_bin())
        .arg(&root)
        .arg("--port")
        .arg(conflict_port.to_string())
        .arg("--no-open")
        .env("PINTURA_CACHE", &cache.root)
        .output()
        .unwrap();
    assert_eq!(conflict_out.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&conflict_out.stderr).contains("is already served at"),
        "stderr: {}",
        String::from_utf8_lossy(&conflict_out.stderr)
    );
}

#[test]
fn binary_discovers_single_presentation_in_cwd() {
    let deck = DeckFixture::new();
    let out = Command::new(pintura_bin())
        .arg("--list")
        .current_dir(deck.folder.path_to("deck"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        " 1 one  cover    Hello\n   Results\n 2 two  content  Results in Results\n"
    );

    let empty = TempFolder::new();
    let none = Command::new(pintura_bin())
        .arg("--list")
        .current_dir(&empty.root)
        .output()
        .unwrap();
    assert_eq!(none.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&none.stderr).contains("no presentation found under"));
}

#[test]
fn check_reports_theme_or_manifest_load_error_as_single_structure_error() {
    let deck = DeckFixture::new();
    deck.write(
        "theme/styles.yaml",
        &DeckFixture::STYLES.replace("  size: 16\n", ""),
    );
    let mut buf = Vec::new();
    let exit = CheckRunner::run(&deck.folder.path_to("deck"), false, None, true, &mut buf).unwrap();
    assert_eq!(exit, 1);
    let json: serde_json::Value = serde_json::from_slice(&buf).unwrap();
    assert_eq!(json["errors"], 1);
    assert_eq!(json["warnings"], 0);
    let finding = &json["findings"][0];
    assert_eq!(finding["level"], "error");
    assert_eq!(finding["kind"], "structure");
    assert_eq!(finding["where"], "presentation");
    assert_eq!(finding["topic"], "styles");
}

#[test]
fn check_on_faults_fixture_and_slides_filter_match_expected_counts() {
    let faults = repo_root()
        .join("src")
        .join("Pintura.Tests")
        .join("fixtures")
        .join("faults");
    let mut buf = Vec::new();
    let exit = CheckRunner::run(&faults, false, None, true, &mut buf).unwrap();
    assert_eq!(exit, 1);
    let json: serde_json::Value = serde_json::from_slice(&buf).unwrap();
    assert_eq!(json["errors"], 2);
    assert_eq!(json["warnings"], 7);

    // Filtering to off-slide includes its warnings plus deck-level errors (none here), excluding wide-table error.
    let only = SlideSelection::parse("off-slide").unwrap();
    let mut filtered_buf = Vec::new();
    let filtered_exit =
        CheckRunner::run(&faults, true, Some(&only), true, &mut filtered_buf).unwrap();
    assert_eq!(filtered_exit, 0);
    let filtered: serde_json::Value = serde_json::from_slice(&filtered_buf).unwrap();
    assert_eq!(filtered["errors"], 0);
    assert_eq!(filtered["warnings"], 3);
}

#[test]
fn list_slide_element_outline_clean_on_all_repo_presentations() {
    let repo = repo_root();
    let decks = [
        repo.join("presentations/example"),
        repo.join("presentations/board-update"),
        repo.join("presentations/default-theme"),
        repo.join("presentations/balance-sheet"),
        repo.join("src/Pintura.Tests/fixtures/charts"),
    ];
    for deck in decks {
        let mut list_buf = Vec::new();
        assert_eq!(
            HeadlessRunner::run(&deck, HeadlessCommand::List, None, None, true, &mut list_buf, None)
                .unwrap(),
            0
        );
        let list_json: serde_json::Value = serde_json::from_slice(&list_buf).unwrap();
        let slides = list_json.as_array().unwrap();
        assert!(!slides.is_empty());

        let mut outline_buf = Vec::new();
        assert_eq!(
            HeadlessRunner::run(
                &deck,
                HeadlessCommand::Outline,
                None,
                None,
                true,
                &mut outline_buf,
                None,
            )
            .unwrap(),
            0
        );

        let mut check_buf = Vec::new();
        assert_eq!(
            CheckRunner::run(&deck, false, None, true, &mut check_buf).unwrap(),
            0
        );
        let check_json: serde_json::Value = serde_json::from_slice(&check_buf).unwrap();
        assert_eq!(check_json["errors"], 0);
        assert_eq!(check_json["warnings"], 0);
    }
}

#[test]
fn slide_and_element_entries_honor_arc_and_empty_title_contracts() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\nelements:\n  - id: curve\n    arc: { from: 0, to: 90 }\n    frame: [100, 100, 200, 200]\n",
    );

    let mut list_buf = Vec::new();
    HeadlessRunner::run(
        &deck.folder.path_to("deck"),
        HeadlessCommand::List,
        None,
        None,
        true,
        &mut list_buf,
        None,
    )
    .unwrap();
    let list_json: serde_json::Value = serde_json::from_slice(&list_buf).unwrap();
    assert_eq!(list_json[1]["title"], "");

    let mut outline_buf = Vec::new();
    HeadlessRunner::run(
        &deck.folder.path_to("deck"),
        HeadlessCommand::Outline,
        None,
        None,
        true,
        &mut outline_buf,
        None,
    )
    .unwrap();
    let outline_json: serde_json::Value = serde_json::from_slice(&outline_buf).unwrap();
    assert!(outline_json[1].get("title").is_none());

    let mut slide_buf = Vec::new();
    HeadlessRunner::run(
        &deck.folder.path_to("deck"),
        HeadlessCommand::Slide,
        Some("two"),
        None,
        true,
        &mut slide_buf,
        None,
    )
    .unwrap();
    let slide_json: serde_json::Value = serde_json::from_slice(&slide_buf).unwrap();
    let curve = slide_json
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == "curve")
        .unwrap();
    assert_eq!(curve["arc"], serde_json::json!([0, 90]));
}

#[test]
fn shorten_measures_utf16_code_units_without_splitting_surrogate_pairs() {
    // 47 ASCII chars + 1 non-BMP emoji (2 UTF-16 code units) = 49 UTF-16 code units (> 48).
    let text = format!("{}🚀", "a".repeat(47));
    assert_eq!(
        pintura_cli::inspection::shorten(&text, 48),
        format!("{}…", "a".repeat(47))
    );

    // 46 ASCII chars + 🚀 + "x" = 49 UTF-16 code units; limit is 47 so 🚀 (2 units) doesn't fit.
    let text2 = format!("{}🚀x", "a".repeat(46));
    assert_eq!(
        pintura_cli::inspection::shorten(&text2, 48),
        format!("{}…", "a".repeat(46))
    );

    // 45 ASCII chars + 🚀 + "x" = 48 UTF-16 code units; fits within 48 without truncation.
    let text3 = format!("{}🚀x", "a".repeat(45));
    assert_eq!(pintura_cli::inspection::shorten(&text3, 48), text3);

    // Also verify via --slide text output with non-BMP emoji in text.
    let deck = DeckFixture::new();
    let long = format!("{}🚀x", "a".repeat(46));
    deck.write(
        "deck/slides/two.yaml",
        &format!(
            "layout: content\nelements:\n  - id: note\n    text: \"{long}\"\n    frame: [40, 100, 400, 40]\n"
        ),
    );
    let mut slide_buf = Vec::new();
    HeadlessRunner::run(
        &deck.folder.path_to("deck"),
        HeadlessCommand::Slide,
        Some("two"),
        None,
        false,
        &mut slide_buf,
        None,
    )
    .unwrap();
    let out = String::from_utf8(slide_buf).unwrap();
    assert!(out.contains(&format!("\"{}…\"", "a".repeat(46))), "{out}");
}
