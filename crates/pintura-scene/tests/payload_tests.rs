mod common;

use common::{default_deck, orig, orig_src, parse_markup};
use indexmap::IndexMap;
use pintura_model::{
    Chart, ChartPoint, ChartSeries, ChartSeriesOptions, Color, DateStep, Element, Frame, LoadError,
    Paragraph, Pick, PickResolution, Placeholder, Presentation, Run, Slide, Stroke, Table,
    TableColumn, Variant, json,
};
use pintura_scene::{
    EditPayload, FieldEditPayload, GuidePayload, ItemPayload, PayloadBuilder, RunPayload,
    SceneBuilder, SlidePayload, SourcePayload,
};

fn slide_payload<'a>(deck: &Presentation, id: &str) -> SlidePayload {
    PayloadBuilder::build(deck, 1, |path, _| path.to_string(), None)
        .slides
        .into_iter()
        .find(|s| s.id == id)
        .expect("slide not found")
}

fn specimen(deck: &Presentation, layout_id: &str) -> Slide {
    let layout = &deck.theme.layouts[layout_id];
    let mut placeholders = IndexMap::new();
    for name in deck.theme.placeholder_names(layout) {
        let mut words = name.replace('_', " ");
        if let Some(first) = words.get_mut(0..1) {
            first.make_ascii_uppercase();
        }
        placeholders.insert(
            name.to_string(),
            Placeholder {
                text: Some(vec![Run {
                    text: words,
                    ..Default::default()
                }]),
                ..Default::default()
            },
        );
    }
    Slide {
        id: layout.id.clone(),
        layout: layout.id.clone(),
        section: Some("Section".to_string()),
        title: if deck.theme.has_title(layout) {
            Some(Placeholder {
                text: Some(vec![Run {
                    text: "Title".to_string(),
                    ..Default::default()
                }]),
                ..Default::default()
            })
        } else {
            None
        },
        placeholders,
        ..Default::default()
    }
}

#[test]
fn guides_show_the_layouts_areas_over_the_themes_and_where_the_title_and_placeholders_sit() {
    let deck = default_deck();

    let guides: Vec<String> = slide_payload(&deck, "one")
        .guides
        .unwrap()
        .into_iter()
        .map(|g| {
            let rect: Vec<String> = g.rect.iter().map(|n| n.to_string()).collect();
            format!("{} {} {} [{}] {}", g.kind, g.name, g.owner, rect.join(", "), g.used)
        })
        .collect();

    assert_eq!(
        guides,
        vec![
            "area content theme [40, 100, 880, 380] false",
            "area left layout [60, 340, 400, 100] false",
            "placeholder title layout [60, 190, 840, 90] true",
            "placeholder subtitle layout [60, 290, 840, 40] true",
        ]
    );
}

#[test]
fn an_area_is_used_when_an_element_takes_it_as_its_frame_and_a_placeholder_when_the_slide_writes_it() {
    let mut deck = default_deck();
    deck.slides[0].title = None;
    deck.slides[0].placeholders.clear();
    deck.slides[0].elements = vec![Element {
        id: "note".to_string(),
        kind: "text".to_string(),
        text: Some(parse_markup(&deck, "deck/slides/one.yaml", 4, "Hi")),
        frame: Some(Frame {
            rect: vec![60.0, 340.0, 400.0, 100.0],
            area: Some("left".to_string()),
        }),
        origin: orig("deck/slides/one.yaml", 3, 5, "elements.note"),
        ..Default::default()
    }];

    let guides: Vec<GuidePayload> = slide_payload(&deck, "one").guides.unwrap();
    let used: Vec<String> = guides
        .into_iter()
        .filter(|g| g.used)
        .map(|g| g.name)
        .collect();
    assert_eq!(used, vec!["left"]);
}

