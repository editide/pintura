mod common;

use std::fs;
use std::time::Instant;

use common::{DeckFixture, repo_root};
use pintura_cli::{
    BoxMeasure, ChartLabel, ChartMeasure, Checks, ContrastMeasure, ExportGaps, Finding,
    FontMeasure, FontSetting, Measurement, PictureMeasure, Runt,
};
use pintura_model::ColorMath;

fn box_m(fit: &str, overflow: f64, scale: Option<f64>) -> BoxMeasure {
    BoxMeasure::new(
        "revenue",
        "takeaway",
        "slide",
        fit,
        9,
        vec![4, 5],
        overflow,
        scale,
        None,
    )
}

#[test]
fn text_running_past_its_frame_is_an_error_naming_the_slide_and_element() {
    let measurement = Measurement {
        boxes: vec![box_m("none", 14.0, None)],
        ..Default::default()
    };
    let findings = Checks::text(&measurement, &FontSetting::current(&[] as &[&str]), None);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].level, "error");
    assert_eq!(findings[0].where_at, "revenue/takeaway");
    assert_eq!(
        findings[0].message,
        "text runs past its frame by 14pt, at 9 lines"
    );
}

#[test]
fn an_element_the_theme_repeats_on_every_slide_is_reported_once() {
    let measurement = Measurement {
        boxes: vec![
            BoxMeasure::new("cover", "footer", "theme", "none", 1, vec![1], 3.8, None, None),
            BoxMeasure::new(
                "revenue",
                "footer",
                "theme",
                "none",
                1,
                vec![1],
                4.2,
                None,
                None,
            ),
            BoxMeasure::new(
                "capital",
                "footer",
                "theme",
                "none",
                1,
                vec![1],
                4.2,
                None,
                None,
            ),
        ],
        ..Default::default()
    };
    let findings = Checks::text(&measurement, &FontSetting::current(&[] as &[&str]), None);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].where_at, "cover/footer");
    assert_eq!(
        findings[0].message,
        "text runs past its frame by up to 4.2pt, at 1 line, on 3 slides from the theme"
    );
}

#[test]
fn text_too_faint_against_what_it_sits_on_is_a_warning_naming_its_faintest() {
    let measurement = Measurement {
        contrasts: Some(vec![
            ContrastMeasure {
                slide: "cash".into(),
                id: "sources".into(),
                owner: "slide".into(),
                text: "$3.0B".into(),
                color: "#FFFFFF".into(),
                backdrop: "#78E2B3".into(),
                size: 10.0,
                bold: false,
                part: Some("label".into()),
            },
            ContrastMeasure {
                slide: "cash".into(),
                id: "sources".into(),
                owner: "slide".into(),
                text: "$1.3B".into(),
                color: "#FFFFFF".into(),
                backdrop: "#80DBF2".into(),
                size: 10.0,
                bold: false,
                part: Some("label".into()),
            },
            ContrastMeasure {
                slide: "cash".into(),
                id: "sources".into(),
                owner: "slide".into(),
                text: "$11.5B".into(),
                color: "#FFFFFF".into(),
                backdrop: "#2AC27F".into(),
                size: 10.0,
                bold: false,
                part: Some("label".into()),
            },
            ContrastMeasure {
                slide: "cash".into(),
                id: "units".into(),
                owner: "slide".into(),
                text: "(in $ billions)".into(),
                color: "#0A0F1F".into(),
                backdrop: "#FFFFFF".into(),
                size: 10.0,
                bold: false,
                part: None,
            },
        ]),
        ..Default::default()
    };
    let findings = Checks::contrast(&measurement);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].level, "warning");
    assert_eq!(findings[0].where_at, "cash/sources");
    assert_eq!(
        findings[0].message,
        "its data label \"$1.3B\", #FFFFFF on #80DBF2, has a contrast of 1.6:1, below 1.8:1, and 1 more like it"
    );
}

#[test]
fn white_on_a_bright_accent_professional_decks_use_is_contrast_enough() {
    let measurement = Measurement {
        contrasts: Some(vec![
            ContrastMeasure {
                slide: "cash".into(),
                id: "uses".into(),
                owner: "slide".into(),
                text: "$14.1B".into(),
                color: "#FFFFFF".into(),
                backdrop: "#20B3D8".into(),
                size: 10.0,
                bold: false,
                part: Some("label".into()),
            },
            ContrastMeasure {
                slide: "business".into(),
                id: "band".into(),
                owner: "slide".into(),
                text: "Data centers".into(),
                color: "#FFFFFF".into(),
                backdrop: "#ED7D31".into(),
                size: 11.0,
                bold: true,
                part: None,
            },
        ]),
        ..Default::default()
    };
    assert!(Checks::contrast(&measurement).is_empty());
}

#[test]
fn contrast_runs_from_one_for_the_same_luminance_to_twenty_one_for_black_on_white() {
    let most = ColorMath::contrast("#000000", "#FFFFFF");
    let none = ColorMath::contrast("#FFFFFF", "#FFFFFF");
    assert!((most - 21.0).abs() < 1e-9);
    assert!((none - 1.0).abs() < 1e-9);
}

#[test]
fn subpixel_overflow_is_rounding_rather_than_a_finding() {
    let measurement = Measurement {
        boxes: vec![box_m("none", 0.4, None)],
        ..Default::default()
    };
    assert!(Checks::text(&measurement, &FontSetting { wsl: false, windows_fonts_visible: false }, None).is_empty());
}

#[test]
fn text_that_would_wrap_past_its_frame_set_a_hair_wider_is_a_warning() {
    let mut b = box_m("none", 0.0, None);
    b.lines = 1;
    b.paragraphs = vec![1];
    b.tight = Some(5.4);
    let measurement = Measurement {
        boxes: vec![b],
        ..Default::default()
    };
    let findings = Checks::text(
        &measurement,
        &FontSetting {
            wsl: false,
            windows_fonts_visible: false,
        },
        None,
    );
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].level, "warning");
    assert_eq!(findings[0].where_at, "revenue/takeaway");
    assert_eq!(
        findings[0].message,
        "text barely fits its frame's width: set 1% wider, as another browser or PowerPoint may, it wraps 5.4pt past the frame"
    );
}

#[test]
fn text_with_room_to_spare_across_is_not_tight() {
    let mut b = box_m("none", 0.0, None);
    b.tight = Some(0.3);
    let measurement = Measurement {
        boxes: vec![b],
        ..Default::default()
    };
    assert!(Checks::text(
        &measurement,
        &FontSetting {
            wsl: false,
            windows_fonts_visible: false
        },
        None
    )
    .is_empty());
}

#[test]
fn a_paragraph_wrapping_onto_a_line_of_one_or_two_words_is_a_warning_quoting_it() {
    let mut b = box_m("none", 0.0, None);
    b.runts = Some(vec![Runt {
        paragraph: 1,
        text: "by Europe".into(),
        row: None,
        column: None,
    }]);
    let measurement = Measurement {
        boxes: vec![b],
        ..Default::default()
    };
    let findings = Checks::text(
        &measurement,
        &FontSetting {
            wsl: false,
            windows_fonts_visible: false,
        },
        None,
    );
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].level, "warning");
    assert_eq!(findings[0].where_at, "revenue/takeaway");
    assert_eq!(
        findings[0].message,
        "paragraph 2 wraps onto a last line of two words, \"by Europe\""
    );
}

#[test]
fn a_box_of_one_paragraph_wrapping_onto_one_word_names_no_paragraph() {
    let mut b = box_m("none", 0.0, None);
    b.paragraphs = vec![2];
    b.runts = Some(vec![Runt {
        paragraph: 0,
        text: "Europe".into(),
        row: None,
        column: None,
    }]);
    let measurement = Measurement {
        boxes: vec![b],
        ..Default::default()
    };
    let findings = Checks::text(
        &measurement,
        &FontSetting {
            wsl: false,
            windows_fonts_visible: false,
        },
        None,
    );
    assert_eq!(
        findings[0].message,
        "text wraps onto a last line of one word, \"Europe\""
    );
}

#[test]
fn a_table_cell_wrapping_onto_one_word_names_its_row_and_column() {
    let mut b = box_m("none", 0.0, None);
    b.kind = "table".into();
    b.paragraphs = vec![1, 2, 1];
    b.runts = Some(vec![
        Runt {
            paragraph: 0,
            text: "Europe".into(),
            row: Some(3),
            column: Some(2),
        },
        Runt {
            paragraph: 1,
            text: "total".into(),
            row: Some(4),
            column: Some(1),
        },
    ]);
    let measurement = Measurement {
        boxes: vec![b],
        ..Default::default()
    };
    let findings = Checks::text(
        &measurement,
        &FontSetting {
            wsl: false,
            windows_fonts_visible: false,
        },
        None,
    );
    assert_eq!(
        findings[0].message,
        "the cell at row 3, column 2 wraps onto a last line of one word, \"Europe\"; paragraph 2 of the cell at row 4, column 1 wraps onto a last line of one word, \"total\""
    );
}

#[test]
fn shrunk_text_that_still_overflows_names_its_scale() {
    let measurement = Measurement {
        boxes: vec![box_m("shrink", 3.5, Some(0.25))],
        ..Default::default()
    };
    let findings = Checks::text(
        &measurement,
        &FontSetting {
            wsl: false,
            windows_fonts_visible: false,
        },
        None,
    );
    assert_eq!(
        findings[0].message,
        "text overflows its box by 3.5pt even shrunk to 25%"
    );
}

