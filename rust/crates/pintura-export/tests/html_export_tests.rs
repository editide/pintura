#[path = "../../pintura-edit/tests/common/mod.rs"]
mod common;

use std::collections::HashSet;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chrono::NaiveDate;
use common::DeckFixture;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder, ImageFormat, Rgb, RgbImage, RgbaImage};
use indexmap::IndexMap;
use moxcms::ColorProfile;
use pintura_edit::{PickChange, PickEditor, Snapshot};
use pintura_export::{HtmlExport, HtmlOptions, PictureCache};
use pintura_loader::{BookError, BookLine, BookReader, BookView, load_presentation};
use pintura_model::Presentation;
use regex::Regex;
use serde_json::Value;

const BOOK_PAGE: &str =
    r#"<html><script type="application/json">{}</script><script>refresh();</script></html>"#;

/// A book's page as Libreta exports it, holding the script elements a real one does.
#[derive(Default)]
struct PagedBooks {
    exported: Mutex<Vec<String>>,
}

impl BookReader for PagedBooks {
    fn lines(&self, _: &str) -> Result<IndexMap<String, BookLine>, BookError> {
        Ok(IndexMap::new())
    }

    fn view(&self, _: &str, _: &str) -> Result<BookView, BookError> {
        Err(BookError("no views".to_string()))
    }

    fn page(&self, root: &str) -> Result<String, BookError> {
        self.exported.lock().unwrap().push(root.to_string());
        Ok(BOOK_PAGE.to_string())
    }
}

fn repository() -> PathBuf {
    pintura_model::full_path(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.."))
}

fn assets() -> PathBuf {
    repository().join("src/Pintura/wwwroot")
}

fn example() -> Presentation {
    load_presentation(&repository().join("presentations/example"), None, None, None).unwrap()
}

/// Exports with its own picture cache, so no test reads what another, or the user, encoded.
fn export(presentation: &Presentation, books: Option<&dyn BookReader>) -> String {
    let scratch = DeckFixture::new();
    let pictures = PictureCache::new(scratch.root.join("pictures"));
    let options = HtmlOptions { books, pictures: Some(&pictures), progress: None };
    HtmlExport::build(presentation, &assets(), &options).unwrap()
}

fn embedded(html: &str, id: &str) -> Option<Value> {
    let pattern = format!(r#"(?s)<script type="application/json" id="{id}">(.*?)</script>"#);
    let found = Regex::new(&pattern).unwrap().captures(html)?;
    Some(serde_json::from_str(&found[1]).unwrap())
}

fn deck(html: &str) -> Value {
    embedded(html, "deck").unwrap()
}

fn words(html: &str) -> String {
    let article = Regex::new(r#"(?s)<article class="deck-text".*?</article>"#).unwrap();
    article.find(html).unwrap().as_str().to_string()
}

fn pictures(deck: &Value) -> Vec<String> {
    deck["slides"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|slide| slide["items"].as_array().unwrap())
        .filter_map(|item| item["picture"].as_str().map(str::to_string))
        .collect()
}

fn carried(html: &str, kind: &str) -> Vec<u8> {
    let found = pictures(&deck(html));
    assert_eq!(found.len(), 1);
    let data = found[0].strip_prefix(&format!("data:{kind};base64,"));
    STANDARD.decode(data.unwrap_or_else(|| panic!("not {kind}: {:.40}", found[0]))).unwrap()
}

fn place(deck: &DeckFixture, name: &str, picture: &[u8]) {
    deck.write(&format!("deck/media/{name}"), "");
    fs::write(deck.root.join("deck/media").join(name), picture).unwrap();
    deck.write(
        "deck/slides/two.yaml",
        &format!("layout: content\nelements:\n  - id: picture\n    picture: ../media/{name}\n    frame: [40, 100, 400, 300]"),
    );
}

fn with_book(deck: &DeckFixture) {
    deck.write("book/book.yaml", "name: Acme");
    deck.write(
        "deck/presentation.yaml",
        "name: Test deck\ntheme: ../theme\nbooks:\n  - id: acme\n    path: ../book\nslides:\n  - one\n  - two\n",
    );
}

fn load_with(deck: &DeckFixture, books: &dyn BookReader) -> Presentation {
    load_presentation(&deck.root.join("deck"), Some(&deck.root), Some(books), None).unwrap()
}

/// The same numbers every run, for grain and strokes.
struct Noise(u32);

impl Noise {
    fn next(&mut self, low: i32, high: i32) -> i32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        low + ((self.0 >> 16) as i32) % (high - low)
    }
}

/// Smooth color with grain, which a lossy encoding shrinks far more than a lossless one.
fn photograph() -> RgbImage {
    let mut noise = Noise(7);
    RgbImage::from_fn(400, 300, |x, y| {
        let grain = noise.next(-12, 13);
        let channel = |value: i32| (value + grain).clamp(0, 255) as u8;
        Rgb([channel(x as i32 * 255 / 400), channel(y as i32 * 255 / 300), channel(160)])
    })
}

/// Flat colors and hard edges, which a lossless encoding keeps exactly at less than the lossy size.
fn flat() -> RgbImage {
    let mut image = RgbImage::from_pixel(400, 300, Rgb([255, 255, 255]));
    let mut noise = Noise(7);
    for line in 0..20 {
        let mut x = 10;
        while x < 390 {
            for (column, row) in (0..noise.next(1, 3)).zip(std::iter::repeat(noise.next(4, 9))) {
                for down in 0..row {
                    image.put_pixel((x + column) as u32, (10 + line * 14 + down) as u32, Rgb([0x22; 3]));
                }
            }
            x += noise.next(3, 9);
        }
    }
    image
}

fn png(image: &RgbImage) -> Vec<u8> {
    let mut bytes = Vec::new();
    image.write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png).unwrap();
    bytes
}

fn png_with_profile(image: &RgbImage, profile: &ColorProfile) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = PngEncoder::new(&mut bytes);
    encoder.set_icc_profile(profile.encode().unwrap()).unwrap();
    encoder.write_image(image, image.width(), image.height(), ExtendedColorType::Rgb8).unwrap();
    bytes
}