#[test]
fn a_layout_without_a_title_has_no_title_guide() {
    let mut deck = default_deck();
    let content = deck.theme.layouts.get_mut("content").unwrap();
    content.title_removed = true;
    content.elements.clear();
    deck.slides[1].title = None;

    let guides = slide_payload(&deck, "two").guides.unwrap();
    assert!(!guides.iter().any(|g| g.kind == "placeholder"));
}

#[test]
fn a_layout_element_refuses_the_mouse_on_a_slide_and_names_the_file_that_owns_it() {
    let deck = default_deck();

    let edit = slide_payload(&deck, "two")
        .items
        .unwrap()
        .into_iter()
        .find(|i| i.id == "page")
        .unwrap()
        .edit;

    assert_eq!(
        edit.locked.as_deref(),
        Some("page is on the layout; change it in theme/layouts/content.yaml")
    );
    assert!(edit.frame.is_none());
}

#[test]
fn a_slide_element_carries_the_source_of_each_value_the_mouse_writes() {
    let mut deck = default_deck();
    deck.slides[1].elements = vec![
        Element {
            id: "note".to_string(),
            kind: "text".to_string(),
            text: Some(parse_markup(&deck, "deck/slides/two.yaml", 4, "Hi **there**")),
            frame: Some(Frame {
                rect: vec![40.0, 100.0, 430.0, 380.0],
                area: Some("left".to_string()),
            }),
            origin: orig("deck/slides/two.yaml", 3, 5, "elements.note"),
            origins: IndexMap::from([
                (
                    "text".to_string(),
                    orig_src("deck/slides/two.yaml", 4, 11, "elements.note.text", "Hi **there**"),
                ),
                (
                    "frame".to_string(),
                    orig_src("deck/slides/two.yaml", 5, 12, "elements.note.frame", "left"),
                ),
            ]),
            ..Default::default()
        },
        Element {
            id: "arrow".to_string(),
            kind: "line".to_string(),
            from: Some(vec![10.0, 20.0]),
            to: Some(vec![30.0, 40.0]),
            origin: orig("deck/slides/two.yaml", 6, 5, "elements.arrow"),
            origins: IndexMap::from([
                (
                    "from".to_string(),
                    orig_src("deck/slides/two.yaml", 6, 22, "elements.arrow.line.from", "[10, 20]"),
                ),
                (
                    "to".to_string(),
                    orig_src("deck/slides/two.yaml", 6, 36, "elements.arrow.line.to", "[30, 40]"),
                ),
            ]),
            ..Default::default()
        },
    ];

    let items = slide_payload(&deck, "two").items.unwrap();
    let note = &items.iter().find(|i| i.id == "note").unwrap().edit;
    assert!(note.locked.is_none());
    assert_eq!(
        note.frame,
        Some(SourcePayload {
            path: "elements.note.frame".to_string(),
            source: Some("left".to_string()),
        })
    );
    assert_eq!(
        note.text,
        Some(SourcePayload {
            path: "elements.note.text".to_string(),
            source: Some("Hi **there**".to_string()),
        })
    );

    let arrow = &items.iter().find(|i| i.id == "arrow").unwrap().edit;
    assert_eq!(
        arrow.from,
        Some(SourcePayload {
            path: "elements.arrow.line.from".to_string(),
            source: Some("[10, 20]".to_string()),
        })
    );
    assert_eq!(
        arrow.to,
        Some(SourcePayload {
            path: "elements.arrow.line.to".to_string(),
            source: Some("[30, 40]".to_string()),
        })
    );
}

#[test]
fn a_pictures_link_reaches_the_page() {
    let mut deck = default_deck();
    deck.slides[1].elements = vec![Element {
        id: "logo".to_string(),
        kind: "picture".to_string(),
        picture: Some("../media/logo.png".to_string()),
        picture_path: Some("deck/media/logo.png".to_string()),
        link: Some("https://example.com".to_string()),
        frame: Some(Frame {
            rect: vec![40.0, 100.0, 40.0, 40.0],
            area: None,
        }),
        origin: orig("deck/slides/two.yaml", 3, 5, "elements.logo"),
        ..Default::default()
    }];

    let logo = slide_payload(&deck, "two")
        .items
        .unwrap()
        .into_iter()
        .find(|i| i.id == "logo")
        .unwrap();
    assert_eq!(logo.link.as_deref(), Some("https://example.com"));
}