#[test]
fn a_missing_font_on_wsl_names_the_fontconfig_fix() {
    let measurement = Measurement {
        fonts: vec![
            FontMeasure {
                family: "Georgia".into(),
                available: false,
            },
            FontMeasure {
                family: "Arial".into(),
                available: true,
            },
        ],
        ..Default::default()
    };
    let findings = Checks::text(
        &measurement,
        &FontSetting {
            wsl: true,
            windows_fonts_visible: false,
        },
        None,
    );
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].level, "warning");
    assert_eq!(findings[0].where_at, "font Georgia");
    assert!(findings[0].message.contains("<dir>/mnt/c/Windows/Fonts</dir>"));
    assert!(findings[0].message.contains("/etc/fonts/local.conf"));
}

#[test]
fn a_font_missing_even_from_the_windows_fonts_has_no_fix_to_name() {
    let measurement = Measurement {
        fonts: vec![FontMeasure {
            family: "Brand Sans".into(),
            available: false,
        }],
        ..Default::default()
    };
    let findings = Checks::text(
        &measurement,
        &FontSetting {
            wsl: true,
            windows_fonts_visible: true,
        },
        None,
    );
    assert!(!findings[0].message.contains("local.conf"));
}

#[test]
fn text_shrunk_below_the_themes_threshold_is_a_warning() {
    let measurement = Measurement {
        boxes: vec![box_m("shrink", 0.0, Some(0.55))],
        ..Default::default()
    };
    let findings = Checks::text(
        &measurement,
        &FontSetting {
            wsl: false,
            windows_fonts_visible: false,
        },
        Some(70.0),
    );
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].level, "warning");
    assert_eq!(
        findings[0].message,
        "text shrunk to 55%, below the theme's 70%"
    );
}

#[test]
fn without_a_threshold_in_the_theme_shrinking_is_never_a_finding() {
    let measurement = Measurement {
        boxes: vec![box_m("shrink", 0.0, Some(0.2))],
        ..Default::default()
    };
    assert!(Checks::text(
        &measurement,
        &FontSetting {
            wsl: false,
            windows_fonts_visible: false
        },
        None
    )
    .is_empty());
}

#[test]
fn each_seeded_fault_yields_its_finding_and_nothing_else() {
    let repo = repo_root();
    let faults = repo.join("src").join("Pintura.Tests").join("fixtures").join("faults");
    let presentation =
        pintura_loader::load_presentation(&faults, Some(&repo), None, None).unwrap();

    let mut findings = Checks::structure(&presentation);
    findings.extend(Checks::geometry(&presentation, None));
    findings.extend(Checks::consistency(&presentation));
    findings.extend(Checks::export(&presentation, None));

    let keys: Vec<String> = findings
        .iter()
        .map(|f| format!("{} {} {}", f.level, f.kind, f.where_at))
        .collect();
    assert_eq!(
        keys,
        vec![
            "error structure broken",
            "warning geometry off-slide/badge",
            "warning geometry overlap/second",
            "warning geometry near-miss/body",
            "warning geometry uneven-row/box",
            "error geometry wide-table/table",
            "warning consistency moved-title/title",
            "warning consistency small-body/body",
            "warning consistency off-slide/note",
            "warning export off-slide/pointer",
        ]
    );
    let broken = &findings[0];
    assert_eq!(
        broken.file.as_deref(),
        Some("src/Pintura.Tests/fixtures/faults/slides/broken.yaml")
    );
    assert_eq!(broken.line, Some(6));
    assert_eq!(broken.topic.as_deref(), Some("styles"));
}

#[test]
fn the_same_fill_and_opacity_on_several_slides_want_a_style() {
    let deck = DeckFixture::new();
    for slide in ["a", "b", "c"] {
        deck.write(
            &format!("deck/slides/{slide}.yaml"),
            "layout: content\nelements:\n  - id: credit\n    shape: rectangle\n    frame: [620, 442, 300, 24]\n    fill: dark1\n    opacity: 55\n    text: Credit\n",
        );
    }
    deck.write(
        "deck/presentation.yaml",
        "name: Test deck\ntheme: ../theme\nslides: [a, b, c]",
    );
    let findings = Checks::consistency(&deck.load());
    assert!(findings.iter().any(|f| f.message
        == "the same one-off formatting (fill: dark1, opacity: 55) is on 3 slides, a, b, c; name a style for it in styles.yaml"));
}

#[test]
fn the_same_fill_and_stroke_on_several_shapes_of_one_slide_want_a_style() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/a.yaml",
        "layout: content\nelements:\n  - { id: dot_1, shape: ellipse, frame: [100, 100, 20, 20], fill: accent1, stroke: none, bold: true, text: \"1\" }\n  - { id: dot_2, shape: ellipse, frame: [200, 100, 20, 20], fill: accent1, stroke: none, bold: true, text: \"2\" }\n  - { id: dot_3, shape: ellipse, frame: [300, 100, 20, 20], fill: accent1, stroke: none, bold: true, text: \"3\" }\n",
    );
    deck.write(
        "deck/presentation.yaml",
        "name: Test deck\ntheme: ../theme\nslides: [a]",
    );
    let findings = Checks::consistency(&deck.load());
    assert!(findings.iter().any(|f| f.where_at == "a/dot_1"
        && f.message
            == "the same one-off formatting (bold: true, fill: accent1, stroke: none) is on 3 elements of a (dot_1, dot_2, dot_3); name a style for it in styles.yaml"));
}

#[test]
fn the_same_formatting_on_two_shapes_of_one_slide_is_still_a_one_off() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/a.yaml",
        "layout: content\nelements:\n  - { id: dot_1, shape: ellipse, frame: [100, 100, 20, 20], fill: accent1, stroke: none, bold: true, text: \"1\" }\n  - { id: dot_2, shape: ellipse, frame: [200, 100, 20, 20], fill: accent1, stroke: none, bold: true, text: \"2\" }\n",
    );
    deck.write(
        "deck/presentation.yaml",
        "name: Test deck\ntheme: ../theme\nslides: [a]",
    );
    let findings = Checks::consistency(&deck.load());
    assert!(!findings
        .iter()
        .any(|f| f.message.contains("one-off formatting")));
}

#[test]
fn the_same_fill_on_boxes_of_different_styles_is_a_coincidence_rather_than_a_style() {
    let deck = DeckFixture::new();
    for (slide, style) in [("a", "lead"), ("b", "caption"), ("c", "callout")] {
        deck.write(
            &format!("deck/slides/{slide}.yaml"),
            &format!("layout: content\nelements:\n  - id: box\n    shape: rectangle\n    frame: left\n    style: {style}\n    fill: dark1\n"),
        );
    }
    deck.write(
        "deck/presentation.yaml",
        "name: Test deck\ntheme: ../theme\nslides: [a, b, c]",
    );
    let findings = Checks::consistency(&deck.load());
    assert!(!findings
        .iter()
        .any(|f| f.message.contains("one-off formatting")));
}

#[test]
fn alignment_only_overrides_are_not_flagged_as_repeated_one_offs() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/a.yaml",
        r#"layout: content
elements:
  - { id: r1, text: "100", align: right, frame: [60, 100, 80, 20] }
  - { id: r2, text: "200", align: right, frame: [60, 130, 80, 20] }
  - { id: r3, text: "300", align: right, frame: [60, 160, 80, 20] }
  - { id: v1, text: "A", valign: bottom, frame: [180, 100, 80, 20] }
  - { id: v2, text: "B", valign: bottom, frame: [180, 130, 80, 20] }
  - { id: v3, text: "C", valign: bottom, frame: [180, 160, 80, 20] }
  - { id: b1, text: "X", align: center, valign: top, frame: [300, 100, 80, 20] }
  - { id: b2, text: "Y", align: center, valign: top, frame: [300, 130, 80, 20] }
  - { id: b3, text: "Z", align: center, valign: top, frame: [300, 160, 80, 20] }
"#,
    );
    deck.write(
        "deck/presentation.yaml",
        "name: Test deck\ntheme: ../theme\nslides: [a]",
    );
    let findings = Checks::consistency(&deck.load());
    assert!(!findings
        .iter()
        .any(|f| f.message.contains("one-off formatting")));
}

#[test]
fn styling_one_offs_with_or_without_alignment_are_still_flagged() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/a.yaml",
        r#"layout: content
elements:
  - { id: p1, text: "P1", size: 10, insets: [7, 0, 0, 0], frame: [60, 100, 80, 20] }
  - { id: p2, text: "P2", size: 10, insets: [7, 0, 0, 0], frame: [160, 100, 80, 20] }
  - { id: p3, text: "P3", size: 10, insets: [7, 0, 0, 0], frame: [260, 100, 80, 20] }
  - { id: c1, text: "C1", color: dark1, align: left, frame: [60, 160, 80, 20] }
  - { id: c2, text: "C2", color: dark1, align: left, frame: [160, 160, 80, 20] }
  - { id: c3, text: "C3", color: dark1, align: left, frame: [260, 160, 80, 20] }
  - { id: b1, shape: rectangle, fill: light1, stroke: { color: accent1, width: 1 }, frame: [60, 220, 80, 40] }
  - { id: b2, shape: rectangle, fill: light1, stroke: { color: accent1, width: 1 }, frame: [160, 220, 80, 40] }
  - { id: b3, shape: rectangle, fill: light1, stroke: { color: accent1, width: 1 }, frame: [260, 220, 80, 40] }
"#,
    );
    deck.write(
        "deck/presentation.yaml",
        "name: Test deck\ntheme: ../theme\nslides: [a]",
    );
    let findings = Checks::consistency(&deck.load());
    let messages: Vec<&str> = findings.iter().map(|f| f.message.as_str()).collect();
    assert!(messages.contains(
        &"the same one-off formatting (size: 10, insets: [7, 0, 0, 0]) is on 3 elements of a (p1, p2, p3); name a style for it in styles.yaml"
    ));
    assert!(messages.contains(
        &"the same one-off formatting (color: dark1, align: left) is on 3 elements of a (c1, c2, c3); name a style for it in styles.yaml"
    ));
    assert!(messages.contains(
        &"the same one-off formatting (fill: light1, stroke.color: accent1, stroke.width: 1) is on 3 elements of a (b1, b2, b3); name a style for it in styles.yaml"
    ));
}

