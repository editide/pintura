mod common;

use common::{DeckFixture, Served, git_commit};
use percent_encoding::percent_decode_str;
use pintura_server::PreviewServer;
use serde_json::Value;

fn png_dimensions(png: &[u8]) -> (u32, u32) {
    assert!(png.len() >= 24, "PNG too short");
    assert_eq!(&png[0..8], b"\x89PNG\r\n\x1a\n", "missing PNG signature");
    assert_eq!(&png[12..16], b"IHDR", "missing IHDR chunk");
    let width = u32::from_be_bytes([png[16], png[17], png[18], png[19]]);
    let height = u32::from_be_bytes([png[20], png[21], png[22], png[23]]);
    (width, height)
}

#[test]
fn a_download_is_named_for_the_title_with_hyphens_between_words() {
    let cases = [
        ("Q3 Board Update", "deck", "Q3-Board-Update"),
        ("Revenue: 2026 / 2027?", "deck", "Revenue-2026-2027"),
        ("Acme’s Year", "deck", "Acmes-Year"),
        ("  ", "deck", "deck"),
    ];
    for (title, folder, expected) in cases {
        assert_eq!(PreviewServer::download_stem(title, folder), expected);
    }
}

#[tokio::test]
async fn a_powerpoint_export_refuses_a_slide_that_doesnt_load_rather_than_leave_it_out() {
    let deck = DeckFixture::new();
    deck.write("deck/slides/two.yaml", "layout: content\nelements:\n  - { id: box, frame: [0, 0] }");
    let mut served = Served::start(&deck).await;

    let response = served.request("POST", "/api/export/pptx", &[], None).await;

    assert_eq!(response.status, 409);
    assert!(response.text().contains("two doesn't load"), "{}", response.text());

    served.stop().await;
}

#[tokio::test]
async fn exporting_to_pdf_prints_a_page_per_slide_at_its_size_in_points_with_its_text_as_text() {
    let deck = DeckFixture::new();
    let wwwroot = PreviewServer::interface_folder();
    let mut served = Served::start_with(&deck, Some(&wwwroot), false).await;

    let response = served.request("POST", "/api/export/pdf", &[], None).await;

    assert_eq!(response.status, 200);
    let content_type = response
        .header("content-type")
        .expect("Content-Type header");
    assert!(content_type.starts_with("application/pdf"));
    let disposition = response
        .header("content-disposition")
        .expect("Content-Disposition header");
    assert!(
        disposition.contains("filename=\"Test-deck.pdf\""),
        "unexpected disposition: {disposition}"
    );
    assert!(response.header("pintura-findings").is_none());

    let pdf = String::from_utf8_lossy(&response.body);
    assert!(pdf.starts_with("%PDF-"), "PDF header missing");
    assert!(pdf.contains("/Count 2"), "expected 2 pages");
    assert_eq!(
        pdf.matches("/MediaBox [0 0 960 540]").count(),
        2,
        "each page should be 960x540 points"
    );
    assert!(pdf.contains("/BaseFont"), "PDF must keep text as text");
    assert!(
        !pdf.contains("/Subtype /Image"),
        "PDF without images must not rasterize text"
    );

    served.stop().await;
}

#[tokio::test]
async fn exporting_to_pdf_lists_open_pick_warnings_in_pintura_findings_header() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/alt.yaml",
        "layout: content\ntitle: Alternate slide\n",
    );
    deck.write(
        "deck/picks.yaml",
        "- id: hero\n  by: Test\n  date: 2026-11-02 10:14\n  variants:\n    - slide: two\n      intent: Original\n    - slide: alt\n      intent: Alternate\n",
    );
    deck.write(
        "deck/presentation.yaml",
        "name: Test deck\ntheme: ../theme\nslides:\n  - one\n  - pick: hero\n",
    );
    let wwwroot = PreviewServer::interface_folder();
    let mut served = Served::start_with(&deck, Some(&wwwroot), false).await;

    let response = served.request("POST", "/api/export/pdf", &[], None).await;

    assert_eq!(response.status, 200);
    let raw_findings = response
        .header("pintura-findings")
        .expect("Pintura-Findings header");
    let decoded = percent_decode_str(raw_findings).decode_utf8().unwrap();
    let parsed: Vec<String> = serde_json::from_str(&decoded).unwrap();
    assert_eq!(parsed.len(), 1);
    assert!(parsed[0].contains("pick hero"));

    served.stop().await;
}

