mod common;

use common::{default_deck, item, orig, parse_markup, shadow_all};
use indexmap::IndexMap;
use pintura_model::{
    Chart, ChartSeries, ChartSeriesOptions, Color, Element, Frame, Level, LoadError, Paragraph,
    Run, Shadow, Stacked, Stroke, StyleShape, Table, TableCell, TableColumn, TableFormatting,
    TableMerge, TableRow, TextProperties,
};
use pintura_scene::{Resolved, SceneBuilder};

#[test]
fn a_layout_title_overrides_the_themes_key_by_key_and_says_where() {
    let deck = default_deck();

    let title = item(&deck, "one", "title");

    assert_eq!(
        title.properties["frame"].value.as_frame().unwrap().rect,
        vec![60.0, 190.0, 840.0, 90.0]
    );
    assert_eq!(
        title.properties["frame"].origin.as_ref().unwrap().to_string(),
        "theme/layouts/cover.yaml:2 title.frame"
    );
    assert_eq!(
        title.properties["size"].origin.as_ref().unwrap().to_string(),
        "theme/styles.yaml:21 styles.title.size"
    );
    assert_eq!(
        title.properties["color"].value.as_color().unwrap(),
        &Color::theme("light1")
    );
}

#[test]
fn theme_elements_draw_first_unless_the_layout_drops_them() {
    let deck = default_deck();

    let cover: Vec<String> = SceneBuilder::build(&deck, &deck.slides[0])
        .unwrap()
        .items
        .into_iter()
        .map(|i| i.id)
        .collect();
    let content: Vec<String> = SceneBuilder::build(&deck, &deck.slides[1])
        .unwrap()
        .items
        .into_iter()
        .map(|i| i.id)
        .collect();

    assert_eq!(cover, vec!["title", "subtitle"]);
    assert_eq!(content, vec!["page", "title"]);
}

#[test]
fn an_elements_entry_naming_the_title_draws_it_there_and_unnamed_placeholders_draw_first() {
    let mut deck = default_deck();
    deck.slides[0].stacked = vec![Stacked {
        id: "title".to_string(),
        over: 1,
    }];
    deck.slides[0].elements = vec![
        Element {
            id: "photo".to_string(),
            kind: "shape".to_string(),
            shape: Some("rectangle".to_string()),
            frame: Some(Frame {
                rect: vec![0.0, 0.0, 960.0, 540.0],
                area: None,
            }),
            origin: orig("deck/slides/one.yaml", 6, 5, "elements.photo"),
            ..Default::default()
        },
        Element {
            id: "note".to_string(),
            kind: "text".to_string(),
            frame: Some(Frame {
                rect: vec![60.0, 400.0, 400.0, 40.0],
                area: None,
            }),
            origin: orig("deck/slides/one.yaml", 10, 5, "elements.note"),
            ..Default::default()
        },
    ];

    let drawn: Vec<String> = SceneBuilder::build(&deck, &deck.slides[0])
        .unwrap()
        .items
        .into_iter()
        .map(|i| i.id)
        .collect();

    assert_eq!(drawn, vec!["subtitle", "photo", "title", "note"]);
}

#[test]
fn fields_fill_in_per_slide() {
    let deck = default_deck();

    let page = item(&deck, "two", "page");
    let title = item(&deck, "two", "title");
    let subtitle = item(&deck, "one", "subtitle");

    assert_eq!(page.paragraphs.as_ref().unwrap()[0].runs.len(), 1);
    assert_eq!(page.paragraphs.as_ref().unwrap()[0].runs[0].text, "2");
    assert_eq!(
        title.paragraphs.as_ref().unwrap()[0].plain_text(),
        "Results in Results"
    );
    assert_eq!(
        subtitle.paragraphs.as_ref().unwrap()[0].runs[0]
            .origin
            .to_string(),
        "deck/presentation.yaml:4 fields.footer"
    );
}