#[test]
fn a_slide_size_of_its_own_exports_as_it_is() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/presentation.yaml",
        "name: Test deck\ntheme: ../theme\nsize: [1088, 612]\nslides: [one, two]\n",
    );
    assert!(Checks::export(&deck.load(), None).is_empty());
}

#[test]
fn every_presentation_comes_back_clean() {
    let repo = repo_root();
    let mut roots: Vec<_> = fs::read_dir(repo.join("presentations"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    roots.push(
        repo.join("src")
            .join("Pintura.Tests")
            .join("fixtures")
            .join("charts"),
    );
    for root in roots {
        let presentation = pintura_loader::load_presentation(&root, None, None, None).unwrap();
        let mut findings = Checks::structure(&presentation);
        findings.extend(Checks::geometry(&presentation, None));
        findings.extend(Checks::consistency(&presentation));
        assert!(findings.is_empty(), "{}: {findings:?}", root.display());
    }
}

#[test]
fn a_title_in_a_style_of_its_own_is_not_measured_against_the_other_titles() {
    let deck = DeckFixture::new();
    deck.write(
        "theme/layouts/cover.yaml",
        "name: Cover\ntitle: { frame: [60, 190, 840, 90], style: display }\n",
    );
    deck.write("deck/slides/one.yaml", "layout: cover\ntitle: Hello");
    for id in ["two", "three", "four"] {
        deck.write(&format!("deck/slides/{id}.yaml"), "layout: content\ntitle: Results");
    }
    deck.write(
        "deck/presentation.yaml",
        "name: Test deck\ntheme: ../theme\nslides: [one, two, three, four]\n",
    );
    let styles = DeckFixture::STYLES.replace(
        "  title: { font: heading, size: 28 }",
        "  title: { font: heading, size: 28 }\n  display: { font: heading, size: 40 }",
    );
    deck.write("theme/styles.yaml", &styles);
    assert!(Checks::consistency(&deck.load()).is_empty());
}

#[test]
fn a_title_sized_by_its_layout_is_not_measured_against_the_other_titles() {
    let deck = DeckFixture::new();
    deck.write(
        "theme/layouts/cover.yaml",
        "name: Cover\ntitle: { frame: [60, 190, 840, 90], size: 48 }\n",
    );
    deck.write("deck/slides/one.yaml", "layout: cover\ntitle: Hello");
    for id in ["two", "three", "four"] {
        deck.write(&format!("deck/slides/{id}.yaml"), "layout: content\ntitle: Results");
    }
    deck.write(
        "deck/presentation.yaml",
        "name: Test deck\ntheme: ../theme\nslides: [one, two, three, four]\n",
    );
    assert!(Checks::consistency(&deck.load()).is_empty());
}

#[test]
fn a_box_inside_another_is_layering_rather_than_an_overlap() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Results\nelements:\n  - id: card\n    shape: rectangle\n    frame: [100, 200, 300, 200]\n  - id: label\n    text: Inside the card\n    frame: [120, 220, 200, 40]\n",
    );
    assert!(Checks::geometry(&deck.load(), None).is_empty());
}

#[test]
fn interlocking_home_plate_and_chevrons_do_not_report_an_overlap() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Results\nelements:\n  - id: phase_0\n    shape: home_plate\n    adjust: { point: 9 }\n    frame: [100, 200, 60, 46]\n  - id: phase_1\n    shape: chevron\n    adjust: { point: 9 }\n    frame: [158, 200, 60, 46]\n  - id: phase_2\n    shape: chevron\n    adjust: { point: 9 }\n    frame: [216, 200, 60, 46]\n",
    );
    let overlaps: Vec<_> = Checks::geometry(&deck.load(), None)
        .into_iter()
        .filter(|f| f.message.starts_with("overlaps"))
        .collect();
    assert!(overlaps.is_empty());
}

#[test]
fn overlapping_chevrons_are_still_reported() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Results\nelements:\n  - id: phase_0\n    shape: home_plate\n    adjust: { point: 9 }\n    frame: [100, 200, 60, 46]\n  - id: phase_1\n    shape: chevron\n    adjust: { point: 9 }\n    frame: [148, 200, 60, 46]\n",
    );
    let overlaps: Vec<_> = Checks::geometry(&deck.load(), None)
        .into_iter()
        .filter(|f| f.message.starts_with("overlaps"))
        .collect();
    assert_eq!(overlaps.len(), 1);
    assert_eq!(overlaps[0].where_at, "two/phase_1");
    assert!(overlaps[0].message.starts_with("overlaps phase_0"));
}

#[test]
fn non_rectangular_shapes_test_their_drawn_geometry_for_overlaps() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        r#"layout: content
title: Results
elements:
  - id: diamond
    shape: diamond
    frame: [60, 120, 80, 80]
  - id: corner_clear
    shape: rectangle
    frame: [120, 120, 40, 20]
  - id: ellipse
    shape: ellipse
    frame: [200, 120, 100, 100]
  - id: outside_arc
    shape: rectangle
    frame: [288, 120, 40, 12]
  - id: para_a
    shape: parallelogram
    adjust: { slant: 20 }
    frame: [360, 120, 80, 60]
  - id: para_b
    shape: parallelogram
    adjust: { slant: 20 }
    frame: [425, 120, 80, 60]
  - id: arrow
    shape: arrow
    adjust: { point: 20 }
    frame: [60, 260, 100, 60]
  - id: beside_shaft
    shape: rectangle
    frame: [60, 260, 60, 12]
  - id: triangle
    shape: triangle
    direction: up
    frame: [240, 260, 80, 80]
  - id: hits_triangle
    shape: rectangle
    frame: [295, 290, 40, 40]
"#,
    );
    let overlaps: Vec<_> = Checks::geometry(&deck.load(), None)
        .into_iter()
        .filter(|f| f.message.starts_with("overlaps"))
        .collect();
    assert_eq!(overlaps.len(), 1);
    assert_eq!(overlaps[0].where_at, "two/hits_triangle");
    assert!(overlaps[0].message.starts_with("overlaps triangle"));
}

#[test]
fn a_line_running_through_a_box_between_the_two_it_joins_is_reported_on_the_line() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        r#"layout: content
title: Results
elements:
  - id: first
    shape: rectangle
    frame: [100, 200, 100, 50]
  - id: middle
    shape: rectangle
    frame: [270, 210, 60, 50]
  - id: last
    shape: rectangle
    frame: [400, 200, 100, 50]
  - id: link
    line: { from: [200, 225], to: [400, 225] }
    end: triangle
"#,
    );
    let findings: Vec<_> = Checks::geometry(&deck.load(), None)
        .into_iter()
        .filter(|f| f.message.starts_with("runs through"))
        .collect();
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].where_at, "two/link");
    assert_eq!(findings[0].message, "runs through middle");
}

#[test]
fn an_arc_running_through_a_box_is_reported_but_not_one_ending_inside_a_box_it_points_into() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        r#"layout: content
title: Results
elements:
  - id: start
    shape: rectangle
    frame: [70, 280, 60, 40]
  - id: crossed
    shape: rectangle
    frame: [220, 185, 60, 40]
  - id: loop
    arc: { from: 180, to: 359 }
    frame: [100, 200, 300, 200]
    end: triangle
"#,
    );
    let messages: Vec<_> = Checks::geometry(&deck.load(), None)
        .into_iter()
        .filter(|f| f.message.starts_with("runs through"))
        .map(|f| f.message)
        .collect();
    assert_eq!(messages, vec!["runs through crossed"]);
}

#[test]
fn a_line_crossing_a_text_box_with_nothing_drawn_around_it_counts_only_where_its_text_is() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        r#"layout: content
title: Results
elements:
  - id: note
    text: A short note
    frame: [200, 200, 300, 100]
  - id: under
    line: { from: [150, 280], to: [550, 280] }
  - id: through
    line: { from: [150, 210], to: [550, 210] }
"#,
    );
    let mut b = BoxMeasure::new("two", "note", "slide", "none", 1, vec![1], 0.0, None, None);
    b.ink = Some(vec![vec![200.0, 200.0, 120.0, 20.0]]);
    let measurement = Measurement {
        boxes: vec![b],
        ..Default::default()
    };
    let findings: Vec<_> = Checks::geometry(&deck.load(), Some(&measurement))
        .into_iter()
        .filter(|f| f.message.starts_with("runs through"))
        .collect();
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].where_at, "two/through");
    assert_eq!(findings[0].message, "runs through note's text");
}

#[test]
fn facing_edges_a_few_points_apart_are_spacing_rather_than_a_near_miss() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Results\nelements:\n  - id: body\n    text: Body\n    frame: content\n  - id: source\n    text: Source\n    frame: [40, 482, 600, 20]\n",
    );
    assert!(Checks::geometry(&deck.load(), None).is_empty());
}

#[test]
fn an_item_layered_inside_another_is_not_a_near_miss_for_items_outside_it() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Results\nelements:\n  - id: panel\n    shape: rectangle\n    frame: [40, 120, 500, 320]\n  - id: highlight\n    shape: rectangle\n    frame: [480, 292, 40, 130]\n  - id: side_head\n    text: Beside the panel\n    frame: [560, 290, 300, 18]\n",
    );
    assert!(Checks::geometry(&deck.load(), None).is_empty());
}

#[test]
fn items_layered_inside_the_same_one_are_still_near_misses_for_each_other() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Results\nelements:\n  - id: panel\n    shape: rectangle\n    frame: [40, 120, 500, 320]\n  - id: first\n    text: First\n    frame: [60, 140, 200, 40]\n  - id: second\n    text: Second\n    frame: [280, 142, 200, 40]\n",
    );
    let wheres: Vec<_> = Checks::geometry(&deck.load(), None)
        .into_iter()
        .map(|f| f.where_at)
        .collect();
    assert_eq!(wheres, vec!["two/second"]);
}

