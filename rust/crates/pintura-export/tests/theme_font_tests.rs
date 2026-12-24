#[path = "../../pintura-edit/tests/common/mod.rs"]
mod common;

use std::fs;
use std::path::Path;

use common::{DeckFixture, THEME};
use pintura_export::{HtmlExport, HtmlOptions, PictureCache};
use pintura_scene::{FontFacePayload, PayloadBuilder};

/// A font file holding only the name and OS/2 tables, which is all a theme's fonts are read for.
fn font(family: &str, weight: u16, typographic: Option<&str>) -> Vec<u8> {
    let names: Vec<(u16, &str)> =
        [(1, family), (2, "Regular")].into_iter().chain(typographic.map(|name| (16, name))).collect();
    let mut name = [0, names.len() as u16, 6 + 12 * names.len() as u16].map(u16::to_be_bytes).concat();
    let mut strings = Vec::new();
    for (id, value) in names {
        let text: Vec<u8> = value.encode_utf16().flat_map(u16::to_be_bytes).collect();
        name.extend([3, 1, 0x409, id, text.len() as u16, strings.len() as u16].map(u16::to_be_bytes).concat());
        strings.extend(text);
    }
    name.extend(strings);
    let mut os2 = vec![0; 78];
    os2[4..6].copy_from_slice(&weight.to_be_bytes());
    os2[62..64].copy_from_slice(&(1u16 << 6).to_be_bytes());

    let mut file = 0x0001_0000u32.to_be_bytes().to_vec();
    file.extend([2, 0, 0, 0].map(u16::to_be_bytes).concat());
    let mut offset = 12 + 16 * 2;
    for (tag, data) in [(b"OS/2", &os2), (b"name", &name)] {
        file.extend(tag);
        file.extend([0, offset, data.len() as u32].map(u32::to_be_bytes).concat());
        offset += data.len() as u32;
    }
    file.extend(os2);
    file.extend(name);
    file
}

fn ship(deck: &DeckFixture, file: &str, bytes: &[u8]) {
    fs::create_dir_all(deck.path_to("theme/fonts")).unwrap();
    fs::write(deck.path_to("theme/fonts").join(file), bytes).unwrap();
}

#[test]
fn the_deck_carries_the_themes_faces_for_the_page_to_load_and_the_server_serves_them() {
    let deck = DeckFixture::new();
    ship(&deck, "Plex-Light.ttf", &font("Plex Light", 300, Some("Plex")));
    let presentation = deck.load();
    let url = |path: &str, _: Option<&str>| {
        format!("url:{}", Path::new(path).file_name().unwrap().to_str().unwrap())
    };

    let payload = PayloadBuilder::build(&presentation, 1, url, None);

    let face = |family: &str, weight| FontFacePayload {
        family: family.to_string(),
        weight,
        style: "normal".to_string(),
        url: "url:Plex-Light.ttf".to_string(),
    };
    assert_eq!(payload.fonts, [face("Plex", 300), face("Plex Light", 400)]);
    let shipped = deck.path_to("theme/fonts/Plex-Light.ttf");
    assert!(PayloadBuilder::presentation_media(&presentation).contains(shipped.to_str().unwrap()));
    assert_eq!(PayloadBuilder::served_type("Plex-Light.ttf"), Some("font/ttf"));
}

#[test]
fn the_html_export_inlines_the_themes_fonts() {
    let deck = DeckFixture::new();
    ship(&deck, "Plex-Regular.ttf", &font("Plex", 400, None));
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../src/Pintura/wwwroot");
    let pictures = PictureCache::new(deck.root.join("pictures"));
    let options = HtmlOptions { books: None, pictures: Some(&pictures), progress: None };

    let html = HtmlExport::build(&deck.load(), &assets, &options).unwrap();

    assert!(html.contains("\"url\":\"data:font/ttf;base64,"));
}

#[test]
fn the_html_export_warns_of_a_font_the_theme_doesnt_ship() {
    let deck = DeckFixture::new();
    deck.write("theme/theme.yaml", &THEME.replace("heading: Georgia", "heading: DM Sans"));
    deck.write(
        "deck/slides/two.yaml",
        r#"layout: content
title: Results
elements:
  - id: quote
    text: "[Plex]{font=\"Plex Medm\"} and [Garamond]{font=\"EB Garamond\"}"
    frame: content"#,
    );
    ship(&deck, "Plex-Medium.ttf", &font("Plex Medm", 500, Some("Plex")));

    assert_eq!(
        HtmlExport::warnings(&deck.load()),
        [
            "DM Sans isn't in the theme's fonts/, so readers without it installed see the text in it in another font",
            "EB Garamond isn't in the theme's fonts/, so readers without it installed see the text in it in another font",
        ]
    );
}

#[test]
fn the_html_export_doesnt_warn_of_a_font_every_desktop_and_iphone_has() {
    assert!(HtmlExport::warnings(&DeckFixture::new().load()).is_empty());
}