#[test]
fn a_bullet_level_sets_a_default_that_the_boxs_style_overrides() {
    let mut deck = default_deck();
    let plain_ps = parse_markup(&deck, "deck/slides/two.yaml", 5, "- one\n  - two");
    let styled_ps = parse_markup(&deck, "deck/slides/two.yaml", 10, "- one\n  - two");
    deck.slides[1].elements = vec![
        Element {
            id: "plain".to_string(),
            kind: "text".to_string(),
            text: Some(plain_ps),
            frame: Some(Frame {
                rect: vec![40.0, 100.0, 880.0, 380.0],
                area: Some("content".to_string()),
            }),
            origin: orig("deck/slides/two.yaml", 3, 5, "elements.plain"),
            ..Default::default()
        },
        Element {
            id: "styled".to_string(),
            kind: "text".to_string(),
            style: Some("callout".to_string()),
            text: Some(styled_ps),
            frame: Some(Frame {
                rect: vec![40.0, 100.0, 880.0, 380.0],
                area: Some("content".to_string()),
            }),
            origin: orig("deck/slides/two.yaml", 8, 5, "elements.styled"),
            ..Default::default()
        },
    ];

    let plain = item(&deck, "two", "plain");
    let styled = item(&deck, "two", "styled");

    let plain_p1 = &plain.paragraphs.as_ref().unwrap()[1];
    assert_eq!(plain_p1.properties["size"].value.as_f64(), Some(14.0));
    assert_eq!(
        plain_p1.hanging.as_ref().unwrap().value.as_f64(),
        Some(18.0)
    );
    assert_eq!(
        plain_p1.bullet.as_ref().unwrap().value.as_str(),
        Some("–")
    );
    assert_eq!(
        styled.paragraphs.as_ref().unwrap()[1].properties["size"]
            .value
            .as_f64(),
        Some(20.0)
    );
}

#[test]
fn a_boxs_style_chooses_its_bullets_and_a_paragraphs_style_chooses_over_it() {
    let mut deck = default_deck();
    deck.theme.styles.styles.insert(
        "pros".to_string(),
        TextProperties::default(),
    );
    deck.theme.styles.styles.insert(
        "cons".to_string(),
        TextProperties::default(),
    );
    deck.theme.styles.style_levels.insert(
        "pros".to_string(),
        IndexMap::from([(
            1,
            Level {
                bullet: Some("+".to_string()),
                bullet_color: Some(Color::theme("accent6")),
                bullet_size: Some(1.5),
                origins: IndexMap::from([
                    (
                        "bullet".to_string(),
                        orig("theme/styles.yaml", 26, 20, "styles.pros.levels.1.bullet"),
                    ),
                    (
                        "bullet_color".to_string(),
                        orig(
                            "theme/styles.yaml",
                            26,
                            33,
                            "styles.pros.levels.1.bullet_color",
                        ),
                    ),
                    (
                        "bullet_size".to_string(),
                        orig(
                            "theme/styles.yaml",
                            26,
                            56,
                            "styles.pros.levels.1.bullet_size",
                        ),
                    ),
                ]),
                ..Default::default()
            },
        )]),
    );
    deck.theme.styles.style_levels.insert(
        "cons".to_string(),
        IndexMap::from([(
            1,
            Level {
                bullet: Some("–".to_string()),
                origins: IndexMap::from([(
                    "bullet".to_string(),
                    orig("theme/styles.yaml", 27, 20, "styles.cons.levels.1.bullet"),
                )]),
                ..Default::default()
            },
        )]),
    );

    let box_ps = parse_markup(
        &deck,
        "deck/slides/two.yaml",
        5,
        "- pro\n  - detail\n{.cons}\n- con",
    );
    deck.slides[1].elements = vec![Element {
        id: "box".to_string(),
        kind: "text".to_string(),
        style: Some("pros".to_string()),
        text: Some(box_ps),
        frame: Some(Frame {
            rect: vec![40.0, 100.0, 880.0, 380.0],
            area: Some("content".to_string()),
        }),
        origin: orig("deck/slides/two.yaml", 3, 5, "elements.box"),
        ..Default::default()
    }];

    let paragraphs = item(&deck, "two", "box").paragraphs.unwrap();
    assert_eq!(
        paragraphs[0].bullet.as_ref().unwrap().value.as_str(),
        Some("+")
    );
    assert_eq!(
        paragraphs[0]
            .bullet
            .as_ref()
            .unwrap()
            .origin
            .as_ref()
            .unwrap()
            .to_string(),
        "theme/styles.yaml:26 styles.pros.levels.1.bullet"
    );
    assert_eq!(
        paragraphs[0]
            .bullet_color
            .as_ref()
            .unwrap()
            .value
            .as_color(),
        Some(&Color::theme("accent6"))
    );
    assert_eq!(
        paragraphs[0].bullet_size.as_ref().unwrap().value.as_f64(),
        Some(1.5)
    );
    assert_eq!(
        paragraphs[1].bullet.as_ref().unwrap().value.as_str(),
        Some("–")
    );
    assert!(paragraphs[1].bullet_color.is_none());
    assert_eq!(
        paragraphs[2].bullet.as_ref().unwrap().value.as_str(),
        Some("–")
    );
    assert_eq!(
        paragraphs[2]
            .bullet_color
            .as_ref()
            .unwrap()
            .value
            .as_color(),
        Some(&Color::theme("accent6"))
    );
}