#[test]
fn items_sharing_a_centre_line_are_aligned_rather_than_near_misses() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Results\nelements:\n  - id: label\n    text: Label\n    frame: [60, 140, 100, 20]\n  - id: icon\n    shape: ellipse\n    frame: [170, 142, 16, 16]\n  - id: off_centre\n    shape: ellipse\n    frame: [200, 141, 16, 16]\n",
    );
    let wheres: Vec<_> = Checks::geometry(&deck.load(), None)
        .into_iter()
        .map(|f| f.where_at)
        .collect();
    assert_eq!(wheres, vec!["two/off_centre"]);
}

#[test]
fn text_edges_its_alignment_leaves_ragged_are_not_near_misses() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Results\nelements:\n  - id: head\n    text: A centred head\n    align: center\n    valign: middle\n    frame: [50, 140, 240, 20]\n  - id: badge\n    shape: ellipse\n    frame: [52, 170, 30, 30]\n  - id: label\n    text: Left-aligned label\n    frame: [400, 140, 238, 40]\n  - id: note\n    text: Another left-aligned note\n    frame: [400, 200, 240, 42]\n",
    );
    assert!(Checks::geometry(&deck.load(), None).is_empty());
}

#[test]
fn text_edges_its_alignment_anchors_are_still_near_misses() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Results\nelements:\n  - id: badge\n    shape: ellipse\n    frame: [400, 100, 30, 30]\n  - id: label\n    text: Left-aligned label\n    frame: [402, 140, 238, 40]\n",
    );
    let findings = Checks::geometry(&deck.load(), None);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].where_at, "two/label");
    assert_eq!(
        findings[0].message,
        "left edge at x 402 is 2pt from badge's left edge at x 400"
    );
}

#[test]
fn text_in_a_box_it_draws_keeps_every_edge() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Results\nelements:\n  - id: badge\n    shape: ellipse\n    frame: [52, 100, 30, 30]\n  - id: band\n    text: A filled band\n    align: center\n    fill: light2\n    frame: [50, 140, 240, 20]\n",
    );
    let wheres: Vec<_> = Checks::geometry(&deck.load(), None)
        .into_iter()
        .map(|f| f.where_at)
        .collect();
    assert_eq!(wheres, vec!["two/band"]);
}

#[test]
fn a_straight_lines_run_is_compared_only_with_other_lines() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Results\nelements:\n  - id: box\n    shape: rectangle\n    frame: [365, 256, 200, 60]\n  - id: arrow\n    line: { from: [300, 254], to: [365, 254] }\n  - id: label\n    shape: rectangle\n    text: Beside the arrow\n    frame: [600, 140, 120, 20]\n  - id: other_arrow\n    line: { from: [600, 162], to: [700, 162] }\n",
    );
    assert!(Checks::geometry(&deck.load(), None).is_empty());
}

#[test]
fn a_straight_line_ending_short_of_a_box_or_off_another_line_is_a_near_miss() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Results\nelements:\n  - id: box\n    shape: rectangle\n    frame: [400, 300, 200, 60]\n  - id: down\n    line: { from: [500, 200], to: [500, 298] }\n  - id: across\n    line: { from: [100, 150], to: [300, 150] }\n  - id: below\n    line: { from: [320, 152], to: [380, 152] }\n",
    );
    let list: Vec<_> = Checks::geometry(&deck.load(), None)
        .into_iter()
        .map(|f| format!("{}: {}", f.where_at, f.message))
        .collect();
    assert_eq!(
        list,
        vec![
            "two/down: end at y 298 is 2pt from box's top edge at y 300",
            "two/below: start at y 152 is 2pt from across's start at y 150; end at y 152 is 2pt from across's start at y 150",
        ]
    );
}

#[test]
fn a_contained_picture_is_placed_where_its_image_draws_rather_than_by_its_frame() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/media/logo.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 176 41"/>"#,
    );
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Results\nelements:\n  - id: logo\n    picture: ../media/logo.svg\n    frame: [371.5, 224, 217, 41]\n  - id: framed\n    shape: rectangle\n    frame: [373, 300, 140, 30]\n  - id: drawn\n    shape: rectangle\n    frame: [390, 360, 100, 30]\n",
    );
    let measurement = Measurement {
        pictures: Some(vec![PictureMeasure {
            slide: "two".into(),
            id: "logo".into(),
            owner: "slide".into(),
            drawn: vec![392.0, 224.0, 176.0, 41.0],
            margins: None,
        }]),
        ..Default::default()
    };
    let findings = Checks::geometry(&deck.load(), Some(&measurement));
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].where_at, "two/drawn");
    assert_eq!(
        findings[0].message,
        "left edge at x 390 is 2pt from logo's left edge at x 392"
    );
}

#[test]
fn unused_theme_areas_are_ignored_while_layout_and_used_areas_remain_near_misses() {
    let deck = DeckFixture::new();
    deck.write(
        "theme/layouts/custom.yaml",
        "name: Custom\nareas:\n  band: [100, 200, 500, 100]\n",
    );
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\nelements:\n  - id: card\n    shape: rectangle\n    frame: [200, 102, 268, 40]\n",
    );
    let unused = Checks::geometry(&deck.load(), None);
    assert!(unused.is_empty());

    deck.write(
        "deck/slides/two.yaml",
        "layout: content\nelements:\n  - id: used\n    shape: rectangle\n    frame: left\n  - id: card\n    shape: rectangle\n    frame: [500, 102, 200, 40]\n",
    );
    let referenced = Checks::geometry(&deck.load(), None);
    assert!(referenced.iter().any(|f| f.where_at == "two/card"
        && f.message == "top edge at y 102 is 2pt from the left area's top edge at y 100"));

    deck.write(
        "deck/slides/two.yaml",
        "layout: custom\nelements:\n  - id: card\n    shape: rectangle\n    frame: [102, 220, 200, 40]\n",
    );
    let layout_area = Checks::geometry(&deck.load(), None);
    assert!(layout_area.iter().any(|f| f.where_at == "two/card"
        && f.message == "left edge at x 102 is 2pt from the band area's left edge at x 100"));
}

#[test]
fn regular_vertical_stack_checks_only_outer_bounds_against_another_column() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\nelements:\n  - id: matrix\n    shape: rectangle\n    frame: [56, 107, 540, 317]\n  - id: k1\n    shape: ellipse\n    frame: [620, 369, 15, 15]\n  - id: k2\n    shape: ellipse\n    frame: [620, 388, 15, 15]\n  - id: k3\n    shape: ellipse\n    frame: [620, 407, 15, 15]\n  - id: k4\n    shape: ellipse\n    frame: [620, 426, 15, 15]\n  - id: k5\n    shape: ellipse\n    frame: [620, 445, 15, 15]\n",
    );
    assert!(Checks::geometry(&deck.load(), None).is_empty());

    deck.write(
        "deck/slides/two.yaml",
        "layout: content\nelements:\n  - id: k1\n    shape: ellipse\n    frame: [620, 369, 15, 15]\n  - id: k2\n    shape: ellipse\n    frame: [620, 388, 15, 15]\n  - id: k3\n    shape: ellipse\n    frame: [620, 407, 15, 15]\n  - id: k4\n    shape: ellipse\n    frame: [620, 426, 15, 15]\n  - id: k5\n    shape: ellipse\n    frame: [620, 445, 15, 15]\n  - id: matrix\n    shape: rectangle\n    frame: [56, 107, 540, 317]\n",
    );
    assert!(Checks::geometry(&deck.load(), None).is_empty());

    deck.write(
        "deck/slides/two.yaml",
        "layout: content\nelements:\n  - id: matrix\n    shape: rectangle\n    frame: [56, 107, 540, 355]\n  - id: k1\n    shape: ellipse\n    frame: [620, 109, 15, 15]\n  - id: k2\n    shape: ellipse\n    frame: [620, 128, 15, 15]\n  - id: k3\n    shape: ellipse\n    frame: [620, 147, 15, 15]\n",
    );
    let outer_bound = Checks::geometry(&deck.load(), None);
    assert_eq!(outer_bound.len(), 1);
    assert_eq!(outer_bound[0].where_at, "two/k1");
    assert_eq!(
        outer_bound[0].message,
        "top edge at y 109 is 2pt from matrix's top edge at y 107"
    );
}

#[test]
fn regular_horizontal_stack_checks_only_outer_bounds() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\nelements:\n  - id: note\n    shape: rectangle\n    frame: [120, 200, 144, 40]\n  - id: s1\n    shape: rectangle\n    frame: [100, 112, 80, 40]\n  - id: s2\n    shape: rectangle\n    frame: [182, 112, 80, 40]\n  - id: s3\n    shape: rectangle\n    frame: [264, 112, 80, 40]\n  - id: s4\n    shape: rectangle\n    frame: [346, 112, 80, 40]\n",
    );
    assert!(Checks::geometry(&deck.load(), None).is_empty());

    deck.write(
        "deck/slides/two.yaml",
        "layout: content\nelements:\n  - id: note\n    shape: rectangle\n    frame: [98, 200, 140, 40]\n  - id: s1\n    shape: rectangle\n    frame: [100, 112, 80, 40]\n  - id: s2\n    shape: rectangle\n    frame: [182, 112, 80, 40]\n  - id: s3\n    shape: rectangle\n    frame: [264, 112, 80, 40]\n",
    );
    let outer_bound = Checks::geometry(&deck.load(), None);
    assert_eq!(outer_bound.len(), 1);
    assert_eq!(outer_bound[0].where_at, "two/s1");
    assert_eq!(
        outer_bound[0].message,
        "left edge at x 100 is 2pt from note's left edge at x 98"
    );
}