#[test]
fn an_arc_draws_in_its_frame_between_its_angles_with_the_themes_line_stroke() {
    let mut deck = default_deck();
    deck.slides[1].elements = vec![Element {
        id: "loop".to_string(),
        kind: "arc".to_string(),
        arc: Some(vec![200.0, 290.0]),
        frame: Some(Frame {
            rect: vec![100.0, 100.0, 300.0, 300.0],
            area: None,
        }),
        end: Some("triangle".to_string()),
        origin: orig("deck/slides/two.yaml", 3, 5, "elements.loop"),
        origins: IndexMap::from([(
            "frame".to_string(),
            orig_src(
                "deck/slides/two.yaml",
                5,
                12,
                "elements.loop.frame",
                "[100, 100, 300, 300]",
            ),
        )]),
        ..Default::default()
    }];

    let arc = slide_payload(&deck, "two")
        .items
        .unwrap()
        .into_iter()
        .find(|i| i.id == "loop")
        .unwrap();

    assert_eq!(arc.kind, "arc");
    assert_eq!(arc.frame, Some(vec![100.0, 100.0, 300.0, 300.0]));
    assert_eq!(arc.arc, Some(vec![200.0, 290.0]));
    assert_eq!(arc.end.as_deref(), Some("triangle"));
    assert!(arc.fill.is_none());
    assert_eq!(arc.stroke.as_ref().unwrap().width, 1.0);
    assert_eq!(
        arc.edit.frame,
        Some(SourcePayload {
            path: "elements.loop.frame".to_string(),
            source: Some("[100, 100, 300, 300]".to_string()),
        })
    );
    assert!(arc.edit.fill.is_none());
}

#[test]
fn a_section_or_a_field_presentation_yaml_defines_carries_where_its_value_is_written_and_the_slide_number_doesnt() {
    let deck = default_deck();
    let slides = PayloadBuilder::build(&deck, 1, |path, _| path.to_string(), None).slides;

    let field_run = |slide_id: &str, item_id: &str| -> RunPayload {
        slides
            .iter()
            .find(|s| s.id == slide_id)
            .unwrap()
            .items
            .as_ref()
            .unwrap()
            .iter()
            .find(|i| i.id == item_id)
            .unwrap()
            .text
            .as_ref()
            .unwrap()
            .paragraphs
            .iter()
            .flat_map(|p| p.runs.iter())
            .find(|r| r.field.is_some())
            .unwrap()
            .clone()
    };

    assert_eq!(
        field_run("two", "title").field_edit,
        Some(FieldEditPayload {
            file: "deck/presentation.yaml".to_string(),
            path: "slides[2].section".to_string(),
            source: "Results".to_string(),
        })
    );
    assert_eq!(
        field_run("one", "subtitle").field_edit,
        Some(FieldEditPayload {
            file: "deck/presentation.yaml".to_string(),
            path: "fields.footer".to_string(),
            source: "Confidential".to_string(),
        })
    );
    assert!(field_run("two", "page").field_edit.is_none());
}