#[test]
fn a_level_hangs_by_the_gap_to_the_level_above_unless_it_says_how_far() {
    let mut deck = default_deck();
    let lvl2 = deck.theme.styles.levels.get_mut(&2).unwrap();
    lvl2.hanging = Some(12.0);
    lvl2.origins.insert(
        "hanging".to_string(),
        orig("theme/styles.yaml", 10, 45, "text.levels.2.hanging"),
    );

    deck.theme.styles.styles.insert(
        "wide".to_string(),
        TextProperties::default(),
    );
    deck.theme.styles.style_levels.insert(
        "wide".to_string(),
        IndexMap::from([
            (
                1,
                Level {
                    indent: Some(30.0),
                    origins: IndexMap::from([(
                        "indent".to_string(),
                        orig("theme/styles.yaml", 26, 20, "styles.wide.levels.1.indent"),
                    )]),
                    ..Default::default()
                },
            ),
            (
                2,
                Level {
                    indent: Some(60.0),
                    origins: IndexMap::from([(
                        "indent".to_string(),
                        orig("theme/styles.yaml", 26, 40, "styles.wide.levels.2.indent"),
                    )]),
                    ..Default::default()
                },
            ),
        ]),
    );

    let plain_ps = parse_markup(&deck, "deck/slides/two.yaml", 5, "- one\n  - two");
    let wide_ps = parse_markup(&deck, "deck/slides/two.yaml", 10, "- one\n  - two");
    deck.slides[1].elements = vec![
        Element {
            id: "plain".to_string(),
            kind: "text".to_string(),
            text: Some(plain_ps),
            frame: Some(Frame {
                rect: vec![40.0, 100.0, 880.0, 380.0],
                area: Some("content".to_string()),
            }),
            origin: orig("deck/slides/two.yaml", 3, 5, "elements.plain"),
            ..Default::default()
        },
        Element {
            id: "wide".to_string(),
            kind: "text".to_string(),
            style: Some("wide".to_string()),
            text: Some(wide_ps),
            frame: Some(Frame {
                rect: vec![40.0, 100.0, 880.0, 380.0],
                area: Some("content".to_string()),
            }),
            origin: orig("deck/slides/two.yaml", 8, 5, "elements.wide"),
            ..Default::default()
        },
    ];

    let plain = item(&deck, "two", "plain");
    let wide = item(&deck, "two", "wide");

    let plain_ps = plain.paragraphs.as_ref().unwrap();
    assert_eq!(plain_ps[0].hanging.as_ref().unwrap().value.as_f64(), Some(18.0));
    assert_eq!(plain_ps[1].hanging.as_ref().unwrap().value.as_f64(), Some(12.0));
    assert_eq!(
        plain_ps[1].hanging.as_ref().unwrap().origin.as_ref().unwrap().path,
        "text.levels.2.hanging"
    );

    let wide_ps = wide.paragraphs.as_ref().unwrap();
    assert_eq!(wide_ps[0].hanging.as_ref().unwrap().value.as_f64(), Some(30.0));
    assert_eq!(wide_ps[1].indent.as_ref().unwrap().value.as_f64(), Some(60.0));
    assert_eq!(wide_ps[1].hanging.as_ref().unwrap().value.as_f64(), Some(12.0));
}

#[test]
fn runs_layer_the_paragraph_their_styles_their_properties_and_bold() {
    let mut deck = default_deck();
    let note_ps = parse_markup(
        &deck,
        "deck/slides/two.yaml",
        5,
        "{.lead}\n**[$4.4B]{.emphasis size=30}** operating income",
    );
    deck.slides[1].elements = vec![Element {
        id: "note".to_string(),
        kind: "text".to_string(),
        text: Some(note_ps),
        frame: Some(Frame {
            rect: vec![40.0, 100.0, 880.0, 380.0],
            area: Some("content".to_string()),
        }),
        origin: orig("deck/slides/two.yaml", 3, 5, "elements.note"),
        ..Default::default()
    }];

    let paragraphs = item(&deck, "two", "note").paragraphs.unwrap();
    assert_eq!(paragraphs.len(), 1);
    let paragraph = &paragraphs[0];
    assert_eq!(
        paragraph.properties["size"].origin.as_ref().unwrap().path,
        "styles.lead.size"
    );
    let figure = &paragraph.runs[0];
    assert_eq!(figure.properties["size"].value.as_f64(), Some(30.0));
    assert_eq!(
        figure.properties["color"].origin.as_ref().unwrap().path,
        "styles.emphasis.color"
    );
    assert_eq!(figure.properties["bold"].origin.as_ref().unwrap().line, 6);
    assert_eq!(paragraph.runs[1].properties["size"].value.as_f64(), Some(18.0));
}