#[test]
fn a_picture_whose_image_has_empty_margins_built_in_wants_trimming() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/media/logo.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 40"/>"#,
    );
    deck.write(
        "deck/media/icon.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"/>"#,
    );
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Results\nelements:\n  - id: logo\n    picture: ../media/logo.svg\n    frame: [40, 100, 100, 40]\n  - id: icon\n    picture: ../media/icon.svg\n    fill: accent1\n    frame: [40, 200, 24, 24]\n",
    );
    let measurement = Measurement {
        pictures: Some(vec![
            PictureMeasure {
                slide: "two".into(),
                id: "logo".into(),
                owner: "slide".into(),
                drawn: vec![40.0, 100.0, 100.0, 40.0],
                margins: Some(vec![0.037, 0.193, 0.038, 0.253]),
            },
            PictureMeasure {
                slide: "two".into(),
                id: "icon".into(),
                owner: "slide".into(),
                drawn: vec![40.0, 200.0, 24.0, 24.0],
                margins: Some(vec![0.1, 0.1, 0.1, 0.1]),
            },
        ]),
        ..Default::default()
    };
    let findings = Checks::geometry(&deck.load(), Some(&measurement));
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].where_at, "two/logo");
    assert_eq!(
        findings[0].message,
        "../media/logo.svg has empty margins built in, 19% of its height at the top and 25% at the bottom, so its frame doesn't meet what it draws; trim the file"
    );
}

#[test]
fn text_inside_a_charts_frame_is_reported_where_its_lines_cross_the_charts_labels() {
    let deck = DeckFixture::new();
    deck.chart("type: clustered_column\ndata: revenue.csv");
    deck.write(
        "deck/slides/chart.yaml",
        "layout: content\ntitle: Results\nelements:\n  - { id: chart, chart: revenue, frame: [40, 100, 600, 300] }\n  - { id: note, text: A note, frame: [60, 360, 300, 40] }\n  - { id: aside, text: Clear of the labels, frame: [400, 110, 200, 40] }\n",
    );
    let mut note = BoxMeasure::new("chart", "note", "slide", "none", 1, vec![1], 0.0, None, None);
    note.ink = Some(vec![vec![62.0, 372.0, 80.0, 14.0]]);
    let mut aside = BoxMeasure::new("chart", "aside", "slide", "none", 1, vec![1], 0.0, None, None);
    aside.ink = Some(vec![vec![402.0, 112.0, 120.0, 14.0]]);
    let measurement = Measurement {
        boxes: vec![note, aside],
        charts: Some(vec![ChartMeasure {
            slide: "chart".into(),
            id: "chart".into(),
            labels: vec![
                ChartLabel {
                    text: "2024".into(),
                    rect: vec![120.0, 380.0, 30.0, 12.0],
                    clipped: false,
                    moved: None,
                    part: None,
                },
                ChartLabel {
                    text: "2025".into(),
                    rect: vec![300.0, 380.0, 30.0, 12.0],
                    clipped: false,
                    moved: None,
                    part: None,
                },
                ChartLabel {
                    text: "4,086".into(),
                    rect: vec![430.0, 140.0, 36.0, 12.0],
                    clipped: false,
                    moved: None,
                    part: None,
                },
            ],
        }]),
        ..Default::default()
    };
    let findings = Checks::geometry(&deck.load(), Some(&measurement));
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].where_at, "chart/note");
    assert_eq!(findings[0].message, "its text crosses chart's label 2024");
}

#[test]
fn data_labels_with_no_room_past_the_plots_edge_are_reported_with_how_to_make_room() {
    let deck = DeckFixture::new();
    deck.chart("type: clustered_column\ndata: revenue.csv");
    deck.write(
        "deck/slides/chart.yaml",
        "layout: content\ntitle: Results\nelements:\n  - { id: chart, chart: revenue, frame: [40, 100, 600, 300] }\n",
    );
    let measurement = Measurement {
        charts: Some(vec![ChartMeasure {
            slide: "chart".into(),
            id: "chart".into(),
            labels: vec![
                ChartLabel {
                    text: "2024".into(),
                    rect: vec![120.0, 380.0, 30.0, 12.0],
                    clipped: false,
                    moved: None,
                    part: None,
                },
                ChartLabel {
                    text: "$8.5B".into(),
                    rect: vec![430.0, 110.0, 36.0, 12.0],
                    clipped: false,
                    moved: Some("top".into()),
                    part: None,
                },
                ChartLabel {
                    text: "$8.0B".into(),
                    rect: vec![500.0, 110.0, 36.0, 12.0],
                    clipped: false,
                    moved: Some("top".into()),
                    part: None,
                },
                ChartLabel {
                    text: "($1.2B)".into(),
                    rect: vec![300.0, 360.0, 36.0, 12.0],
                    clipped: false,
                    moved: Some("bottom".into()),
                    part: None,
                },
            ],
        }]),
        ..Default::default()
    };
    let list: Vec<_> = Checks::geometry(&deck.load(), Some(&measurement))
        .into_iter()
        .map(|f| format!("{} {}", f.where_at, f.message))
        .collect();
    assert_eq!(
        list,
        vec![
            "chart/chart its data labels $8.5B and $8.0B have no room past its top edge, so they're drawn over their data; raise its value axis's max",
            "chart/chart its data label ($1.2B) has no room past its bottom edge, so it's drawn over its data; lower its value axis's min",
        ]
    );
}

#[test]
fn a_data_label_drawn_over_its_charts_category_labels_is_reported() {
    let deck = DeckFixture::new();
    deck.chart("type: clustered_column\ndata: revenue.csv");
    deck.write(
        "deck/slides/chart.yaml",
        "layout: content\ntitle: Results\nelements:\n  - { id: chart, chart: revenue, frame: [40, 100, 600, 300] }\n",
    );
    let measurement = Measurement {
        charts: Some(vec![ChartMeasure {
            slide: "chart".into(),
            id: "chart".into(),
            labels: vec![
                ChartLabel {
                    text: "2024".into(),
                    rect: vec![120.0, 380.0, 30.0, 12.0],
                    clipped: false,
                    moved: None,
                    part: Some("category_axis".into()),
                },
                ChartLabel {
                    text: "2025".into(),
                    rect: vec![300.0, 380.0, 30.0, 12.0],
                    clipped: false,
                    moved: None,
                    part: Some("category_axis".into()),
                },
                ChartLabel {
                    text: "($49M)".into(),
                    rect: vec![296.0, 374.0, 38.0, 12.0],
                    clipped: false,
                    moved: None,
                    part: Some("label".into()),
                },
                ChartLabel {
                    text: "$2.6B".into(),
                    rect: vec![120.0, 200.0, 36.0, 12.0],
                    clipped: false,
                    moved: None,
                    part: Some("label".into()),
                },
            ],
        }]),
        ..Default::default()
    };
    let findings = Checks::geometry(&deck.load(), Some(&measurement));
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].where_at, "chart/chart");
    assert_eq!(
        findings[0].message,
        "its data label ($49M) crosses its category label 2025; lower its value axis's min"
    );
}

#[test]
fn axis_labels_touching_text_or_the_other_axiss_labels_are_squeezed() {
    let deck = DeckFixture::new();
    deck.chart("type: line\ndata: revenue.csv");
    deck.write(
        "deck/slides/chart.yaml",
        "layout: content\ntitle: Results\nelements:\n  - { id: chart, chart: revenue, frame: [40, 120, 600, 280] }\n  - { id: units, text: (in %), frame: [40, 100, 150, 16] }\n",
    );
    let mut units = BoxMeasure::new("chart", "units", "slide", "none", 1, vec![1], 0.0, None, None);
    units.ink = Some(vec![vec![40.0, 101.0, 40.0, 14.0]]);
    let measurement = Measurement {
        boxes: vec![units],
        charts: Some(vec![ChartMeasure {
            slide: "chart".into(),
            id: "chart".into(),
            labels: vec![
                ChartLabel {
                    text: "10%".into(),
                    rect: vec![44.0, 116.6, 20.0, 12.0],
                    clipped: false,
                    moved: None,
                    part: Some("value_axis".into()),
                },
                ChartLabel {
                    text: "(40%)".into(),
                    rect: vec![40.0, 378.0, 28.0, 12.0],
                    clipped: false,
                    moved: None,
                    part: Some("value_axis".into()),
                },
                ChartLabel {
                    text: "Sep 30".into(),
                    rect: vec![60.0, 388.0, 30.0, 12.0],
                    clipped: false,
                    moved: None,
                    part: Some("category_axis".into()),
                },
                ChartLabel {
                    text: "Oct 3".into(),
                    rect: vec![120.0, 388.0, 30.0, 12.0],
                    clipped: false,
                    moved: None,
                    part: Some("category_axis".into()),
                },
            ],
        }]),
        ..Default::default()
    };
    let findings = Checks::geometry(&deck.load(), Some(&measurement));
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].where_at, "chart/chart");
    assert_eq!(
        findings[0].message,
        "its axis labels are squeezed: (40%) crosses Sep 30; 10% is 1.6pt from units's text; leave 3pt around them"
    );
}