#[tokio::test]
async fn an_export_that_cannot_be_built_answers_with_why_for_the_page_to_show() {
    let deck = DeckFixture::new();
    let mut served = Served::start(&deck).await;

    let unknown = served.request("POST", "/api/export/docx", &[], None).await;
    deck.write(
        "deck/presentation.yaml",
        "name: Test deck\ntheme: ../missing\nslides: [one]",
    );
    let broken_html = served.request("POST", "/api/export/html", &[], None).await;
    let broken_pdf = served.request("POST", "/api/export/pdf", &[], None).await;

    assert_eq!(unknown.status, 404);
    assert_eq!(
        unknown.json()["error"].as_str(),
        Some("there is no docx export; choose html, pptx, or pdf")
    );
    assert_eq!(broken_html.status, 409);
    assert_eq!(
        broken_html.json()["error"].as_str(),
        Some("the presentation doesn't load; fix its error first")
    );
    assert_eq!(broken_pdf.status, 409);
    assert_eq!(
        broken_pdf.json()["error"].as_str(),
        Some("the presentation doesn't load; fix its error first")
    );

    served.stop().await;
}

#[tokio::test]
async fn export_progress_starts_idle_and_clears_after_pdf_export() {
    let deck = DeckFixture::new();
    let wwwroot = PreviewServer::interface_folder();
    let mut served = Served::start_with(&deck, Some(&wwwroot), false).await;

    let before = served.get_json("/api/export/progress").await;
    assert_eq!(before["stage"], Value::Null);
    assert_eq!(before["fraction"], Value::Null);

    let export = served.request("POST", "/api/export/pdf", &[], None).await;
    assert_eq!(export.status, 200);

    let after = served.get_json("/api/export/progress").await;
    assert_eq!(after["stage"], Value::Null);
    assert_eq!(after["fraction"], Value::Null);

    served.stop().await;
}

#[tokio::test]
async fn screenshot_endpoint_handles_slide_all_theme_missing_and_diff() {
    let deck = DeckFixture::new();
    git_commit(&deck.root);
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Updated Results\n",
    );
    let wwwroot = PreviewServer::interface_folder();
    let mut served = Served::start_with(&deck, Some(&wwwroot), false).await;

    let one = served.get("/api/screenshot?slide=one").await;
    assert_eq!(one.status, 200);
    assert_eq!(one.header("content-type"), Some("image/png"));
    assert_eq!(png_dimensions(&one.body), (1920, 1080));

    let all = served.get("/api/screenshot?slide=all").await;
    assert_eq!(all.status, 200);
    assert_eq!(all.header("content-type"), Some("image/png"));
    let (aw, ah) = png_dimensions(&all.body);
    assert!(aw > 0 && ah > 0);

    let theme = served.get("/api/screenshot?slide=theme").await;
    assert_eq!(theme.status, 200);
    assert_eq!(theme.header("content-type"), Some("image/png"));
    let (tw, th) = png_dimensions(&theme.body);
    assert_eq!(tw, 1440);
    assert!(th > 0);

    let missing = served.get("/api/screenshot?slide=missing").await;
    assert_eq!(missing.status, 404);
    assert_eq!(missing.text(), "no slide 'missing'");

    let theme_diff = served.get("/api/screenshot?slide=theme&base=HEAD").await;
    assert_eq!(theme_diff.status, 400);
    assert_eq!(
        theme_diff.text(),
        "--diff compares slides, not the theme view"
    );

    let diff_two = served.get("/api/screenshot?slide=two&base=HEAD").await;
    assert_eq!(diff_two.status, 200);
    assert_eq!(diff_two.header("content-type"), Some("image/png"));
    let (dw, dh) = png_dimensions(&diff_two.body);
    assert!(dw > 0 && dh > 0);

    let diff_missing = served.get("/api/screenshot?slide=missing&base=HEAD").await;
    assert_eq!(diff_missing.status, 404);
    assert!(!diff_missing.text().is_empty());

    served.stop().await;
}