#[test]
fn a_shape_starts_from_the_shape_base_and_its_stroke_merges_key_by_key() {
    let mut deck = default_deck();
    deck.slides[1].elements = vec![Element {
        id: "box".to_string(),
        kind: "shape".to_string(),
        shape: Some("chevron".to_string()),
        frame: Some(Frame {
            rect: vec![40.0, 100.0, 880.0, 380.0],
            area: Some("content".to_string()),
        }),
        stroke: Some(Stroke {
            color: Some(Color::theme("accent1")),
            origins: IndexMap::from([(
                "color".to_string(),
                orig("deck/slides/two.yaml", 6, 17, "elements.box.stroke.color"),
            )]),
            ..Default::default()
        }),
        text: Some(parse_markup(&deck, "deck/slides/two.yaml", 7, "Launch")),
        origin: orig("deck/slides/two.yaml", 3, 5, "elements.box"),
        ..Default::default()
    }];

    let box_item = item(&deck, "two", "box");
    assert_eq!(
        box_item.properties["fill"].origin.as_ref().unwrap().to_string(),
        "theme/styles.yaml:16 shape.fill"
    );
    assert_eq!(
        box_item.properties["stroke.color"].value.as_color(),
        Some(&Color::theme("accent1"))
    );
    assert_eq!(
        box_item.properties["stroke.width"]
            .origin
            .as_ref()
            .unwrap()
            .path,
        "shape.stroke.width"
    );
    assert_eq!(
        box_item.properties["align"].origin.as_ref().unwrap().path,
        "shape_text.align"
    );
    assert_eq!(
        box_item.properties["direction"],
        Resolved::new("right", None)
    );
}

#[test]
fn a_named_style_sets_fill_stroke_opacity_and_insets_between_the_shape_base_and_the_element() {
    let mut deck = default_deck();
    deck.theme.styles.styles.insert(
        "badge".to_string(),
        TextProperties {
            size: Some(11.0),
            insets: Some(vec![4.0, 2.0, 4.0, 2.0]),
            origins: IndexMap::from([
                (
                    "size".to_string(),
                    orig("theme/styles.yaml", 27, 12, "styles.badge.size"),
                ),
                (
                    "insets".to_string(),
                    orig("theme/styles.yaml", 27, 68, "styles.badge.insets"),
                ),
            ]),
            ..Default::default()
        },
    );
    deck.theme.styles.style_shapes.insert(
        "badge".to_string(),
        StyleShape {
            fill: Some(Color::theme("accent1")),
            stroke: Some(Stroke {
                width: Some(2.0),
                origins: IndexMap::from([(
                    "width".to_string(),
                    orig("theme/styles.yaml", 27, 41, "styles.badge.stroke.width"),
                )]),
                ..Default::default()
            }),
            opacity: Some(60.0),
            origins: IndexMap::from([
                (
                    "fill".to_string(),
                    orig("theme/styles.yaml", 27, 22, "styles.badge.fill"),
                ),
                (
                    "opacity".to_string(),
                    orig("theme/styles.yaml", 27, 55, "styles.badge.opacity"),
                ),
            ]),
            ..Default::default()
        },
    );

    deck.slides[1].elements = vec![
        Element {
            id: "shape".to_string(),
            kind: "shape".to_string(),
            shape: Some("rectangle".to_string()),
            style: Some("badge".to_string()),
            frame: Some(Frame {
                rect: vec![40.0, 100.0, 880.0, 380.0],
                area: Some("content".to_string()),
            }),
            stroke: Some(Stroke {
                color: Some(Color::theme("accent2")),
                origins: IndexMap::from([(
                    "color".to_string(),
                    orig("deck/slides/two.yaml", 7, 17, "elements.shape.stroke.color"),
                )]),
                ..Default::default()
            }),
            text: Some(parse_markup(&deck, "deck/slides/two.yaml", 8, "Shape")),
            origin: orig("deck/slides/two.yaml", 3, 5, "elements.shape"),
            ..Default::default()
        },
        Element {
            id: "own".to_string(),
            kind: "shape".to_string(),
            shape: Some("rectangle".to_string()),
            style: Some("badge".to_string()),
            fill: Some(Color::theme("accent3")),
            opacity: Some(80.0),
            frame: Some(Frame {
                rect: vec![40.0, 100.0, 430.0, 380.0],
                area: Some("left".to_string()),
            }),
            text: Some(parse_markup(&deck, "deck/slides/two.yaml", 14, "Own")),
            origin: orig("deck/slides/two.yaml", 9, 5, "elements.own"),
            origins: IndexMap::from([
                (
                    "fill".to_string(),
                    orig("deck/slides/two.yaml", 12, 11, "elements.own.fill"),
                ),
                (
                    "opacity".to_string(),
                    orig("deck/slides/two.yaml", 13, 14, "elements.own.opacity"),
                ),
            ]),
            ..Default::default()
        },
        Element {
            id: "box".to_string(),
            kind: "text".to_string(),
            style: Some("badge".to_string()),
            frame: Some(Frame {
                rect: vec![40.0, 100.0, 430.0, 380.0],
                area: Some("left".to_string()),
            }),
            text: Some(parse_markup(&deck, "deck/slides/two.yaml", 16, "Box")),
            origin: orig("deck/slides/two.yaml", 15, 5, "elements.box"),
            ..Default::default()
        },
    ];

    let shape = item(&deck, "two", "shape");
    let own = item(&deck, "two", "own");
    let box_item = item(&deck, "two", "box");

    assert_eq!(shape.properties["fill"].value.as_color(), Some(&Color::theme("accent1")));
    assert_eq!(shape.properties["fill"].origin.as_ref().unwrap().path, "styles.badge.fill");
    assert_eq!(
        shape.properties["stroke.width"].origin.as_ref().unwrap().path,
        "styles.badge.stroke.width"
    );
    assert_eq!(
        shape.properties["stroke.color"].value.as_color(),
        Some(&Color::theme("accent2"))
    );
    assert_eq!(
        shape.properties["opacity"].origin.as_ref().unwrap().path,
        "styles.badge.opacity"
    );
    assert_eq!(
        shape.properties["insets"].origin.as_ref().unwrap().path,
        "styles.badge.insets"
    );
    assert_eq!(own.properties["fill"].value.as_color(), Some(&Color::theme("accent3")));
    assert_eq!(own.properties["opacity"].value.as_f64(), Some(80.0));
    assert_eq!(
        box_item.properties["fill"].origin.as_ref().unwrap().path,
        "styles.badge.fill"
    );
    assert!(!box_item.properties.contains_key("stroke.color"));
}