#[test]
fn axis_labels_with_room_around_them_are_not_squeezed() {
    let deck = DeckFixture::new();
    deck.chart("type: line\ndata: revenue.csv");
    deck.write(
        "deck/slides/chart.yaml",
        "layout: content\ntitle: Results\nelements:\n  - { id: chart, chart: revenue, frame: [40, 120, 600, 280] }\n  - { id: units, text: (in %), frame: [40, 100, 150, 16] }\n",
    );
    let mut units = BoxMeasure::new("chart", "units", "slide", "none", 1, vec![1], 0.0, None, None);
    units.ink = Some(vec![vec![40.0, 101.0, 40.0, 14.0]]);
    let measurement = Measurement {
        boxes: vec![units],
        charts: Some(vec![ChartMeasure {
            slide: "chart".into(),
            id: "chart".into(),
            labels: vec![
                ChartLabel {
                    text: "10%".into(),
                    rect: vec![44.0, 124.0, 20.0, 12.0],
                    clipped: false,
                    moved: None,
                    part: Some("value_axis".into()),
                },
                ChartLabel {
                    text: "(40%)".into(),
                    rect: vec![40.0, 370.0, 28.0, 12.0],
                    clipped: false,
                    moved: None,
                    part: Some("value_axis".into()),
                },
                ChartLabel {
                    text: "10%".into(),
                    rect: vec![70.0, 340.0, 20.0, 12.0],
                    clipped: false,
                    moved: None,
                    part: Some("label".into()),
                },
                ChartLabel {
                    text: "Sep 30".into(),
                    rect: vec![60.0, 388.0, 30.0, 12.0],
                    clipped: false,
                    moved: None,
                    part: Some("category_axis".into()),
                },
            ],
        }]),
        ..Default::default()
    };
    assert!(Checks::geometry(&deck.load(), Some(&measurement)).is_empty());
}

#[test]
fn an_axis_label_the_plot_narrowed_for_is_an_export_warning_since_powerpoint_cuts_it_off() {
    let deck = DeckFixture::new();
    deck.chart("type: line\ndata: revenue.csv");
    deck.write(
        "deck/slides/chart.yaml",
        "layout: content\ntitle: Results\nelements:\n  - { id: chart, chart: revenue, frame: [40, 100, 600, 300] }\n",
    );
    let measurement = Measurement {
        charts: Some(vec![ChartMeasure {
            slide: "chart".into(),
            id: "chart".into(),
            labels: vec![
                ChartLabel {
                    text: "2024".into(),
                    rect: vec![40.0, 380.0, 30.0, 12.0],
                    clipped: true,
                    moved: None,
                    part: None,
                },
                ChartLabel {
                    text: "2025".into(),
                    rect: vec![300.0, 380.0, 30.0, 12.0],
                    clipped: false,
                    moved: None,
                    part: None,
                },
                ChartLabel {
                    text: "2026".into(),
                    rect: vec![600.0, 380.0, 30.0, 12.0],
                    clipped: true,
                    moved: None,
                    part: None,
                },
            ],
        }]),
        ..Default::default()
    };
    let findings = Checks::export(&deck.load(), Some(&measurement));
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].where_at, "chart/chart");
    assert_eq!(
        findings[0].message,
        "PowerPoint can't narrow a chart's plot to fit its axis labels 2024 and 2026, so it cuts them off at its edge"
    );
}

#[test]
fn a_charts_plot_insets_are_an_export_warning() {
    let deck = DeckFixture::new();
    deck.chart("type: line\ndata: revenue.csv\nplot: { insets: [0, 20, 0, 0] }");
    let list: Vec<_> = Checks::export(&deck.load(), None)
        .into_iter()
        .map(|f| format!("{} {}", f.where_at, f.message))
        .collect();
    assert!(list.contains(&"chart/chart a chart's plot insets aren't exported, so PowerPoint places its plot itself".to_string()));
}

#[test]
fn export_checks_report_the_same_static_gaps_as_the_exporter() {
    let deck = DeckFixture::new();
    deck.chart("type: line\ndata: revenue.csv\nvalue_axis:\n  reverse: true\n");
    deck.write(
        "deck/slides/chart.yaml",
        "layout: content\ntitle: Gaps\nelements:\n  - id: chart\n    chart: revenue\n    frame: [40, 120, 400, 260]\n  - id: ghost\n    frame: [460, 120, 200, 40]\n    opacity: 0.5\n    text: Faded\n  - id: corner\n    shape: right_triangle\n    direction: left\n    frame: [460, 180, 100, 80]\n",
    );
    let messages: Vec<_> = Checks::export(&deck.load(), None)
        .into_iter()
        .map(|f| f.message)
        .collect();
    assert!(messages.contains(&"a reversed value axis isn't exported, so it runs bottom up in PowerPoint".to_string()));
    assert!(messages.contains(&"opacity on an element with no fill isn't exported".to_string()));
    assert!(messages.contains(&"a right triangle facing left exports facing right, as PowerPoint has no such shape and a turn moves its right angle".to_string()));
}

#[test]
fn a_decorative_element_is_left_out_of_the_geometry_checks() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Results\nelements:\n  - id: watermark\n    shape: rectangle\n    frame: [600, 300, 500, 400]\n    decorative: true\n  - id: note\n    text: Across the watermark\n    frame: [500, 350, 200, 40]\n  - id: aside\n    text: Beside the watermark\n    frame: [602, 100, 140, 30]\n",
    );
    let presentation = deck.load();
    assert!(presentation.slides.iter().all(|s| s.error.is_none()));
    assert!(Checks::geometry(&presentation, None).is_empty());
}

#[test]
fn a_grown_box_runs_off_the_slide_by_its_measured_height() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Results\nelements:\n  - id: notes\n    text: Notes\n    fit: grow\n    frame: [40, 400, 430, 40]\n",
    );
    let measurement = Measurement {
        boxes: vec![BoxMeasure::new(
            "two",
            "notes",
            "slide",
            "grow",
            9,
            vec![9],
            0.0,
            None,
            Some(180.0),
        )],
        ..Default::default()
    };
    let findings = Checks::geometry(&deck.load(), Some(&measurement));
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].where_at, "two/notes");
    assert_eq!(findings[0].message, "runs 40pt past the slide's bottom edge");
}

#[test]
fn a_widened_box_runs_off_the_slide_by_its_measured_width() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Results\nelements:\n  - id: label\n    text: A label far longer than its frame\n    fit: grow\n    wrap: false\n    frame: [600, 200, 100, 20]\n",
    );
    let mut bm = BoxMeasure::new(
        "two",
        "label",
        "slide",
        "grow",
        1,
        vec![1],
        0.0,
        None,
        Some(20.0),
    );
    bm.left = Some(600.0);
    bm.width = Some(400.0);
    let measurement = Measurement {
        boxes: vec![bm],
        ..Default::default()
    };
    let findings = Checks::geometry(&deck.load(), Some(&measurement));
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].where_at, "two/label");
    assert_eq!(findings[0].message, "runs 40pt past the slide's right edge");
}

#[test]
fn a_layout_element_off_the_slide_is_reported_once() {
    let deck = DeckFixture::new();
    deck.write("deck/slides/one.yaml", "layout: content\ntitle: Hello");
    let layout = fs::read_to_string(deck.folder.path_to("theme/layouts/content.yaml")).unwrap();
    deck.write(
        "theme/layouts/content.yaml",
        &layout.replace("frame: [860, 510, 60, 16]", "frame: [900, 510, 80, 16]"),
    );
    let findings = Checks::geometry(&deck.load(), None);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].where_at, "one/page");
    assert_eq!(
        findings[0].message,
        "runs 20pt past the slide's right edge, on 2 slides from the layout"
    );
}

#[test]
fn a_load_error_stopping_the_presentation_is_a_finding_with_its_file_line_and_topic() {
    let deck = DeckFixture::new();
    deck.write(
        "theme/styles.yaml",
        &DeckFixture::STYLES.replace("  size: 16\n", ""),
    );
    let finding = Checks::structure_error(&deck.error(), "presentation");
    assert_eq!(finding.where_at, "presentation");
    assert_eq!(
        finding.message,
        "text needs size: every default is in the theme"
    );
    assert_eq!(finding.file.as_deref(), Some("theme/styles.yaml"));
    assert_eq!(finding.topic.as_deref(), Some("styles"));
}

#[test]
fn since_a_revision_a_finding_is_new_unless_the_same_kind_was_on_the_same_element_before() {
    let overflow = Finding::new(
        "error",
        "text",
        "revenue/takeaway",
        "text runs past its frame by 2pt, at 3 lines",
    );
    let mut worse = overflow.clone();
    worse.message = "text runs past its frame by 9pt, at 4 lines".into();
    let mut elsewhere = overflow.clone();
    elsewhere.where_at = "revenue/title".into();
    let fixed_one = Finding::new(
        "warning",
        "geometry",
        "cover/logo",
        "logo sits 1pt off the grid",
    );
    let (introduced, gone) = Checks::since(&[overflow, fixed_one.clone()], &[worse, elsewhere.clone()]);
    assert_eq!(introduced, vec![elsewhere]);
    assert_eq!(gone, vec![fixed_one]);
}

#[test]
fn a_row_inside_a_box_with_unequal_gaps_is_uneven() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Results\nelements:\n  - id: owners\n    shape: rectangle\n    frame: [40, 190, 250, 130]\n  - { id: first, shape: rectangle, frame: [70, 220, 60, 20] }\n  - { id: second, shape: rectangle, frame: [140, 220, 50, 20] }\n  - { id: third, shape: rectangle, frame: [210, 220, 50, 20] }\n",
    );
    let findings = Checks::geometry(&deck.load(), None);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].where_at, "two/owners");
    assert_eq!(
        findings[0].message,
        "its row of first, second and third is uneven: gaps of 10 and 20pt"
    );
}

#[test]
fn a_row_whose_middle_item_is_off_its_box_centre_line_is_uneven() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Results\nelements:\n  - id: owners\n    shape: rectangle\n    frame: [40, 190, 250, 130]\n  - { id: core, shape: rectangle, frame: [61, 220, 84, 14] }\n  - { id: switch, shape: rectangle, frame: [161, 218, 36, 18] }\n  - { id: chirisa, shape: rectangle, frame: [213, 221, 57, 12] }\n",
    );
    let findings = Checks::geometry(&deck.load(), None);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].where_at, "two/owners");
    assert_eq!(
        findings[0].message,
        "its row of core, switch and chirisa is uneven: switch sits 14pt right of the box's centre line"
    );
}

