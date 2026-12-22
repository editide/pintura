mod common;

use std::path::{Path, PathBuf};
use std::process::Command;

use common::repo_root;
use pintura_loader::load_presentation;
use pintura_scene::PayloadBuilder;

const DEFAULT_ORACLE_PATH: &str =
    "/home/daniel/.gemini/antigravity-cli/scratch/teamwork_tmp/51094886-39d5-4b69-b741-4b9bcf4cff4c/oracle/bin/Oracle";

const DECKS: &[&str] = &[
    "presentations/example",
    "presentations/board-update",
    "presentations/default-theme",
    "presentations/balance-sheet",
    "src/Pintura.Tests/fixtures/charts",
    "src/Pintura.Tests/fixtures/faults",
];

fn oracle_path() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("PINTURA_ORACLE") {
        let pb = PathBuf::from(path);
        if pb.exists() {
            return Some(pb);
        }
    }
    let default = Path::new(DEFAULT_ORACLE_PATH);
    if default.exists() {
        Some(default.to_path_buf())
    } else {
        None
    }
}

fn first_diff(expected: &str, actual: &str) -> String {
    let e_bytes = expected.as_bytes();
    let a_bytes = actual.as_bytes();
    let min_len = e_bytes.len().min(a_bytes.len());
    for i in 0..min_len {
        if e_bytes[i] != a_bytes[i] {
            let e_start = expected[..i].char_indices().rev().nth(40).map(|(idx, _)| idx).unwrap_or(0);
            let e_end = expected[i..].char_indices().nth(80).map(|(idx, _)| i + idx).unwrap_or(expected.len());
            let a_end = actual[i..].char_indices().nth(80).map(|(idx, _)| i + idx).unwrap_or(actual.len());
            return format!(
                "first diff at byte {i} (expected len {}, actual len {}):\n  expected: {:?}\n  actual:   {:?}",
                e_bytes.len(),
                a_bytes.len(),
                &expected[e_start..e_end],
                &actual[e_start..a_end]
            );
        }
    }
    format!(
        "length mismatch: expected {} bytes, actual {} bytes",
        e_bytes.len(),
        a_bytes.len()
    )
}

#[test]
fn payload_builder_matches_csharp_oracle_on_all_repo_decks() {
    let repo = repo_root();
    let oracle = oracle_path();

    for deck in DECKS {
        let deck_path = repo.join(deck);
        let presentation = load_presentation(&deck_path, Some(&repo), None, None)
            .unwrap_or_else(|e| panic!("failed to load {deck}: {e}"));
        let payload = PayloadBuilder::build(&presentation, 0, |path, _| path.to_string(), None);
        let rust_json = serde_json::to_string(&payload)
            .unwrap_or_else(|e| panic!("failed to serialize payload for {deck}: {e}"));

        let parsed: serde_json::Value = serde_json::from_str(&rust_json)
            .unwrap_or_else(|e| panic!("invalid JSON for {deck}: {e}"));
        assert!(
            !parsed["slides"].as_array().unwrap().is_empty(),
            "{deck} should have slides"
        );

        if let Some(ref oracle_bin) = oracle {
            let out = Command::new(oracle_bin)
                .arg(deck)
                .arg("--payload")
                .current_dir(&repo)
                .output()
                .unwrap_or_else(|e| panic!("failed to spawn Oracle for {deck}: {e}"));
            assert_eq!(
                out.status.code(),
                Some(0),
                "Oracle --payload failed for {deck}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            let oracle_json = String::from_utf8(out.stdout)
                .expect("Oracle stdout not UTF-8")
                .trim_end_matches(&['\r', '\n'][..])
                .to_string();

            assert!(
                rust_json == oracle_json,
                "DeckPayload JSON mismatch on {deck}:\n{}",
                first_diff(&oracle_json, &rust_json)
            );
        }
    }
}