#[test]
fn a_shadow_merges_key_by_key_from_the_shape_base_through_the_style_to_the_element() {
    let mut deck = default_deck();
    deck.theme.styles.shape_shadow = Some(shadow_all(
        Some(Color::theme("dark1")),
        Some(40.0),
        Some(4.0),
        Some(3.0),
        Some(90.0),
        "theme/styles.yaml",
        16,
        "shape.shadow",
    ));
    deck.theme.styles.styles.insert("lifted".to_string(), TextProperties::default());
    deck.theme.styles.style_shapes.insert(
        "lifted".to_string(),
        StyleShape {
            shadow: Some(shadow_all(
                None,
                None,
                None,
                Some(8.0),
                None,
                "theme/styles.yaml",
                21,
                "styles.lifted.shadow",
            )),
            ..Default::default()
        },
    );

    deck.slides[1].elements = vec![
        Element {
            id: "card".to_string(),
            kind: "shape".to_string(),
            shape: Some("rectangle".to_string()),
            style: Some("lifted".to_string()),
            shadow: Some(shadow_all(
                Some(Color::theme("accent1")),
                None,
                None,
                None,
                None,
                "deck/slides/two.yaml",
                3,
                "elements.card.shadow",
            )),
            frame: Some(Frame {
                rect: vec![40.0, 100.0, 880.0, 380.0],
                area: Some("content".to_string()),
            }),
            origin: orig("deck/slides/two.yaml", 3, 5, "elements.card"),
            ..Default::default()
        },
        Element {
            id: "flat".to_string(),
            kind: "shape".to_string(),
            shape: Some("rectangle".to_string()),
            shadow: Some(Shadow {
                none: Some(true),
                origins: IndexMap::from([(
                    "none".to_string(),
                    orig("deck/slides/two.yaml", 4, 5, "elements.flat.shadow"),
                )]),
                ..Default::default()
            }),
            frame: Some(Frame {
                rect: vec![40.0, 100.0, 430.0, 380.0],
                area: Some("left".to_string()),
            }),
            origin: orig("deck/slides/two.yaml", 4, 5, "elements.flat"),
            ..Default::default()
        },
        Element {
            id: "note".to_string(),
            kind: "text".to_string(),
            style: Some("lifted".to_string()),
            frame: Some(Frame {
                rect: vec![40.0, 100.0, 430.0, 380.0],
                area: Some("left".to_string()),
            }),
            text: Some(parse_markup(&deck, "deck/slides/two.yaml", 5, "Note")),
            origin: orig("deck/slides/two.yaml", 5, 5, "elements.note"),
            ..Default::default()
        },
        Element {
            id: "photo".to_string(),
            kind: "picture".to_string(),
            picture: Some("../media/photo.png".to_string()),
            picture_path: Some("deck/media/photo.png".to_string()),
            frame: Some(Frame {
                rect: vec![0.0, 0.0, 24.0, 24.0],
                area: None,
            }),
            shadow: Some(shadow_all(
                Some(Color::theme("dark1")),
                None,
                Some(2.0),
                None,
                None,
                "deck/slides/two.yaml",
                6,
                "elements.photo.shadow",
            )),
            origin: orig("deck/slides/two.yaml", 6, 5, "elements.photo"),
            ..Default::default()
        },
    ];

    let card = item(&deck, "two", "card");
    let flat = item(&deck, "two", "flat");
    let note = item(&deck, "two", "note");
    let photo = item(&deck, "two", "photo");

    assert_eq!(
        card.properties["shadow.color"].value.as_color(),
        Some(&Color::theme("accent1"))
    );
    assert_eq!(
        card.properties["shadow.distance"].origin.as_ref().unwrap().path,
        "styles.lifted.shadow.distance"
    );
    assert_eq!(
        card.properties["shadow.blur"].origin.as_ref().unwrap().path,
        "shape.shadow.blur"
    );
    assert_eq!(flat.properties["shadow"].value.as_str(), Some("none"));
    assert!(!flat.properties.keys().any(|k| k.starts_with("shadow.")));
    assert_eq!(note.properties["shadow.distance"].value.as_f64(), Some(8.0));
    assert!(!note.properties.contains_key("shadow.color"));
    assert_eq!(photo.properties["shadow.blur"].value.as_f64(), Some(2.0));
}