#[test]
fn an_even_row_centred_in_its_box_with_equal_gaps_is_even() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Results\nelements:\n  - id: lenders\n    shape: rectangle\n    frame: [40, 190, 250, 130]\n  - { id: first, shape: rectangle, frame: [57, 220, 40, 20] }\n  - { id: second, shape: rectangle, frame: [109, 222, 50, 16] }\n  - { id: third, shape: rectangle, frame: [171, 220, 30, 20] }\n  - { id: fourth, shape: rectangle, frame: [213, 218, 64, 24] }\n",
    );
    assert!(Checks::geometry(&deck.load(), None).is_empty());
}

#[test]
fn a_row_of_four_whose_middle_gap_is_off_its_box_centre_line_is_uneven() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Results\nelements:\n  - id: lenders\n    shape: rectangle\n    frame: [40, 190, 250, 130]\n  - { id: first, shape: rectangle, frame: [50, 220, 40, 20] }\n  - { id: second, shape: rectangle, frame: [102, 222, 50, 16] }\n  - { id: third, shape: rectangle, frame: [164, 220, 30, 20] }\n  - { id: fourth, shape: rectangle, frame: [206, 218, 64, 24] }\n",
    );
    let findings = Checks::geometry(&deck.load(), None);
    assert_eq!(
        findings[0].message,
        "its row of first, second, third and fourth is uneven: the gap between second and third sits 7pt left of the box's centre line"
    );
}

#[test]
fn rows_outside_a_box_pairs_and_text_with_nothing_drawn_around_it_are_not_rows() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Results\nelements:\n  - { id: loose_1, shape: rectangle, frame: [60, 120, 60, 20] }\n  - { id: loose_2, shape: rectangle, frame: [130, 120, 50, 20] }\n  - { id: loose_3, shape: rectangle, frame: [200, 120, 50, 20] }\n  - id: pair\n    shape: rectangle\n    frame: [40, 190, 250, 130]\n  - { id: left, shape: rectangle, frame: [70, 220, 60, 20] }\n  - { id: right, shape: rectangle, frame: [140, 220, 50, 20] }\n  - id: card\n    shape: rectangle\n    frame: [400, 190, 250, 130]\n  - { id: label_1, text: One, frame: [420, 220, 60, 20] }\n  - { id: label_2, text: Two, frame: [490, 220, 50, 20] }\n  - { id: label_3, text: Three, frame: [560, 220, 50, 20] }\n",
    );
    assert!(Checks::geometry(&deck.load(), None).is_empty());
}

#[test]
fn internal_dividers_with_both_ends_on_a_box_border_do_not_run_through_it() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Matrix\nelements:\n  - id: frame_box\n    shape: rectangle\n    frame: [100, 120, 400, 260]\n  - id: mid_v\n    line: { from: [300, 120], to: [300, 380] }\n  - id: mid_h\n    line: { from: [100, 250], to: [500, 250] }\n",
    );
    let findings: Vec<_> = Checks::geometry(&deck.load(), None)
        .into_iter()
        .filter(|f| f.message.starts_with("runs through"))
        .collect();
    assert!(findings.is_empty());
}

#[test]
fn a_line_spanning_border_to_border_across_a_text_shape_still_runs_through_it() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Text shape\nelements:\n  - id: card\n    shape: rectangle\n    frame: [100, 120, 200, 100]\n    text: Summary\n  - id: slash\n    line: { from: [100, 170], to: [300, 170] }\n",
    );
    let findings: Vec<_> = Checks::geometry(&deck.load(), None)
        .into_iter()
        .filter(|f| f.message.starts_with("runs through"))
        .collect();
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].where_at, "two/slash");
    assert_eq!(findings[0].message, "runs through card");
}

#[test]
fn cards_holding_only_bare_text_are_not_backdrops_for_crossings_or_straddling_overlaps() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: KPI tiles\nelements:\n  - id: tile_a\n    shape: rectangle\n    frame: [40, 120, 180, 100]\n  - id: label_a\n    text: Revenue\n    frame: [56, 132, 120, 20]\n  - id: tile_b\n    shape: rectangle\n    frame: [236, 120, 180, 100]\n  - id: label_b\n    text: Margin\n    frame: [252, 132, 120, 20]\n  - id: badge\n    shape: rectangle\n    frame: [180, 165, 100, 40]\n    text: New\n  - id: wire\n    line: { from: [48, 90], to: [48, 250] }\n",
    );
    let findings: Vec<_> = Checks::geometry(&deck.load(), None)
        .into_iter()
        .filter(|f| f.message.starts_with("overlaps") || f.message.starts_with("runs through"))
        .map(|f| format!("{} {}", f.where_at, f.message))
        .collect();
    assert_eq!(
        findings,
        vec![
            "two/badge overlaps tile_a by 40 × 40pt",
            "two/badge overlaps tile_b by 44 × 40pt",
            "two/wire runs through tile_a",
        ]
    );
}

#[test]
fn connectors_crossing_backdrop_lanes_are_not_flagged_while_foreground_crossings_still_are() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Swimlanes\nelements:\n  - id: lane_top\n    shape: rectangle\n    frame: [40, 120, 800, 70]\n  - id: lane_mid\n    shape: rectangle\n    frame: [40, 196, 800, 70]\n  - id: lane_bot\n    shape: rectangle\n    frame: [40, 272, 800, 70]\n  - id: step_top\n    shape: rectangle\n    frame: [120, 130, 80, 50]\n    text: Start\n  - id: step_mid\n    shape: rectangle\n    frame: [280, 206, 80, 50]\n    text: Middle\n  - id: step_bot\n    shape: rectangle\n    frame: [120, 282, 80, 50]\n    text: End\n  - id: clear_link\n    line: { from: [160, 180], to: [160, 282] }\n  - id: blocked_link\n    line: { from: [320, 155], to: [320, 310] }\n",
    );
    let findings: Vec<_> = Checks::geometry(&deck.load(), None)
        .into_iter()
        .filter(|f| f.message.starts_with("runs through"))
        .collect();
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].where_at, "two/blocked_link");
    assert_eq!(findings[0].message, "runs through step_mid");
}

#[test]
fn a_card_straddling_adjacent_backdrop_lanes_is_not_an_overlap_while_overhangs_and_foreground_overlaps_still_are() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Swimlanes\nelements:\n  - id: lane_a\n    shape: rectangle\n    frame: [40, 120, 800, 70]\n  - id: lane_b\n    shape: rectangle\n    frame: [40, 196, 800, 70]\n  - id: card_a\n    shape: rectangle\n    frame: [100, 130, 80, 50]\n    text: Step A\n  - id: card_b\n    shape: rectangle\n    frame: [100, 206, 80, 50]\n    text: Step B\n  - id: shared\n    shape: rectangle\n    frame: [240, 130, 80, 126]\n    text: Shared\n  - id: overhang\n    shape: rectangle\n    frame: [780, 130, 80, 50]\n    text: Overhang\n  - id: collide\n    shape: rectangle\n    frame: [160, 140, 60, 30]\n    text: Collide\n",
    );
    let list: Vec<_> = Checks::geometry(&deck.load(), None)
        .into_iter()
        .filter(|f| f.message.starts_with("overlaps"))
        .map(|f| format!("{} {}", f.where_at, f.message))
        .collect();
    assert_eq!(
        list,
        vec![
            "two/overhang overlaps lane_a by 60 × 50pt",
            "two/collide overlaps card_a by 20 × 30pt",
        ]
    );
}

#[test]
fn a_card_clipping_separated_backdrop_panels_is_still_flagged_as_overlapping() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Separated panels\nelements:\n  - id: panel_a\n    shape: rectangle\n    frame: [40, 120, 240, 110]\n  - id: panel_b\n    shape: rectangle\n    frame: [360, 270, 240, 110]\n  - id: card_a\n    shape: rectangle\n    frame: [60, 140, 80, 40]\n    text: Alpha\n  - id: card_b\n    shape: rectangle\n    frame: [500, 320, 80, 40]\n    text: Beta\n  - id: bridge\n    shape: rectangle\n    frame: [220, 200, 180, 100]\n    text: Bridge\n",
    );
    let list: Vec<_> = Checks::geometry(&deck.load(), None)
        .into_iter()
        .filter(|f| f.message.starts_with("overlaps"))
        .map(|f| format!("{} {}", f.where_at, f.message))
        .collect();
    assert_eq!(
        list,
        vec![
            "two/bridge overlaps panel_a by 60 × 30pt",
            "two/bridge overlaps panel_b by 40 × 30pt",
        ]
    );
}

#[test]
fn column_aligned_rows_inside_a_swimlane_are_not_uneven() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Swimlanes\nelements:\n  - id: phase_1\n    shape: rectangle\n    frame: [100, 90, 80, 24]\n    text: One\n  - id: phase_2\n    shape: rectangle\n    frame: [260, 90, 80, 24]\n    text: Two\n  - id: phase_3\n    shape: rectangle\n    frame: [580, 90, 80, 24]\n    text: Three\n  - id: lane\n    shape: rectangle\n    frame: [40, 130, 800, 80]\n  - id: step_1\n    shape: rectangle\n    frame: [100, 145, 80, 50]\n    text: First\n  - id: step_2\n    shape: rectangle\n    frame: [260, 145, 80, 50]\n    text: Second\n  - id: step_3\n    shape: rectangle\n    frame: [580, 145, 80, 50]\n    text: Third\n",
    );
    let uneven: Vec<_> = Checks::geometry(&deck.load(), None)
        .into_iter()
        .filter(|f| f.message.contains("uneven"))
        .collect();
    assert!(uneven.is_empty());
}

