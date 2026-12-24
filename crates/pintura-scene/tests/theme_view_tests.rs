mod common;

use common::{default_deck, orig, parse_markup};
use indexmap::IndexMap;
use pintura_model::{
    Chart, ChartSeries, Color, Element, FileSystem, FontFace, Frame, LoadError, Origin, Pick,
    Placeholder, Presentation, Run, Slide, Stroke, Variant, json,
};
use pintura_scene::{
    OriginPayload, PayloadBuilder, StrayColorPayload, StyleSamplePayload, ThemeView,
    ThemeViewPayload, UsesPayload, detail_at, layout_detail_at,
};
use std::collections::HashMap;
use std::io;
use std::path::Path;

fn deck_fixture() -> Presentation {
    let mut deck = default_deck();
    deck.theme.origins.insert(
        "named_colors.muted".to_string(),
        orig("theme/theme.yaml", 18, 3, "named_colors.muted"),
    );
    deck.theme.origins.insert(
        "fonts.heading".to_string(),
        orig("theme/theme.yaml", 21, 3, "fonts.heading"),
    );
    deck.theme.origins.insert(
        "fonts.body".to_string(),
        orig("theme/theme.yaml", 22, 3, "fonts.body"),
    );
    for (idx, name) in ["title", "caption", "lead", "callout", "emphasis", "negative"]
        .iter()
        .enumerate()
    {
        deck.theme.styles.origins.insert(
            format!("styles.{name}"),
            orig("theme/styles.yaml", 21 + idx, 3, &format!("styles.{name}")),
        );
    }
    deck.theme.styles.origins.insert(
        "charts.minimal".to_string(),
        orig("theme/styles.yaml", 35, 3, "charts.minimal"),
    );
    for (idx, name) in ["billions", "dollars", "long_date"].iter().enumerate() {
        deck.theme.styles.origins.insert(
            format!("formats.{name}"),
            orig("theme/styles.yaml", 39 + idx, 3, &format!("formats.{name}")),
        );
    }
    deck.theme.styles.origins.insert(
        "tables.plain".to_string(),
        orig("theme/styles.yaml", 45, 3, "tables.plain"),
    );
    deck
}

fn build(deck: &Presentation) -> ThemeViewPayload {
    ThemeView::build(deck, |path, _| path.to_string(), None)
}

#[test]
fn a_named_color_counts_its_uses_toward_the_theme_color_it_names() {
    let deck = deck_fixture();

    let theme = build(&deck);

    let muted = theme
        .named
        .iter()
        .find(|c| c.name == "muted")
        .expect("muted named color");
    assert_eq!(muted.value, "dark1 lighter 50");
    assert_eq!(
        muted.origin,
        Some(OriginPayload {
            file: "theme/theme.yaml".to_string(),
            line: 18,
        })
    );
    assert_eq!(muted.uses.slides, vec!["one", "two"]);
    let dark1 = theme
        .colors
        .iter()
        .find(|c| c.name == "dark1")
        .expect("dark1");
    assert!(dark1.uses.elements > muted.uses.elements);
    let accent6 = theme
        .colors
        .iter()
        .find(|c| c.name == "accent6")
        .expect("accent6");
    assert_eq!(accent6.uses.elements, 0);
}

#[test]
fn a_theme_color_lists_the_shades_powerpoint_offers() {
    let deck = deck_fixture();

    let theme = build(&deck);
    let dark1 = theme
        .colors
        .iter()
        .find(|c| c.name == "dark1")
        .expect("dark1");

    assert_eq!(dark1.hex, "#000000");
    let labels: Vec<&str> = dark1.shades.iter().map(|s| s.label.as_str()).collect();
    assert_eq!(
        labels,
        vec![
            "lighter 80",
            "lighter 60",
            "lighter 40",
            "darker 25",
            "darker 50"
        ]
    );
    assert_eq!(dark1.shades[0].hex, "#CCCCCC");
}