#[test]
fn the_page_carries_the_deck_and_its_pictures_and_asks_no_server_for_anything() {
    let presentation = example();

    let html = export(&presentation, None);

    let root = repository();
    for absent in ["api/", root.to_str().unwrap(), "<script src=", "<link "] {
        assert!(!html.contains(absent), "{absent}");
    }
    let deck = deck(&html);
    assert_eq!(deck["slides"].as_array().unwrap().len(), presentation.slides.len());
    let pictures = pictures(&deck);
    assert!(!pictures.is_empty());
    assert!(pictures.iter().all(|picture| picture.starts_with("data:image/svg+xml;base64,")));
}

#[test]
fn the_page_names_no_file_on_this_machine() {
    let html = export(&example(), None);

    assert!(!html.contains("\"fieldEdit\""));
    assert!(!html.contains(".yaml\""));
}

#[test]
fn the_page_carries_only_the_slide_and_viewer_styles_without_interface_fonts() {
    let html = export(&DeckFixture::new().load(), None);

    for absent in ["url(\"fonts/", "data:font/woff2;base64,", ".inspector-panel"] {
        assert!(!html.contains(absent), "{absent}");
    }
}

#[test]
fn text_that_closes_a_script_or_opens_a_comment_stays_inside_the_deck() {
    for (title, loose, kept) in [
        ("</script><b>loose</b>", "<b>loose</b>", "loose"),
        ("Q2 <!--<script> update", "<!--<script>", "update"),
    ] {
        let fixture = DeckFixture::new();
        fixture.write("deck/slides/two.yaml", &format!("layout: content\ntitle: \"{title}\""));

        let html = export(&fixture.load(), None);

        assert!(!html.contains(loose));
        assert!(deck(&html)["slides"][1].to_string().contains(kept));
    }
}

#[test]
fn the_page_carries_no_reviewers_comments() {
    let fixture = DeckFixture::new();
    fixture.write(
        "deck/comments.yaml",
        "- { id: a1, slide: one, at: [0, 0], text: PRIVATE_NOTE, done: PRIVATE_RESOLUTION }\n\
         - { id: b2, slide: two, at: [0, 0], text: PRIVATE_OTHER, skipped: PRIVATE_REASON }\n",
    );

    let html = export(&fixture.load(), None);

    assert!(!html.contains("PRIVATE_"));
}

fn offering() -> DeckFixture {
    let fixture = DeckFixture::new();
    fixture.write(
        "deck/picks.yaml",
        "- id: p4kx\n  by: Claude\n  date: 2026-11-02 10:14\n  rev: 3f9a1c2\n  variants:\n\
         \x20   - slide: two\n      intent: Two charts, side by side\n\
         \x20   - slide: stacked\n      intent: One stacked chart\n\
         \x20   - slide: waterfall\n      intent: A waterfall\n",
    );
    fixture.write(
        "deck/presentation.yaml",
        "name: Test deck\ntheme: ../theme\nfields:\n  footer: Confidential\nslides:\n  - one\n  - section: Results\n  - pick: p4kx\n",
    );
    fixture.write("deck/slides/stacked.yaml", "layout: content\ntitle: Stacked");
    fixture.write("deck/slides/waterfall.yaml", "layout: content\ntitle: Waterfall");
    fixture
}