#[test]
fn a_lines_endpoints_name_their_lines() {
    let mut deck = default_deck();
    deck.slides[1].elements = vec![Element {
        id: "link".to_string(),
        kind: "line".to_string(),
        from: Some(vec![10.0, 20.0]),
        to: Some(vec![30.0, 40.0]),
        origin: orig("deck/slides/two.yaml", 3, 5, "elements.link"),
        origins: IndexMap::from([
            (
                "from".to_string(),
                orig("deck/slides/two.yaml", 5, 13, "elements.link.line.from"),
            ),
            (
                "to".to_string(),
                orig("deck/slides/two.yaml", 6, 11, "elements.link.line.to"),
            ),
        ]),
        ..Default::default()
    }];

    let link = item(&deck, "two", "link");
    assert_eq!(
        link.properties["from"].origin.as_ref().unwrap().to_string(),
        "deck/slides/two.yaml:5 elements.link.line.from"
    );
    assert_eq!(
        link.properties["to"].origin.as_ref().unwrap().to_string(),
        "deck/slides/two.yaml:6 elements.link.line.to"
    );
}

#[test]
fn a_slide_hides_a_layout_element_by_its_id_and_build_propagates_slide_error() {
    let mut deck = default_deck();
    deck.slides[1].hide = vec!["page".to_string()];

    let ids: Vec<String> = SceneBuilder::build(&deck, &deck.slides[1])
        .unwrap()
        .items
        .into_iter()
        .map(|i| i.id)
        .collect();
    assert!(!ids.contains(&"page".to_string()));

    deck.slides[1].error = Some(LoadError::new(
        "unknown element footer; layout content draws page",
        orig("deck/slides/two.yaml", 2, 7, "hide"),
        "slides",
    ));
    let err = SceneBuilder::build(&deck, &deck.slides[1]).unwrap_err();
    assert_eq!(
        err.problem,
        "unknown element footer; layout content draws page"
    );
}

#[test]
fn a_slides_background_replaces_its_layouts() {
    let mut deck = default_deck();
    let cover = deck.theme.layouts.get_mut("cover").unwrap();
    cover.background = Some(Color::theme("dark2"));
    cover.origins.insert(
        "background".to_string(),
        orig("theme/layouts/cover.yaml", 2, 13, "background"),
    );

    deck.slides[1].layout = "cover".to_string();
    deck.slides[1].background = Some(Color::hex("#091024"));
    deck.slides[1].background_origin = Some(orig("deck/slides/two.yaml", 2, 13, "background"));

    let scene = SceneBuilder::build(&deck, &deck.slides[1]).unwrap();
    assert_eq!(
        scene.background.value.as_color().unwrap().hex.as_deref(),
        Some("#091024")
    );
    assert_eq!(
        scene.background.origin.as_ref().unwrap().to_string(),
        "deck/slides/two.yaml:2 background"
    );
}