#[test]
fn a_hex_color_outside_the_palette_is_listed_with_the_slides_using_it() {
    let mut deck = deck_fixture();
    deck.slides[1].elements = vec![Element {
        id: "box".to_string(),
        kind: "shape".to_string(),
        shape: Some("rectangle".to_string()),
        fill: Some(Color::hex("#123456")),
        frame: Some(Frame {
            rect: vec![40.0, 100.0, 880.0, 380.0],
            area: Some("content".to_string()),
        }),
        origin: orig("deck/slides/two.yaml", 4, 5, "elements.box"),
        origins: IndexMap::from([
            (
                "shape".to_string(),
                orig("deck/slides/two.yaml", 5, 7, "elements.box.shape"),
            ),
            (
                "fill".to_string(),
                orig("deck/slides/two.yaml", 6, 7, "elements.box.fill"),
            ),
            (
                "frame".to_string(),
                orig("deck/slides/two.yaml", 7, 7, "elements.box.frame"),
            ),
        ]),
        ..Default::default()
    }];

    let stray = build(&deck).stray;

    assert_eq!(
        stray,
        vec![StrayColorPayload {
            hex: "#123456".to_string(),
            uses: UsesPayload {
                elements: 1,
                slides: vec!["two".to_string()],
            },
        }]
    );
}

#[test]
fn a_style_shows_its_text_over_the_base_with_the_keys_it_sets_and_its_uses() {
    let deck = deck_fixture();

    let styles = build(&deck).styles;

    let caption = styles.iter().find(|s| s.name == "caption").unwrap();
    assert_eq!(caption.family, "Arial");
    assert_eq!(caption.size, 11.0);
    assert_eq!(caption.color, "muted");
    assert_eq!(caption.own, vec!["size", "color"]);
    let expected_sets = IndexMap::from([
        ("size".to_string(), "11".to_string()),
        ("color".to_string(), "muted".to_string()),
    ]);
    assert_eq!(caption.sets, expected_sets);
    assert_eq!(caption.uses.slides, vec!["one", "two"]);
    assert_eq!(
        styles.iter().find(|s| s.name == "title").unwrap().family,
        "Georgia"
    );
    assert_eq!(
        styles
            .iter()
            .find(|s| s.name == "callout")
            .unwrap()
            .uses
            .elements,
        0
    );
}

#[test]
fn the_base_text_is_shown_with_the_line_it_starts_on() {
    let deck = deck_fixture();

    let text = build(&deck).text;

    assert_eq!(text.family, "Arial");
    assert_eq!(text.size, 16.0);
    assert_eq!(text.color, "dark1");
    assert_eq!(
        text.origin,
        Some(OriginPayload {
            file: "theme/styles.yaml".to_string(),
            line: 2,
        })
    );
}

#[test]
fn a_style_samples_the_longest_short_text_the_deck_draws_in_it() {
    let mut deck = deck_fixture();
    let markup = "Plain, then [revenue rose sharply]{.lead}\n{.lead}\nA lead paragraph far too long to stand for the style in a specimen line of the theme view";
    deck.slides[1].elements = vec![Element {
        id: "note".to_string(),
        kind: "text".to_string(),
        text: Some(parse_markup(&deck, "deck/slides/two.yaml", 5, markup)),
        frame: Some(Frame {
            rect: vec![40.0, 100.0, 880.0, 380.0],
            area: Some("content".to_string()),
        }),
        origin: orig("deck/slides/two.yaml", 4, 5, "elements.note"),
        ..Default::default()
    }];

    let styles = build(&deck).styles;

    assert_eq!(
        styles.iter().find(|s| s.name == "caption").unwrap().sample,
        Some(StyleSamplePayload {
            text: "Confidential".to_string(),
            slide: "one".to_string(),
        })
    );
    assert_eq!(
        styles.iter().find(|s| s.name == "title").unwrap().sample,
        Some(StyleSamplePayload {
            text: "Results in Results".to_string(),
            slide: "two".to_string(),
        })
    );
    assert_eq!(
        styles.iter().find(|s| s.name == "lead").unwrap().sample,
        Some(StyleSamplePayload {
            text: "revenue rose sharply".to_string(),
            slide: "two".to_string(),
        })
    );
    assert_eq!(
        styles.iter().find(|s| s.name == "callout").unwrap().sample,
        None
    );
}

