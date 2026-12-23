#[path = "../../pintura-export/tests/common/mod.rs"]
mod common;

use common::{BlandTools, DeckFixture};
use pintura_cli::ExportCommand;

fn export(fixture: &DeckFixture, interactive: bool) -> (String, String) {
    let (mut out, mut error) = (Vec::new(), Vec::new());
    let output = fixture.path_to("out/deck.pptx");
    let exit = ExportCommand::pptx_through(
        &BlandTools::default(),
        &fixture.path_to("deck"),
        &output.to_string_lossy(),
        None,
        &mut out,
        &mut error,
        interactive,
    );
    assert_eq!(exit, Ok(0));
    let start = format!("{}: ", output.display());
    let out = String::from_utf8(out).unwrap();
    (out.strip_prefix(&start).unwrap_or_else(|| panic!("{out}")).to_string(), String::from_utf8(error).unwrap())
}

#[test]
fn a_first_export_reports_its_slides_and_what_it_bills() {
    let (out, error) = export(&DeckFixture::new(), false);

    assert!(out.starts_with("2 slides, "), "{out}");
    assert!(
        out.contains(
            "\nbilled: 2 slides, 2 layouts, 1 master\nthe master and layouts bill when the deck is built from \
             scratch, as on a first export or after a theme or layout change\n"
        ),
        "{out}"
    );
    assert_eq!(error, "");
}

#[test]
fn an_unchanged_export_reports_what_it_reused_and_no_bill() {
    let fixture = DeckFixture::new();
    export(&fixture, false);

    let (out, _) = export(&fixture, false);

    assert!(out.starts_with("2 slides (2 unchanged since the last export), 0 operations, "), "{out}");
    assert!(!out.contains("billed"), "{out}");
}

#[test]
fn an_interactive_export_shows_its_progress_and_clears_it() {
    let (_, error) = export(&DeckFixture::new(), true);

    assert!(error.starts_with("\rexporting "), "{error:?}");
    assert!(error.ends_with("%\r\u{1b}[K"), "{error:?}");
}