#[test]
fn chart_properties_resolve_axis_scales_series_and_waterfall_defaults() {
    let mut deck = default_deck();
    let mut chart = Chart {
        id: "rev".to_string(),
        chart_type: "stacked_column".to_string(),
        style: Some("minimal".to_string()),
        data: "rev.csv".to_string(),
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
            ChartSeries {
                name: "Total".to_string(),
                values: vec![Some(6416.0), Some(885.0)],
            },
        ],
        series_options: IndexMap::from([(
            "Total".to_string(),
            ChartSeriesOptions {
                series_type: Some("total".to_string()),
                origins: IndexMap::from([(
                    "type".to_string(),
                    orig("deck/charts/rev.yaml", 6, 12, "series.Total.type"),
                )]),
                ..Default::default()
            },
        )]),
        origins: IndexMap::from([
            ("type".to_string(), orig("deck/charts/rev.yaml", 1, 7, "type")),
            ("style".to_string(), orig("deck/charts/rev.yaml", 2, 8, "style")),
            ("data".to_string(), orig("deck/charts/rev.yaml", 3, 7, "data")),
        ]),
        ..Default::default()
    };
    chart.properties.value_axis.visible = Some(true);
    chart.properties.origins.insert(
        "value_axis.visible".to_string(),
        orig("deck/charts/rev.yaml", 4, 20, "value_axis.visible"),
    );

    deck.charts.insert("rev".to_string(), chart);
    deck.slides[1].elements = vec![Element {
        id: "chart".to_string(),
        kind: "chart".to_string(),
        chart: Some("rev".to_string()),
        frame: Some(Frame {
            rect: vec![40.0, 100.0, 430.0, 380.0],
            area: Some("left".to_string()),
        }),
        origin: orig("deck/slides/two.yaml", 3, 5, "elements.chart"),
        ..Default::default()
    }];

    let c = item(&deck, "two", "chart");
    assert_eq!(c.properties["gap_width"].value.as_f64(), Some(150.0));
    assert_eq!(c.properties["overlap"].value.as_f64(), Some(100.0));
    assert_eq!(
        c.properties["value_axis.min"].value.as_f64(),
        Some(-4000.0)
    );
    assert_eq!(
        c.properties["value_axis.max"].value.as_f64(),
        Some(8000.0)
    );
    assert_eq!(
        c.properties["value_axis.step"].value.as_f64(),
        Some(2000.0)
    );
    assert_eq!(c.series_label_show("Space", None), Some("value"));
    assert_eq!(c.series_label_show("Total", None), Some("value"));
    assert_eq!(
        c.properties["series.Total.data_labels.position"]
            .value
            .as_str(),
        Some("outside")
    );
    assert_eq!(
        c.properties["data_labels.position"].value.as_str(),
        Some("center")
    );
    assert!(!c.properties.contains_key("secondary_axis.visible"));
    assert!(!c.properties.contains_key("markers.shape"));
}