#[test]
fn a_font_lists_the_styles_drawn_in_it() {
    let deck = deck_fixture();

    let fonts = build(&deck).fonts;

    let formatted: Vec<String> = fonts
        .into_iter()
        .map(|f| format!("{} {} {}", f.role, f.family, f.styles.join(",")))
        .collect();
    assert_eq!(
        formatted,
        vec![
            "heading Georgia title",
            "body Arial caption,lead,callout,emphasis,negative",
        ]
    );
}

#[test]
fn a_layout_is_drawn_with_its_title_and_placeholders_holding_their_names() {
    let deck = deck_fixture();

    let layouts = build(&deck).layouts;
    let cover = layouts.iter().find(|l| l.id == "cover").unwrap();

    assert_eq!(cover.name, "Cover");
    assert_eq!(cover.file, "theme/layouts/cover.yaml");
    assert_eq!(cover.slides, vec!["one"]);
    let texts: Vec<String> = cover
        .slide
        .items
        .as_ref()
        .unwrap()
        .iter()
        .map(|item| {
            item.text.as_ref().unwrap().paragraphs[0]
                .runs
                .iter()
                .map(|r| r.text.as_str())
                .collect::<String>()
        })
        .collect();
    assert_eq!(texts, vec!["Title", "Subtitle"]);
}

#[test]
fn a_format_spells_a_sample_number_and_its_negative() {
    let deck = deck_fixture();

    let formats = build(&deck).formats;
    let billions = formats.iter().find(|f| f.name == "billions").unwrap();

    assert_eq!(billions.positive, "$1,234.6B");
    assert_eq!(billions.negative.as_deref(), Some("($1,234.6B)"));
    assert_eq!(billions.negative_hex.as_deref(), Some("#C00000"));
    assert_eq!(billions.origin.as_ref().unwrap().file, "theme/styles.yaml");
}

#[test]
fn a_table_style_shows_its_header_a_body_row_and_its_other_row_styles() {
    let deck = deck_fixture();

    let tables = build(&deck).tables;
    assert_eq!(tables.len(), 1);
    let plain = &tables[0];

    let row_names: Vec<&str> = plain.rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(row_names, vec!["header", "body", "total"]);
    assert_eq!(plain.rows[0].fill.as_deref(), Some("#E7E6E6"));
    assert_eq!(plain.rows[0].text.bold, Some(true));
    assert_eq!(plain.rows[2].border_bottom.as_ref().unwrap().width, 2.0);
    assert!(plain.banded.is_some());
}

#[test]
fn a_table_row_border_without_a_width_is_omitted_as_the_table_does() {
    let mut deck = deck_fixture();
    let total = deck
        .theme
        .styles
        .tables
        .get_mut("plain")
        .unwrap()
        .rows
        .get_mut("total")
        .unwrap();
    total.border_top = Some(Stroke {
        color: Some(Color::theme("dark1")),
        width: None,
        origins: IndexMap::from([(
            "color".to_string(),
            orig("theme/styles.yaml", 47, 38, "tables.plain.total.border_top.color"),
        )]),
        ..Default::default()
    });

    let tables = build(&deck).tables;
    let total_row = tables[0]
        .rows
        .iter()
        .find(|r| r.name == "total")
        .unwrap();

    assert!(total_row.border_top.is_none());
    assert_eq!(total_row.border_bottom.as_ref().unwrap().width, 2.0);
}