#[test]
fn one_wide_external_header_matching_two_cards_does_not_exempt_an_uneven_row() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Wide header\nelements:\n  - id: banner\n    shape: rectangle\n    frame: [100, 90, 400, 24]\n    text: Banner\n  - id: lane\n    shape: rectangle\n    frame: [40, 130, 800, 80]\n  - id: step_1\n    shape: rectangle\n    frame: [100, 145, 80, 50]\n    text: First\n  - id: step_2\n    shape: rectangle\n    frame: [260, 145, 80, 50]\n    text: Second\n  - id: step_3\n    shape: rectangle\n    frame: [580, 145, 80, 50]\n    text: Third\n",
    );
    let uneven: Vec<_> = Checks::geometry(&deck.load(), None)
        .into_iter()
        .filter(|f| f.message.contains("uneven"))
        .collect();
    assert_eq!(uneven.len(), 1);
    assert_eq!(uneven[0].where_at, "two/lane");
}

#[test]
fn an_evenly_spaced_row_left_aligned_or_beside_its_box_text_is_not_off_centre() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Left-aligned groups\nelements:\n  - id: inset_box\n    shape: rectangle\n    insets: [12, 6, 12, 6]\n    frame: [40, 120, 260, 80]\n  - { id: inset_1, shape: rectangle, frame: [52, 150, 20, 20] }\n  - { id: inset_2, shape: rectangle, frame: [78, 150, 20, 20] }\n  - { id: inset_3, shape: rectangle, frame: [104, 150, 20, 20] }\n  - id: heading_box\n    shape: rectangle\n    frame: [340, 120, 260, 80]\n  - { id: heading, text: Channels, align: left, frame: [360, 130, 180, 18] }\n  - { id: head_1, shape: rectangle, frame: [360, 156, 20, 20] }\n  - { id: head_2, shape: rectangle, frame: [386, 156, 20, 20] }\n  - { id: head_3, shape: rectangle, frame: [412, 156, 20, 20] }\n  - id: inline_box\n    shape: rectangle\n    frame: [40, 240, 268, 42]\n    text: \"      WhatsApp, Slack or Chat\"\n  - { id: inline_1, shape: rectangle, frame: [60, 246, 14, 14] }\n  - { id: inline_2, shape: rectangle, frame: [78, 246, 14, 14] }\n  - { id: inline_3, shape: rectangle, frame: [96, 246, 14, 14] }\n",
    );
    let mut bm = BoxMeasure::new(
        "two",
        "inline_box",
        "slide",
        "none",
        1,
        vec![1],
        0.0,
        None,
        None,
    );
    bm.ink = Some(vec![vec![60.0, 246.0, 220.0, 14.0]]);
    let measurement = Measurement {
        boxes: vec![bm],
        ..Default::default()
    };
    let uneven: Vec<_> = Checks::geometry(&deck.load(), Some(&measurement))
        .into_iter()
        .filter(|f| f.message.contains("uneven"))
        .collect();
    assert!(uneven.is_empty());
}

#[test]
fn export_gaps_ignore_hidden_waterfall_point_labels_and_catch_bold_override() {
    let deck = DeckFixture::new();
    deck.write("deck/charts/bridge.csv", "bridge,Start,Gain,End\nValue,100,20,120\n");
    deck.write(
        "deck/charts/bridge.yaml",
        "type: waterfall\ndata: bridge.csv\ntotals: [Start, End]\ndata_labels:\n  show: value\n  color: dark1\n  bold: true\nseries:\n  Value:\n    points:\n      Gain:\n        data_labels:\n          show: none\n",
    );
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Bridge\nelements:\n  - id: bridge\n    chart: bridge\n    frame: [40, 120, 600, 320]\n",
    );

    let hidden_deck = deck.load();
    assert!(hidden_deck.slides.iter().all(|s| s.error.is_none()));
    let hidden = Checks::export(&hidden_deck, None);

    deck.write(
        "deck/charts/bridge.yaml",
        "type: waterfall\ndata: bridge.csv\ntotals: [Start, End]\ndata_labels:\n  show: value\n  color: dark1\n  bold: true\nseries:\n  Value:\n    points:\n      Gain:\n        data_labels:\n          bold: false\n",
    );
    let overridden_deck = deck.load();
    assert!(overridden_deck.slides.iter().all(|s| s.error.is_none()));
    let overridden = Checks::export(&overridden_deck, None);

    assert!(!hidden.iter().any(|f| f.message.contains("waterfall")));
    assert!(overridden
        .iter()
        .any(|f| f.message == ExportGaps::WATERFALL_POINT_LABEL));
}

#[test]
fn geometry_on_a_slide_of_hundreds_of_boxes_takes_moments() {
    let deck = DeckFixture::new();
    let mut boxes = String::from("layout: content\nelements:\n");
    for index in 0..400 {
        let x = (index % 20) as f64 * 45.0 + 3.3;
        let y = (index / 20) as f64 * 25.0 + 1.7;
        boxes.push_str(&format!(
            "  - {{ id: b{index}, shape: rectangle, frame: [{x}, {y}, 40, 20] }}\n"
        ));
    }
    deck.write("deck/slides/two.yaml", &boxes);
    let presentation = deck.load();
    let start = Instant::now();
    Checks::geometry(&presentation, None);
    assert!(start.elapsed().as_secs() < 15);
}

#[test]
fn unreferenced_slides_charts_tables_and_csvs_are_warnings() {
    let deck = DeckFixture::new();
    deck.write("deck/slides/leftover.yaml", "layout: content\ntitle: Cut\n");
    deck.write("deck/slides/pick-a.yaml", "layout: content\ntitle: A\n");
    deck.write("deck/slides/pick-b.yaml", "layout: content\ntitle: B\n");
    deck.write(
        "deck/picks.yaml",
        "- id: p1\n  by: Agent\n  date: 2026-12-02 10:00\n  rev: 3f9a1c2\n  variants:\n    - slide: pick-a\n      intent: Option A\n    - slide: pick-b\n      intent: Option B\n",
    );
    deck.write("deck/charts/used.csv", "a,b\nx,1\n");
    deck.write("deck/charts/used.yaml", "type: clustered_column\ndata: used.csv\n");
    deck.write("deck/charts/old.csv", "a,b\nx,1\n");
    deck.write("deck/charts/old.yaml", "type: clustered_column\ndata: old.csv\n");
    deck.write("deck/tables/used.csv", "a,b\nx,1\n");
    deck.write("deck/tables/used.yaml", "data: used.csv\n");
    deck.write("deck/tables/old.csv", "a,b\nx,1\n");
    deck.write("deck/tables/old.yaml", "data: old.csv\n");
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Used\nelements:\n  - id: chart\n    chart: used\n    frame: [40, 120, 400, 300]\n  - id: table\n    table: used\n    frame: [480, 120, 400, 300]\n",
    );

    let findings: Vec<_> = Checks::structure(&deck.load())
        .into_iter()
        .map(|f| (f.level, f.where_at))
        .collect();
    assert_eq!(
        findings,
        vec![
            ("warning".into(), "slides/leftover.yaml".into()),
            ("warning".into(), "charts/old.yaml".into()),
            ("warning".into(), "tables/old.yaml".into()),
            ("warning".into(), "charts/old.csv".into()),
            ("warning".into(), "tables/old.csv".into()),
        ]
    );
}

#[test]
fn unreferenced_charts_and_tables_wait_when_a_slide_fails_to_load() {
    let deck = DeckFixture::new();
    deck.write("deck/slides/leftover.yaml", "layout: content\ntitle: Cut\n");
    deck.write("deck/charts/used.csv", "a,b\nx,1\n");
    deck.write("deck/charts/used.yaml", "type: clustered_column\ndata: used.csv\n");
    deck.write("deck/slides/two.yaml", "layout: nonexistent\n");

    let findings = Checks::structure(&deck.load());
    assert!(findings.iter().any(|f| f.level == "error" && f.where_at == "two"));
    assert!(findings
        .iter()
        .any(|f| f.level == "warning" && f.where_at == "slides/leftover.yaml"));
    assert!(!findings.iter().any(|f| f.where_at.starts_with("charts/")));
}

#[test]
fn plain_preserves_nine_decimals_above_one_million() {
    assert_eq!(pintura_cli::checks::plain(1500000.25), "1500000.25");
    assert_eq!(
        pintura_cli::checks::plain(1500000.1234567895),
        "1500000.123456789"
    );
    assert_eq!(
        pintura_cli::checks::plain(1500000.1234567896),
        "1500000.12345679"
    );
    assert_eq!(pintura_cli::checks::plain(1500000.9999999999), "1500001");
    assert_eq!(pintura_cli::checks::plain(-1500000.25), "-1500000.25");
    assert_eq!(pintura_cli::checks::plain(-0.0000000001), "0");
}

#[test]
fn sizes_tie_keeps_first_seen_size_as_usual() {
    let deck = DeckFixture::new();
    for (id, size) in [
        ("a", 16),
        ("b", 16),
        ("c", 18),
        ("d", 18),
        ("e", 14),
    ] {
        deck.write(
            &format!("deck/slides/{id}.yaml"),
            &format!(
                "layout: content\ntitle: T\nelements:\n  - id: body\n    text: Hello\n    size: {size}\n    frame: [40, 100, 200, 40]\n"
            ),
        );
    }
    deck.write(
        "deck/presentation.yaml",
        "name: Test deck\ntheme: ../theme\nslides: [a, b, c, d, e]\n",
    );
    let findings = Checks::consistency(&deck.load());
    assert!(
        findings.iter().any(|f| f.where_at == "e/body"
            && f.message == "body text at 14pt, where 2 other slides have it at 16pt"),
        "expected first-seen 16pt on tie, got: {findings:?}"
    );
}
