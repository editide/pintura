mod common;

use common::DeckFixture;
use pintura_cli::{Checks, Finding};
use pintura_scene::{ItemPayload, PayloadBuilder, ShadowPayload, StrokePayload};

fn pictures(deck: &DeckFixture) -> Vec<ItemPayload> {
    PayloadBuilder::build(&deck.load(), 1, |_, fill| fill.unwrap_or("unfilled").to_string(), None)
        .slides
        .remove(1)
        .items
        .unwrap()
        .into_iter()
        .filter(|item| item.kind == "picture")
        .collect()
}

fn stroke(color: &str, width: f64, dash: &str) -> StrokePayload {
    StrokePayload { color: color.to_string(), width, dash: dash.to_string() }
}

#[test]
fn a_fill_recolors_an_svg_picture_from_the_element_or_its_style() {
    let deck = DeckFixture::new();
    deck.write("deck/media/icon.svg", r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"/>"#);
    deck.write(
        "theme/styles.yaml",
        &DeckFixture::STYLES.replace("styles:\n", "styles:\n  icon: { fill: accent2 }\n"),
    );
    deck.write(
        "deck/slides/two.yaml",
        r#"layout: content
elements:
  - { id: own, picture: ../media/icon.svg, frame: [0, 0, 24, 24], fill: accent1 lighter 40 }
  - { id: styled, picture: ../media/icon.svg, frame: [40, 0, 24, 24], style: icon }
  - { id: plain, picture: ../media/icon.svg, frame: [80, 0, 24, 24] }
"#,
    );

    let drawn: Vec<String> = pictures(&deck).into_iter().map(|item| item.picture.unwrap()).collect();

    assert_eq!(drawn, ["#8FAADC", "#ED7D31", "unfilled"]);
}

#[test]
fn a_picture_takes_its_styles_stroke_under_its_own_key_by_key() {
    let deck = DeckFixture::new();
    deck.write("deck/media/photo.png", "not read");
    deck.write(
        "theme/styles.yaml",
        &DeckFixture::STYLES
            .replace("styles:\n", "styles:\n  screenshot: { stroke: { color: accent2, width: 0.5 } }\n"),
    );
    deck.write(
        "deck/slides/two.yaml",
        r#"layout: content
elements:
  - { id: own, picture: ../media/photo.png, frame: [0, 0, 24, 24], stroke: { color: accent1, width: 1, dash: dot } }
  - { id: styled, picture: ../media/photo.png, frame: [40, 0, 24, 24], style: screenshot, stroke: { width: 2 } }
  - { id: plain, picture: ../media/photo.png, frame: [80, 0, 24, 24] }
"#,
    );

    let strokes: Vec<Option<StrokePayload>> = pictures(&deck).into_iter().map(|item| item.stroke).collect();

    assert_eq!(strokes, [Some(stroke("#4472C4", 1.0, "dot")), Some(stroke("#ED7D31", 2.0, "solid")), None]);
}

#[test]
fn a_shadow_reaches_the_page_with_its_numbers_left_out_as_0_and_its_opacity_full() {
    let deck = DeckFixture::new();
    deck.write("deck/media/photo.png", "not read");
    deck.write(
        "deck/slides/two.yaml",
        r#"layout: content
elements:
  - { id: lifted, picture: ../media/photo.png, frame: [0, 0, 24, 24], shadow: { color: accent1, distance: 4 } }
  - { id: colorless, picture: ../media/photo.png, frame: [40, 0, 24, 24], shadow: { blur: 4 } }
"#,
    );

    let shadows: Vec<Option<ShadowPayload>> = pictures(&deck).into_iter().map(|item| item.shadow).collect();

    let lifted =
        ShadowPayload { color: "#4472C4".to_string(), opacity: 100.0, blur: 0.0, distance: 4.0, angle: 0.0 };
    assert_eq!(shadows, [Some(lifted), None]);
}

#[test]
fn a_fill_flattening_an_svg_of_several_colors_is_a_warning() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/media/logo.svg",
        r##"<svg xmlns="http://www.w3.org/2000/svg"><path fill="#FF0000"/><path fill="#00FF00"/></svg>"##,
    );
    deck.write(
        "deck/media/icon.svg",
        r##"<svg xmlns="http://www.w3.org/2000/svg"><path fill="#FF0000"/></svg>"##,
    );
    deck.write(
        "deck/slides/two.yaml",
        r#"layout: content
elements:
  - { id: logo, picture: ../media/logo.svg, frame: [0, 0, 24, 24], fill: accent1 }
  - { id: icon, picture: ../media/icon.svg, frame: [40, 0, 24, 24], fill: accent1 }
  - { id: plain, picture: ../media/logo.svg, frame: [80, 0, 24, 24] }
"#,
    );

    let findings = Checks::structure(&deck.load());

    let mut expected =
        Finding::new("warning", "structure", "two/logo", "fill paints an SVG picture of 2 colors in one");
    expected.slide = Some("two".to_string());
    assert_eq!(findings, [expected]);
}