#[test]
fn a_series_color_counts_only_the_charts_with_a_series_that_reaches_it() {
    let mut deck = deck_fixture();
    deck.charts.insert(
        "revenue".to_string(),
        Chart {
            id: "revenue".to_string(),
            chart_type: "clustered_column".to_string(),
            data: "revenue.csv".to_string(),
            series_in: "rows".to_string(),
            categories: vec!["2024".to_string(), "2025".to_string()],
            series: vec![
                ChartSeries {
                    name: "Space".to_string(),
                    values: vec![Some(3796.0), Some(4086.0)],
                },
                ChartSeries {
                    name: "AI".to_string(),
                    values: vec![Some(2620.0), Some(-3201.0)],
                },
            ],
            origin: orig("deck/charts/revenue.yaml", 1, 1, ""),
            origins: IndexMap::from([
                (
                    "type".to_string(),
                    orig("deck/charts/revenue.yaml", 1, 1, "type"),
                ),
                (
                    "data".to_string(),
                    orig("deck/charts/revenue.yaml", 2, 1, "data"),
                ),
            ]),
            ..Default::default()
        },
    );
    deck.slides = vec![Slide {
        id: "chart".to_string(),
        number: 1,
        layout: "content".to_string(),
        elements: vec![Element {
            id: "chart".to_string(),
            kind: "chart".to_string(),
            chart: Some("revenue".to_string()),
            frame: Some(Frame {
                rect: vec![40.0, 100.0, 430.0, 380.0],
                area: Some("left".to_string()),
            }),
            origin: orig("deck/slides/chart.yaml", 3, 5, "elements.chart"),
            ..Default::default()
        }],
        origin: orig("deck/slides/chart.yaml", 1, 1, ""),
        ..Default::default()
    }];

    let series = build(&deck).charts.series_colors;
    let counts: Vec<usize> = series.iter().map(|c| c.uses.elements).collect();

    assert_eq!(counts, vec![1, 1, 0]);
}

#[test]
fn theme_view_serializes_with_camel_case_clean_floats_and_omits_nulls() {
    let deck = deck_fixture();
    let payload = build(&deck);
    let raw = json::to_string(&payload).expect("serialize ThemeViewPayload");
    let value: serde_json::Value = serde_json::from_str(&raw).expect("valid JSON");

    assert_eq!(value["name"], "Test");
    assert_eq!(value["file"], "theme/theme.yaml");
    assert_eq!(value["background"], "#FFFFFF");
    assert_eq!(value["text"]["size"], 16);
    assert!(value["text"].get("sample").is_none());
    assert_eq!(
        value["styles"][0]["name"],
        "title"
    );
    assert_eq!(value["styles"][0]["size"], 28);
    assert!(value["formats"][2].get("negative").is_none());
    assert!(value["formats"][2].get("negativeHex").is_none());
    assert_eq!(value["formats"][2]["positive"], "March 31, 2026");
}

struct StubFiles {
    stamps: HashMap<String, String>,
}

impl FileSystem for StubFiles {
    fn exists(&self, _path: &Path) -> bool {
        false
    }

    fn directory_exists(&self, _path: &Path) -> bool {
        false
    }

    fn read_all_bytes(&self, _path: &Path) -> io::Result<Vec<u8>> {
        Err(io::Error::new(io::ErrorKind::NotFound, "stub"))
    }

    fn files(&self, _folder: &Path, _pattern: &str) -> Vec<String> {
        Vec::new()
    }

    fn stamp(&self, path: &Path) -> String {
        self.stamps
            .get(&path.to_string_lossy().into_owned())
            .cloned()
            .unwrap_or_else(|| "0".to_string())
    }
}