#[test]
fn table_cells_resolve_widths_merges_formats_negative_styles_and_banded_fills() {
    let mut deck = default_deck();
    let p_ctx_fn = |text: &str| {
        vec![Paragraph {
            runs: vec![Run {
                text: text.to_string(),
                origin: orig("deck/tables/results.csv", 1, 1, ""),
                ..Default::default()
            }],
            origin: orig("deck/tables/results.csv", 1, 1, ""),
            ..Default::default()
        }]
    };
    let table = Table {
        id: "results".to_string(),
        style: Some("plain".to_string()),
        data: "results.csv".to_string(),
        header_rows: 1,
        columns: vec![
            TableColumn {
                width: Some(200.0),
                formatting: TableFormatting {
                    origins: IndexMap::from([(
                        "width".to_string(),
                        orig("deck/tables/results.yaml", 4, 14, "columns[1].width"),
                    )]),
                    ..Default::default()
                },
            },
            TableColumn {
                width: None,
                formatting: TableFormatting {
                    format: Some("billions".to_string()),
                    origins: IndexMap::from([(
                        "format".to_string(),
                        orig("deck/tables/results.yaml", 5, 15, "columns[2].format"),
                    )]),
                    ..Default::default()
                },
            },
            TableColumn::default(),
        ],
        rows: IndexMap::from([(
            4,
            TableRow {
                height: Some(28.0),
                formatting: TableFormatting {
                    style: Some("total".to_string()),
                    origins: IndexMap::from([
                        (
                            "height".to_string(),
                            orig("deck/tables/results.yaml", 7, 15, "rows.4.height"),
                        ),
                        (
                            "style".to_string(),
                            orig("deck/tables/results.yaml", 7, 25, "rows.4.style"),
                        ),
                    ]),
                    ..Default::default()
                },
            },
        )]),
        cells: vec![TableCell {
            row: 2,
            column: 2,
            formatting: TableFormatting {
                fill: Some(Color::theme("accent4")),
                origins: IndexMap::from([(
                    "fill".to_string(),
                    orig("deck/tables/results.yaml", 9, 15, "cells[1].fill"),
                )]),
                ..Default::default()
            },
        }],
        merges: vec![TableMerge {
            row: 4,
            column: 2,
            rows: 1,
            columns: 2,
            origin: orig("deck/tables/results.yaml", 10, 5, "merges[1]"),
        }],
        values: vec![
            vec!["Segment".into(), "2024".into(), "2025".into()],
            vec!["Space".into(), "3796".into(), "4086".into()],
            vec!["AI".into(), "-3201".into(), "100".into()],
            vec!["Total".into(), "595".into(), "4186".into()],
        ],
        paragraphs: vec![
            vec![p_ctx_fn("Segment"), p_ctx_fn("2024"), p_ctx_fn("2025")],
            vec![p_ctx_fn("Space"), p_ctx_fn("3796"), p_ctx_fn("4086")],
            vec![p_ctx_fn("AI"), p_ctx_fn("-3201"), p_ctx_fn("100")],
            vec![p_ctx_fn("Total"), p_ctx_fn("595"), p_ctx_fn("4186")],
        ],
        origins: IndexMap::from([
            ("style".to_string(), orig("deck/tables/results.yaml", 1, 8, "style")),
            ("data".to_string(), orig("deck/tables/results.yaml", 2, 7, "data")),
            (
                "header_rows".to_string(),
                orig("deck/tables/results.yaml", 3, 14, "header_rows"),
            ),
        ]),
        ..Default::default()
    };

    deck.tables.insert("results".to_string(), table);
    deck.slides[1].elements = vec![Element {
        id: "results".to_string(),
        kind: "table".to_string(),
        table: Some("results".to_string()),
        frame: Some(Frame {
            rect: vec![40.0, 100.0, 880.0, 380.0],
            area: Some("content".to_string()),
        }),
        origin: orig("deck/slides/two.yaml", 3, 5, "elements.results"),
        ..Default::default()
    }];

    let item = item(&deck, "two", "results");
    let t = item.table.unwrap();
    // 880 - 200 = 680 / 2 = 340
    assert_eq!(t.widths[0].value.as_f64(), Some(200.0));
    assert_eq!(t.widths[1].value.as_f64(), Some(340.0));
    assert!(t.widths[1].origin.is_none());
    assert_eq!(t.widths[2].value.as_f64(), Some(340.0));
    assert_eq!(
        t.heights[3].as_ref().unwrap().value.as_f64(),
        Some(28.0)
    );
    // 12 cells minus 1 merged = 11 cells
    assert_eq!(t.cells.len(), 11);

    let ai_val = t.cells.iter().find(|c| c.row == 3 && c.column == 2).unwrap();
    assert_eq!(ai_val.paragraphs[0].plain_text(), "($3.2B)");
    assert_eq!(
        ai_val.properties["color"].value.as_color(),
        Some(&Color::hex("#C00000"))
    );
    // body row 2 (row 3) is banded
    assert_eq!(
        ai_val.fill(),
        Some(&Color {
            theme: Some("light2".to_string()),
            lighter: Some(50),
            ..Default::default()
        })
    );
    let merged = t.cells.iter().find(|c| c.row == 4 && c.column == 2).unwrap();
    assert_eq!(merged.columns, 2);
    assert_eq!(
        merged.properties["border_bottom.width"].value.as_f64(),
        Some(2.0)
    );
}

#[test]
fn removed_stroke_slots_are_reused_lifo_like_dotnet_dictionary() {
    let mut deck = default_deck();
    deck.slides[1].elements = vec![Element {
        id: "takeaway".to_string(),
        kind: "shape".to_string(),
        shape: Some("rectangle".to_string()),
        style: Some("callout".to_string()),
        frame: Some(Frame {
            rect: vec![40.0, 100.0, 880.0, 380.0],
            area: Some("content".to_string()),
        }),
        stroke: Some(Stroke {
            none: Some(true),
            origins: IndexMap::from([(
                "none".to_string(),
                orig("deck/slides/two.yaml", 5, 13, "elements.takeaway.stroke"),
            )]),
            ..Default::default()
        }),
        text: Some(parse_markup(&deck, "deck/slides/two.yaml", 6, "Takeaway")),
        origin: orig("deck/slides/two.yaml", 3, 5, "elements.takeaway"),
        ..Default::default()
    }];

    // Shape inserts: frame(0), shape(1), fill(2), stroke.color(3), stroke.width(4).
    // stroke: none removes stroke.color(3), stroke.width(4) -> free_list=[3, 4],
    // then inserts stroke into popped slot 4! Then style inserts into popped slot 3!
    let takeaway = item(&deck, "two", "takeaway");
    let keys: Vec<&str> = takeaway.properties.keys().map(|k| k.as_str()).collect();
    assert_eq!(
        &keys[..5],
        &["frame", "shape", "fill", "style", "stroke"]
    );
}