#[test]
fn the_page_draws_an_open_picks_first_variant_and_carries_none_of_the_others_or_their_intents() {
    let html = export(&offering().load(), None);

    let deck = deck(&html);
    let ids: Vec<_> =
        deck["slides"].as_array().unwrap().iter().map(|slide| slide["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["one", "two"]);
    assert!(!deck.to_string().contains("\"Waterfall\""));
    for absent in ["Two charts, side by side", "One stacked chart", "p4kx"] {
        assert!(!html.contains(absent), "{absent}");
    }
}

#[test]
fn the_page_carries_no_resolved_pick_nor_why_the_reviewer_chose_it() {
    for keep in [Some("stacked"), None] {
        let fixture = offering();
        let change = PickChange {
            pick: Some("p4kx".to_string()),
            keep: keep.map(str::to_string),
            why: Some("PRIVATE_WHY".to_string()),
            ..Default::default()
        };
        let now = NaiveDate::from_ymd_opt(2026, 11, 2).unwrap().and_hms_opt(18, 40, 0).unwrap();
        let seen = Snapshot { rev: "8b21d07".to_string(), shared: false, slides: HashSet::new() };
        PickEditor::apply(&fixture.load(), &change, "Daniel", now, Some(&seen), None).unwrap();

        let html = export(&fixture.load(), None);

        assert!(!html.contains("PRIVATE_"));
        assert!(!html.contains("p4kx"));
    }
}

#[test]
fn the_page_carries_each_books_own_page_whole() {
    let fixture = DeckFixture::new();
    with_book(&fixture);
    let books = PagedBooks::default();

    let html = export(&load_with(&fixture, &books), Some(&books));

    assert_eq!(embedded(&html, "books").unwrap()["acme"], BOOK_PAGE);
    assert_eq!(*books.exported.lock().unwrap(), [fixture.root.join("book").to_str().unwrap()]);
}

#[test]
fn a_presentation_reading_no_book_carries_none() {
    let books = PagedBooks::default();

    let html = export(&DeckFixture::new().load(), Some(&books));

    assert!(embedded(&html, "books").is_none());
    assert!(books.exported.lock().unwrap().is_empty());
}

#[test]
fn the_export_reports_the_pictures_as_it_encodes_them_then_the_books_it_waits_on() {
    let fixture = DeckFixture::new();
    place(&fixture, "filing.png", &png(&flat()));
    with_book(&fixture);
    let books = PagedBooks::default();
    let cache = PictureCache::new(fixture.root.join("pictures"));
    let reports = Mutex::new(Vec::new());
    let report = |stage: &str, fraction| reports.lock().unwrap().push((stage.to_string(), fraction));

    let options =
        HtmlOptions { books: Some(&books), pictures: Some(&cache), progress: Some(&report) };
    HtmlExport::build(&load_with(&fixture, &books), &assets(), &options).unwrap();

    let expected = [
        ("Exporting pictures".to_string(), Some(0.0)),
        ("Exporting pictures".to_string(), Some(1.0)),
        ("Exporting the book".to_string(), None),
    ];
    assert_eq!(*reports.lock().unwrap(), expected);
}

#[test]
fn a_picture_encoded_for_one_export_is_read_from_the_cache_by_the_next() {
    let fixture = DeckFixture::new();
    place(&fixture, "photo.png", &png(&photograph()));
    let folder = fixture.root.join("pictures");
    let build = || {
        let pictures = PictureCache::new(&folder);
        let options = HtmlOptions { pictures: Some(&pictures), ..Default::default() };
        HtmlExport::build(&fixture.load(), &assets(), &options).unwrap()
    };
    let mut kept = carried(&build(), "image/webp");
    kept.pop();
    let entries: Vec<_> = fs::read_dir(&folder).unwrap().collect();
    assert_eq!(entries.len(), 1);
    fs::write(entries[0].as_ref().unwrap().path(), &kept).unwrap();

    assert_eq!(carried(&build(), "image/webp"), kept);
}

#[test]
fn a_missing_picture_fails_the_export_naming_it() {
    let fixture = DeckFixture::new();
    place(&fixture, "photo.png", &png(&flat()));
    let presentation = fixture.load();
    fs::remove_file(fixture.root.join("deck/media/photo.png")).unwrap();
    let pictures = PictureCache::new(fixture.root.join("pictures"));

    let options = HtmlOptions { pictures: Some(&pictures), ..Default::default() };
    let error = HtmlExport::build(&presentation, &assets(), &options).unwrap_err();

    assert!(error.contains("photo.png"), "{error}");
}

#[test]
fn a_photograph_is_carried_as_lossy_webp() {
    let fixture = DeckFixture::new();
    let photo = png(&photograph());
    place(&fixture, "photo.png", &photo);

    let carried = carried(&export(&fixture.load(), None), "image/webp");

    assert!(carried.len() < photo.len() / 4);
    let decoded = webp::Decoder::new(&carried).decode().unwrap();
    assert_eq!((decoded.width(), decoded.height()), (400, 300));
}

#[test]
fn a_flat_picture_is_carried_as_webp_with_every_pixel_kept() {
    let fixture = DeckFixture::new();
    let image = flat();
    let original = png(&image);
    place(&fixture, "filing.png", &original);

    let carried = carried(&export(&fixture.load(), None), "image/webp");

    assert!(carried.len() < original.len());
    assert_eq!(&*webp::Decoder::new(&carried).decode().unwrap(), image.as_raw().as_slice());
}

#[test]
fn a_flat_picture_keeps_its_translucent_pixels() {
    let fixture = DeckFixture::new();
    let mut image = RgbaImage::from_pixel(200, 100, image::Rgba([200, 30, 30, 128]));
    for x in 0..100 {
        image.put_pixel(x, 50, image::Rgba([10, 20, 30, 255]));
    }
    let mut original = Vec::new();
    image.write_to(&mut Cursor::new(&mut original), ImageFormat::Png).unwrap();
    place(&fixture, "glass.png", &original);

    let carried = carried(&export(&fixture.load(), None), "image/webp");

    assert_eq!(&*webp::Decoder::new(&carried).decode().unwrap(), image.as_raw().as_slice());
}

#[test]
fn a_picture_smaller_than_its_webp_is_carried_as_it_is() {
    let fixture = DeckFixture::new();
    let mut noise = Noise(7);
    let static_noise = RgbImage::from_fn(400, 300, |_, _| Rgb([noise.next(0, 256) as u8; 3]));
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, 10).encode_image(&static_noise).unwrap();
    place(&fixture, "photo.jpg", &jpeg);

    assert_eq!(carried(&export(&fixture.load(), None), "image/jpeg"), jpeg);
}

#[test]
fn a_picture_in_its_own_colors_is_carried_as_it_is_and_an_srgb_one_is_not() {
    let wide = png_with_profile(&flat(), &ColorProfile::new_display_p3());
    let fixture = DeckFixture::new();
    place(&fixture, "wide.png", &wide);
    assert_eq!(carried(&export(&fixture.load(), None), "image/png"), wide);

    place(&fixture, "plain.png", &png_with_profile(&flat(), &ColorProfile::new_srgb()));
    carried(&export(&fixture.load(), None), "image/webp");
}

#[test]
fn a_photo_turned_by_its_orientation_is_carried_as_it_is() {
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, 100).encode_image(&flat()).unwrap();
    let mut exif = b"\xff\xe1\x00\x22Exif\0\0MM\0\x2a\0\0\0\x08\0\x01".to_vec();
    exif.extend(b"\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0");
    jpeg.splice(2..2, exif);
    let fixture = DeckFixture::new();
    place(&fixture, "turned.jpg", &jpeg);

    assert_eq!(carried(&export(&fixture.load(), None), "image/jpeg"), jpeg);
}

#[test]
fn the_page_reads_as_text_before_any_script_runs() {
    let html = export(&example(), None);

    let words = words(&html);
    for expected in [
        "<h1>Acme Q2 2026 Board Update</h1>",
        "<h2>Connectivity funds the build-out in AI</h2>",
        "$4.4B operating income in 2025",
        "<a href=\"https://example.com/acme/s-1a\">Acme S-1/A</a>",
        "<td>H1 2026</td>",
        "<th scope=\"row\">2023</th><td>$3.6B</td>",
    ] {
        assert!(words.contains(expected), "{expected}");
    }
    assert!(html.find("deck-text").unwrap() < html.find("<script").unwrap());
    // What the layout repeats on every slide is left out.
    assert!(!words.contains("Confidential. Prepared for board discussion."));
}

#[test]
fn the_pages_text_escapes_what_the_slides_say() {
    let fixture = DeckFixture::new();
    fixture.write("deck/slides/one.yaml", "layout: cover\ntitle: \"<b>R&D</b>\"");

    let html = export(&fixture.load(), None);

    assert!(words(&html).contains("<h2>&lt;b&gt;R&amp;D&lt;/b&gt;</h2>"));
}