#[test]
fn media_helpers_match_store_url_media_set_and_served_types() {
    assert_eq!(PayloadBuilder::served_type("a/b.PNG"), Some("image/png"));
    assert_eq!(PayloadBuilder::served_type("a/b.svg"), Some("image/svg+xml"));
    assert_eq!(PayloadBuilder::served_type("a/b.ttf"), Some("font/ttf"));
    assert_eq!(PayloadBuilder::served_type("a/b.otf"), Some("font/otf"));
    assert_eq!(PayloadBuilder::served_type("a/b.yaml"), None);

    let files = StubFiles {
        stamps: HashMap::from([("/tmp/my icon.svg".to_string(), "abc:1".to_string())]),
    };
    assert_eq!(
        PayloadBuilder::media_url(&files, "/tmp/my icon.svg", None),
        "api/media?path=%2Ftmp%2Fmy%20icon.svg&v=abc%3A1"
    );
    assert_eq!(
        PayloadBuilder::media_url(&files, "/tmp/my icon.svg", Some("#FF00AA")),
        "api/media?path=%2Ftmp%2Fmy%20icon.svg&v=abc%3A1&fill=%23FF00AA"
    );

    let mut deck = deck_fixture();
    deck.theme.layouts.get_mut("content").unwrap().elements.push(Element {
        id: "logo".to_string(),
        kind: "picture".to_string(),
        picture_path: Some("/theme/logo.svg".to_string()),
        ..Default::default()
    });
    deck.slides[0].elements.push(Element {
        id: "hero".to_string(),
        kind: "picture".to_string(),
        picture_path: Some("/deck/hero.png".to_string()),
        ..Default::default()
    });
    deck.slides[0].pick = Some("p1".to_string());
    deck.picks.push(Pick {
        id: "p1".to_string(),
        variants: vec![
            Variant {
                slide: "one".to_string(),
                intent: "a".to_string(),
            },
            Variant {
                slide: "one-alt".to_string(),
                intent: "b".to_string(),
            },
        ],
        ..Default::default()
    });
    deck.variants.push(Slide {
        id: "one-alt".to_string(),
        layout: "cover".to_string(),
        pick: Some("p1".to_string()),
        elements: vec![Element {
            id: "alt-pic".to_string(),
            kind: "picture".to_string(),
            picture_path: Some("/deck/alt.webp".to_string()),
            ..Default::default()
        }],
        ..Default::default()
    });
    deck.theme.faces.push(FontFace {
        family: "Georgia".to_string(),
        weight: 400,
        italic: false,
        path: "/theme/fonts/georgia.ttf".to_string(),
    });

    let media = PayloadBuilder::presentation_media(&deck);
    assert!(media.contains("/theme/logo.svg"));
    assert!(media.contains("/deck/hero.png"));
    assert!(media.contains("/deck/alt.webp"));
    assert!(media.contains("/theme/fonts/georgia.ttf"));
    assert_eq!(media.len(), 4);
}

#[test]
fn inspect_detail_at_and_layout_detail_at_handle_valid_and_missing_indices() {
    let mut deck = deck_fixture();
    deck.variants.push(Slide {
        id: "one-alt".to_string(),
        layout: "cover".to_string(),
        title: Some(Placeholder {
            text: Some(vec![Run {
                text: "Alt".to_string(),
                ..Default::default()
            }]),
            origin: Origin::default(),
            ..Default::default()
        }),
        ..Default::default()
    });

    let slide_first = detail_at(&deck, "one", 0).expect("first item on slide one");
    assert_eq!(slide_first.slide, "one");
    assert_eq!(slide_first.id, "title");
    assert_eq!(slide_first.role.as_deref(), Some("title"));

    let variant_first = detail_at(&deck, "one-alt", 0).expect("variant slide found via find");
    assert_eq!(variant_first.slide, "one-alt");
    assert_eq!(variant_first.id, "title");

    assert!(detail_at(&deck, "one", 99).is_none());
    assert!(detail_at(&deck, "missing", 0).is_none());

    let layout_first = layout_detail_at(&deck, "cover", 0).expect("first item on cover layout");
    assert_eq!(layout_first.slide, "cover");
    assert_eq!(layout_first.id, "title");
    let layout_second = layout_detail_at(&deck, "cover", 1).expect("second item on cover layout");
    assert_eq!(layout_second.id, "subtitle");
    assert!(layout_detail_at(&deck, "cover", 2).is_none());
    assert!(layout_detail_at(&deck, "missing", 0).is_none());

    deck.slides[0].error = Some(LoadError::new("broken", Origin::default(), "slides"));
    assert!(detail_at(&deck, "one", 0).is_none());
}