#[test]
fn a_layouts_stage_writes_each_frame_where_it_is_set_and_draws_its_areas_as_items() {
    let deck = default_deck();

    let stage_summary = |layout_id: &str| -> Vec<String> {
        let layout = &deck.theme.layouts[layout_id];
        let spec = specimen(&deck, layout_id);
        let scene = SceneBuilder::build(&deck, &spec).unwrap();
        let payload = PayloadBuilder::slide(
            &deck,
            &spec,
            |path, _| path.to_string(),
            Some(layout),
            None,
            Some(&scene),
        );
        payload
            .items
            .unwrap()
            .into_iter()
            .map(|item| {
                let f = item.edit.frame.as_ref();
                format!(
                    "{} {} {} {} {}",
                    item.kind,
                    item.id,
                    item.edit.file.as_deref().unwrap_or(""),
                    f.map(|x| x.path.as_str()).unwrap_or(""),
                    f.and_then(|x| x.source.as_deref()).unwrap_or("")
                )
            })
            .collect()
    };

    assert_eq!(
        stage_summary("cover"),
        vec![
            "text title theme/layouts/cover.yaml title.frame [60, 190, 840, 90]",
            "text subtitle theme/layouts/cover.yaml placeholders.subtitle.frame [60, 290, 840, 40]",
            "area content theme/theme.yaml areas.content [40, 100, 880, 380]",
            "area left theme/layouts/cover.yaml areas.left [60, 340, 400, 100]",
        ]
    );
    assert_eq!(
        stage_summary("content"),
        vec![
            "text page theme/layouts/content.yaml elements.page.frame [860, 510, 60, 16]",
            "text title theme/theme.yaml title.frame [40, 24, 880, 56]",
            "area content theme/theme.yaml areas.content [40, 100, 880, 380]",
            "area left theme/theme.yaml areas.left [40, 100, 430, 380]",
        ]
    );
}

#[test]
fn a_layouts_stage_deletes_its_elements_but_not_its_title_or_placeholders() {
    let deck = default_deck();
    let layout = &deck.theme.layouts["content"];
    let spec = specimen(&deck, "content");
    let items: Vec<ItemPayload> = PayloadBuilder::slide(
        &deck,
        &spec,
        |path, _| path.to_string(),
        Some(layout),
        None,
        None,
    )
    .items
    .unwrap();

    assert_eq!(
        items
            .iter()
            .find(|i| i.id == "page")
            .unwrap()
            .edit
            .delete
            .as_ref()
            .unwrap()
            .path,
        "elements.page"
    );
    assert!(items.iter().find(|i| i.id == "title").unwrap().edit.delete.is_none());
}

#[test]
fn a_shape_carries_where_its_fill_and_outline_are_written_whether_or_not_it_sets_them() {
    let mut deck = default_deck();
    deck.slides[1].elements = vec![
        Element {
            id: "box".to_string(),
            kind: "shape".to_string(),
            shape: Some("rectangle".to_string()),
            frame: Some(Frame {
                rect: vec![10.0, 10.0, 100.0, 40.0],
                area: None,
            }),
            stroke: Some(Stroke {
                width: Some(2.0),
                origins: IndexMap::from([(
                    "width".to_string(),
                    orig_src("deck/slides/two.yaml", 6, 17, "elements.box.stroke.width", "2"),
                )]),
                ..Default::default()
            }),
            origin: orig("deck/slides/two.yaml", 3, 5, "elements.box"),
            origins: IndexMap::from([(
                "stroke".to_string(),
                orig_src("deck/slides/two.yaml", 6, 13, "elements.box.stroke", "{ width: 2 }"),
            )]),
            ..Default::default()
        },
        Element {
            id: "arrow".to_string(),
            kind: "line".to_string(),
            from: Some(vec![10.0, 20.0]),
            to: Some(vec![30.0, 40.0]),
            origin: orig("deck/slides/two.yaml", 7, 5, "elements.arrow"),
            ..Default::default()
        },
    ];

    let items = slide_payload(&deck, "two").items.unwrap();
    let box_edit = &items.iter().find(|i| i.id == "box").unwrap().edit;
    assert_eq!(
        box_edit.fill,
        Some(SourcePayload {
            path: "elements.box.fill".to_string(),
            source: None,
        })
    );
    assert_eq!(
        box_edit.stroke,
        Some(SourcePayload {
            path: "elements.box.stroke".to_string(),
            source: Some("{ width: 2 }".to_string()),
        })
    );
    assert_eq!(
        box_edit.stroke_color,
        Some(SourcePayload {
            path: "elements.box.stroke.color".to_string(),
            source: None,
        })
    );
    assert_eq!(
        box_edit.stroke_width,
        Some(SourcePayload {
            path: "elements.box.stroke.width".to_string(),
            source: Some("2".to_string()),
        })
    );

    let arrow_edit = &items.iter().find(|i| i.id == "arrow").unwrap().edit;
    assert!(arrow_edit.fill.is_none());
    assert_eq!(
        arrow_edit.stroke,
        Some(SourcePayload {
            path: "elements.arrow.stroke".to_string(),
            source: None,
        })
    );
}