#[tokio::test]
async fn measure_and_findings_endpoints_return_expected_json() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Results\nelements:\n  - id: tight\n    text: \"This line is way too long for a tiny box and should overflow cleanly\"\n    frame: [40, 100, 80, 20]\n",
    );
    let wwwroot = PreviewServer::interface_folder();
    let mut served = Served::start_with(&deck, Some(&wwwroot), false).await;

    let all_measure = served.get_json("/api/measure").await;
    let boxes = all_measure["boxes"].as_array().expect("boxes array");
    assert!(boxes.iter().any(|b| b["slide"] == "one"));
    assert!(boxes.iter().any(|b| b["slide"] == "two"));

    let two_measure = served.get_json("/api/measure?slides=two").await;
    let two_boxes = two_measure["boxes"].as_array().expect("boxes array");
    assert!(two_boxes.iter().all(|b| b["slide"] == "two"));
    assert!(!two_boxes.is_empty());

    let findings = served.get_json("/api/findings?slide=two").await;
    let arr = findings.as_array().expect("findings array");
    assert!(arr.iter().all(|f| f["slide"] == "two"));
    assert!(!arr.is_empty(), "expected overflow finding on slide two");

    served.stop().await;

    // Presentation that never loaded returns empty findings array.
    let broken_deck = DeckFixture::new();
    broken_deck.write(
        "deck/presentation.yaml",
        "name: Test deck\ntheme: ../missing\nslides: [one]",
    );
    let mut broken_served = Served::start(&broken_deck).await;
    let broken_findings = broken_served.get_json("/api/findings?slide=two").await;
    assert_eq!(broken_findings, Value::Array(Vec::new()));

    broken_served.stop().await;
}

#[tokio::test]
async fn exporting_to_html_downloads_the_presentation_as_one_page_named_for_its_title() {
    let deck = DeckFixture::new();
    let wwwroot = PreviewServer::interface_folder();
    let mut served = Served::start_with(&deck, Some(&wwwroot), false).await;

    let response = served.request("POST", "/api/export/html", &[], None).await;

    assert_eq!(response.status, 200);
    assert_eq!(response.header("content-type"), Some("text/html; charset=utf-8"));
    assert_eq!(
        response.header("content-disposition"),
        Some("attachment; filename=\"Test-deck.html\"")
    );
    let html = response.text();
    assert!(html.contains("<title>Test deck</title>"));
    assert!(!html.contains("<script src="));
    assert!(response.header("pintura-findings").is_none());
    let progress = served.get_json("/api/export/progress").await;
    assert_eq!(progress["stage"], Value::Null);

    served.stop().await;
}

#[tokio::test]
async fn exporting_to_html_lists_the_fonts_the_theme_doesnt_ship() {
    let deck = DeckFixture::new();
    let theme = deck.read("theme/theme.yaml").replace("heading: Georgia", "heading: DM Sans");
    deck.write("theme/theme.yaml", &theme);
    let wwwroot = PreviewServer::interface_folder();
    let mut served = Served::start_with(&deck, Some(&wwwroot), false).await;

    let response = served.request("POST", "/api/export/html", &[], None).await;

    assert_eq!(response.status, 200);
    let listed = response.header("pintura-findings").expect("Pintura-Findings header");
    let listed = percent_decode_str(listed).decode_utf8().unwrap();
    let findings: Vec<String> = serde_json::from_str(&listed).unwrap();
    assert_eq!(findings.len(), 1);
    assert!(findings[0].starts_with("DM Sans isn't in the theme's fonts/"));

    served.stop().await;
}
