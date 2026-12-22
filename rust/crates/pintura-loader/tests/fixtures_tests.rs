use std::path::PathBuf;

use pintura_loader::load_presentation;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

#[test]
fn all_repo_presentations_load_cleanly() {
    let root = repo_root();
    for deck in [
        "presentations/example",
        "presentations/board-update",
        "presentations/default-theme",
        "presentations/balance-sheet",
    ] {
        let pres = load_presentation(&root.join(deck), Some(&root), None, None)
            .unwrap_or_else(|err| panic!("failed to load {deck}: {err}"));
        assert!(
            !pres.slides.is_empty(),
            "{deck} should have slides"
        );
        for slide in &pres.slides {
            assert!(
                slide.error.is_none(),
                "{deck} slide {} had error: {:?}",
                slide.id,
                slide.error
            );
        }
    }
}

#[test]
fn charts_fixture_loads_all_twelve_chart_types_cleanly() {
    let root = repo_root();
    let pres = load_presentation(
        &root.join("src/Pintura.Tests/fixtures/charts"),
        Some(&root),
        None,
        None,
    )
    .expect("charts fixture should load");
    for slide in &pres.slides {
        assert!(
            slide.error.is_none(),
            "charts slide {} had error: {:?}",
            slide.id,
            slide.error
        );
    }
    let types: std::collections::HashSet<&str> = pres
        .charts
        .values()
        .map(|c| c.chart_type.as_str())
        .collect();
    assert_eq!(types.len(), 12, "expected all 12 chart types, got {types:?}");
}

#[test]
fn faults_fixture_loads_and_captures_broken_slide_error() {
    let root = repo_root();
    let pres = load_presentation(
        &root.join("src/Pintura.Tests/fixtures/faults"),
        Some(&root),
        None,
        None,
    )
    .expect("faults fixture should load");
    let broken: Vec<_> = pres
        .slides
        .iter()
        .filter(|s| s.error.is_some())
        .map(|s| s.id.as_str())
        .collect();
    assert_eq!(broken, vec!["broken"]);
}