#[test]
fn text_carries_where_its_alignment_and_style_are_written_whether_or_not_it_sets_them() {
    let mut deck = default_deck();
    deck.slides[1].title = Some(Placeholder {
        text: Some(vec![Run {
            text: "Revenue".to_string(),
            origin: orig_src("deck/slides/two.yaml", 2, 8, "title", "Revenue"),
            ..Default::default()
        }]),
        origin: orig_src("deck/slides/two.yaml", 2, 8, "title", "Revenue"),
        ..Default::default()
    });
    deck.slides[1].elements = vec![
        Element {
            id: "note".to_string(),
            kind: "text".to_string(),
            text: Some(parse_markup(&deck, "deck/slides/two.yaml", 5, "Hello")),
            frame: Some(Frame {
                rect: vec![10.0, 10.0, 100.0, 40.0],
                area: None,
            }),
            style: Some("lead".to_string()),
            properties: pintura_model::TextProperties {
                align: Some("center".to_string()),
                valign: Some("bottom".to_string()),
                origins: IndexMap::from([
                    (
                        "align".to_string(),
                        orig_src("deck/slides/two.yaml", 8, 12, "elements.note.align", "center"),
                    ),
                    (
                        "valign".to_string(),
                        orig_src("deck/slides/two.yaml", 9, 13, "elements.note.valign", "bottom"),
                    ),
                ]),
                ..Default::default()
            },
            origin: orig("deck/slides/two.yaml", 4, 5, "elements.note"),
            origins: IndexMap::from([(
                "style".to_string(),
                orig_src("deck/slides/two.yaml", 7, 12, "elements.note.style", "lead"),
            )]),
            ..Default::default()
        },
        Element {
            id: "box".to_string(),
            kind: "shape".to_string(),
            shape: Some("rectangle".to_string()),
            frame: Some(Frame {
                rect: vec![10.0, 60.0, 100.0, 40.0],
                area: None,
            }),
            origin: orig("deck/slides/two.yaml", 10, 5, "elements.box"),
            ..Default::default()
        },
        Element {
            id: "arrow".to_string(),
            kind: "line".to_string(),
            from: Some(vec![10.0, 20.0]),
            to: Some(vec![30.0, 40.0]),
            origin: orig("deck/slides/two.yaml", 13, 5, "elements.arrow"),
            ..Default::default()
        },
    ];

    let items = slide_payload(&deck, "two").items.unwrap();
    let note = &items.iter().find(|i| i.id == "note").unwrap().edit;
    assert_eq!(
        note.align,
        Some(SourcePayload {
            path: "elements.note.align".to_string(),
            source: Some("center".to_string()),
        })
    );
    assert_eq!(
        note.valign,
        Some(SourcePayload {
            path: "elements.note.valign".to_string(),
            source: Some("bottom".to_string()),
        })
    );
    assert_eq!(
        note.style,
        Some(SourcePayload {
            path: "elements.note.style".to_string(),
            source: Some("lead".to_string()),
        })
    );

    let box_edit = &items.iter().find(|i| i.id == "box").unwrap().edit;
    assert_eq!(
        box_edit.align,
        Some(SourcePayload {
            path: "elements.box.align".to_string(),
            source: None,
        })
    );
    assert_eq!(
        box_edit.style,
        Some(SourcePayload {
            path: "elements.box.style".to_string(),
            source: None,
        })
    );
    assert!(items.iter().find(|i| i.id == "arrow").unwrap().edit.align.is_none());

    let title = &items
        .iter()
        .find(|i| i.id == "title" && i.owner == "slide")
        .unwrap()
        .edit;
    assert_eq!(
        title.align,
        Some(SourcePayload {
            path: "title.align".to_string(),
            source: None,
        })
    );
    assert_eq!(
        title.valign,
        Some(SourcePayload {
            path: "title.valign".to_string(),
            source: None,
        })
    );
    assert!(title.style.is_none());
}

#[test]
fn a_paragraph_names_the_style_that_aligns_it_over_its_box() {
    let mut deck = default_deck();
    let lead = deck.theme.styles.styles.get_mut("lead").unwrap();
    lead.align = Some("right".to_string());
    lead.origins.insert(
        "align".to_string(),
        orig("theme/styles.yaml", 23, 35, "styles.lead.align"),
    );

    let ps = parse_markup(&deck, "deck/slides/two.yaml", 8, "{.lead}\nHeld\nFree");
    deck.slides[1].elements = vec![Element {
        id: "note".to_string(),
        kind: "text".to_string(),
        frame: Some(Frame {
            rect: vec![10.0, 10.0, 100.0, 40.0],
            area: None,
        }),
        style: Some("lead".to_string()),
        properties: pintura_model::TextProperties {
            align: Some("center".to_string()),
            origins: IndexMap::from([(
                "align".to_string(),
                orig("deck/slides/two.yaml", 7, 12, "elements.note.align"),
            )]),
            ..Default::default()
        },
        text: Some(ps),
        origin: orig("deck/slides/two.yaml", 4, 5, "elements.note"),
        ..Default::default()
    }];

    let paragraphs = slide_payload(&deck, "two")
        .items
        .unwrap()
        .into_iter()
        .find(|i| i.id == "note")
        .unwrap()
        .text
        .unwrap()
        .paragraphs;

    let held = paragraphs[0].align_style.as_ref().unwrap();
    assert_eq!(held.style, "lead");
    assert_eq!(held.file, "theme/styles.yaml");
    assert_eq!(held.line, 23);
    assert_eq!(paragraphs[0].align, "right");
    assert!(paragraphs[1].align_style.is_none());
    assert_eq!(paragraphs[1].align, "center");
}

#[test]
fn a_title_the_layout_places_writes_its_frame_into_the_slide() {
    let deck = default_deck();

    let edit = slide_payload(&deck, "one")
        .items
        .unwrap()
        .into_iter()
        .find(|i| i.id == "title")
        .unwrap()
        .edit;

    assert_eq!(
        edit.frame,
        Some(SourcePayload {
            path: "title.frame".to_string(),
            source: None,
        })
    );
    assert_eq!(
        edit.text,
        Some(SourcePayload {
            path: "title".to_string(),
            source: Some("Hello".to_string()),
        })
    );
}

#[test]
fn table_text_is_not_edited_on_the_slide_and_says_nothing_of_it() {
    let mut deck = default_deck();
    let table = Table {
        id: "results".to_string(),
        data: "results.csv".to_string(),
        columns: vec![TableColumn::default(), TableColumn::default()],
        values: vec![vec!["A".into(), "1".into()]],
        paragraphs: vec![vec![
            vec![Paragraph {
                runs: vec![Run {
                    text: "A".into(),
                    ..Default::default()
                }],
                ..Default::default()
            }],
            vec![Paragraph {
                runs: vec![Run {
                    text: "1".into(),
                    ..Default::default()
                }],
                ..Default::default()
            }],
        ]],
        origins: IndexMap::from([("data".to_string(), orig("deck/tables/results.yaml", 1, 7, "data"))]),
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
        origins: IndexMap::from([(
            "frame".to_string(),
            orig_src("deck/slides/two.yaml", 5, 12, "elements.results.frame", "content"),
        )]),
        ..Default::default()
    }];

    let edit: EditPayload = slide_payload(&deck, "two")
        .items
        .unwrap()
        .into_iter()
        .find(|i| i.id == "results")
        .unwrap()
        .edit;

    assert_eq!(
        edit.frame,
        Some(SourcePayload {
            path: "elements.results.frame".to_string(),
            source: Some("content".to_string()),
        })
    );
    assert!(edit.text.is_none());
    assert!(edit.text_locked.is_none());
}

#[test]
fn deck_payload_handles_picks_variants_resolved_errors_and_json_float_formatting() {
    let mut deck = default_deck();
    deck.slides[0].pick = Some("intro".to_string());
    let mut variant = deck.slides[0].clone();
    variant.id = "one-b".to_string();
    variant.pick = Some("intro".to_string());
    deck.variants.push(variant);

    deck.picks.push(Pick {
        id: "intro".to_string(),
        by: Some("alex".to_string()),
        date: Some("2026-01-01".to_string()),
        variants: vec![
            Variant {
                slide: "one".to_string(),
                intent: "concise".to_string(),
            },
            Variant {
                slide: "one-b".to_string(),
                intent: "detailed".to_string(),
            },
        ],
        ..Default::default()
    });
    deck.picks.push(Pick {
        id: "unused".to_string(),
        variants: vec![],
        ..Default::default()
    });

    deck.resolved_picks = vec![
        Pick {
            id: "old".to_string(),
            resolved: Some(PickResolution {
                chosen: "a".to_string(),
                why: None,
                shown: None,
                ..Default::default()
            }),
            ..Default::default()
        },
        Pick {
            id: "other".to_string(),
            resolved: Some(PickResolution {
                chosen: "none".to_string(),
                why: Some("dropped".to_string()),
                shown: Some(vec!["x".into(), "y".into()]),
                ..Default::default()
            }),
            ..Default::default()
        },
        Pick {
            id: "old".to_string(),
            resolved: Some(PickResolution {
                chosen: "b".to_string(),
                why: Some("updated".to_string()),
                shown: None,
                ..Default::default()
            }),
            ..Default::default()
        },
    ];

    deck.slides[1].error = Some(LoadError::new(
        "broken slide",
        orig("deck/slides/two.yaml", 3, 1, ""),
        "slides",
    ));

    let payload = PayloadBuilder::build(&deck, 7, |path, _| format!("/media/{path}"), None);
    assert_eq!(payload.picks.len(), 1);
    assert_eq!(payload.picks[0].id, "intro");
    assert_eq!(payload.variants.len(), 1);
    assert_eq!(payload.variants[0].id, "one-b");
    assert_eq!(payload.resolved.len(), 2);
    assert_eq!(payload.resolved[0].id, "old");
    assert_eq!(payload.resolved[0].chosen, "b");
    assert_eq!(payload.resolved[1].id, "other");
    assert_eq!(
        payload.slides[1].error.as_deref(),
        Some("broken slide in deck/slides/two.yaml:3; see pintura --docs slides")
    );
    assert!(payload.slides[1].items.is_none());

    let encoded = json::to_string(&payload).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&encoded).unwrap();
    assert_eq!(parsed["size"], serde_json::json!([960, 540]));
    assert!(encoded.contains("\"size\":[960,540]"));
    assert!(!encoded.contains("\"error\":null"));
}

#[test]
fn chart_payload_serializes_waterfall_dates_points_and_clean_floats() {
    let mut deck = default_deck();
    let mut chart = Chart {
        id: "wf".to_string(),
        chart_type: "waterfall".to_string(),
        data: "wf.csv".to_string(),
        categories: vec!["2025-01-01".to_string(), "2025-02-01".to_string()],
        series: vec![ChartSeries {
            name: "Delta".to_string(),
            values: vec![Some(1000.0), Some(1500.0)],
        }],
        totals: vec!["2025-02-01".to_string()],
        series_options: IndexMap::from([(
            "Delta".to_string(),
            ChartSeriesOptions {
                data_labels: pintura_model::ChartLabels {
                    show: Some("value".to_string()),
                    format: Some("billions".to_string()),
                    ..Default::default()
                },
                points: IndexMap::from([(
                    "2025-01-01".to_string(),
                    ChartPoint {
                        color: Some(Color::none()),
                        ..Default::default()
                    },
                )]),
                origins: IndexMap::from([
                    (
                        "data_labels.show".to_string(),
                        orig("deck/charts/wf.yaml", 4, 1, "series.Delta.data_labels.show"),
                    ),
                    (
                        "data_labels.format".to_string(),
                        orig("deck/charts/wf.yaml", 5, 1, "series.Delta.data_labels.format"),
                    ),
                    (
                        "points.2025-01-01.color".to_string(),
                        orig("deck/charts/wf.yaml", 6, 1, "series.Delta.points.2025-01-01.color"),
                    ),
                ]),
                ..Default::default()
            },
        )]),
        origins: IndexMap::from([
            ("type".to_string(), orig("deck/charts/wf.yaml", 1, 1, "type")),
            ("data".to_string(), orig("deck/charts/wf.yaml", 2, 1, "data")),
            ("totals".to_string(), orig("deck/charts/wf.yaml", 3, 1, "totals")),
        ]),
        ..Default::default()
    };
    chart.properties.category_axis.format = Some("long_date".to_string());
    chart.properties.category_axis.step = Some(DateStep {
        count: 1,
        unit: "months".to_string(),
    });
    chart.properties.origins.insert(
        "category_axis.format".to_string(),
        orig("deck/charts/wf.yaml", 7, 1, "category_axis.format"),
    );
    chart.properties.origins.insert(
        "category_axis.step".to_string(),
        orig("deck/charts/wf.yaml", 8, 1, "category_axis.step"),
    );

    deck.charts.insert("wf".to_string(), chart);
    deck.slides[1].elements = vec![Element {
        id: "wf".to_string(),
        kind: "chart".to_string(),
        chart: Some("wf".to_string()),
        frame: Some(Frame {
            rect: vec![40.0, 100.0, 880.0, 380.0],
            area: Some("content".to_string()),
        }),
        origin: orig("deck/slides/two.yaml", 3, 5, "elements.wf"),
        ..Default::default()
    }];

    let payload = slide_payload(&deck, "two");
    let chart_payload = payload
        .items
        .unwrap()
        .into_iter()
        .find(|i| i.id == "wf")
        .unwrap()
        .chart
        .unwrap();

    assert_eq!(chart_payload.connector_lines, Some(true));
    assert_eq!(chart_payload.gap_width, Some(150.0));
    assert!(chart_payload.overlap.is_none());
    assert_eq!(
        chart_payload.dates.as_ref().unwrap().pattern,
        "MMMM D, YYYY"
    );
    assert_eq!(chart_payload.dates.as_ref().unwrap().step_count, Some(1));
    assert_eq!(
        chart_payload.series[0].colors,
        Some(vec![Some("none".to_string()), None])
    );
    assert_eq!(
        chart_payload.series[0].spelled_labels,
        Some(vec![Some("$1.0B".to_string()), Some("$1.5B".to_string())])
    );
    assert_eq!(
        chart_payload.series[0].bars,
        Some(vec![Some(vec![0.0, 1000.0]), Some(vec![0.0, 1500.0])])
    );

    let encoded = json::to_string(&chart_payload).unwrap();
    assert!(encoded.contains("\"bars\":[[0,1000],[0,1500]]"));
    assert!(encoded.contains("\"gapWidth\":150"));
}
