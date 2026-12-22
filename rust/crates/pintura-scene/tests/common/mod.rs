#![allow(dead_code)]

use indexmap::IndexMap;
use pintura_model::{
    Area, ChartProperties, Color, Element, Field, Frame, Layout, Level, Markup, MarkupContext,
    NumberFormat, Origin, Placeholder, Presentation, Run, Section, Shadow, Slide, Stroke,
    StyleSheet, TableFormatting, TableStyle, TextProperties, Theme,
};
use pintura_scene::{SceneBuilder, SceneItem};

pub fn orig(file: &str, line: usize, col: usize, path: &str) -> Origin {
    Origin::with_path(file, line, col, path)
}

pub fn orig_src(file: &str, line: usize, col: usize, path: &str, source: &str) -> Origin {
    let mut o = Origin::with_path(file, line, col, path);
    o.source = Some(source.to_string());
    o
}

pub fn default_deck() -> Presentation {
    let mut colors = IndexMap::new();
    let palette = [
        ("dark1", "#000000"),
        ("light1", "#FFFFFF"),
        ("dark2", "#44546A"),
        ("light2", "#E7E6E6"),
        ("accent1", "#4472C4"),
        ("accent2", "#ED7D31"),
        ("accent3", "#A5A5A5"),
        ("accent4", "#FFC000"),
        ("accent5", "#5B9BD5"),
        ("accent6", "#70AD47"),
        ("hyperlink", "#0563C1"),
        ("followed_hyperlink", "#954F72"),
    ];
    let mut theme_origins = IndexMap::new();
    for (i, (k, v)) in palette.iter().enumerate() {
        colors.insert((*k).to_string(), (*v).to_string());
        theme_origins.insert(
            format!("colors.{k}"),
            orig("theme/theme.yaml", 4 + i, 3, &format!("colors.{k}")),
        );
    }

    let mut named_colors = IndexMap::new();
    named_colors.insert(
        "muted".to_string(),
        Color {
            theme: Some("dark1".to_string()),
            lighter: Some(50),
            ..Default::default()
        },
    );

    let mut fonts = IndexMap::new();
    fonts.insert("heading".to_string(), "Georgia".to_string());
    fonts.insert("body".to_string(), "Arial".to_string());

    let mut styles = StyleSheet::default();
    let mut text_origins = IndexMap::new();
    text_origins.insert("font".to_string(), orig("theme/styles.yaml", 2, 3, "text.font"));
    text_origins.insert("size".to_string(), orig("theme/styles.yaml", 3, 3, "text.size"));
    text_origins.insert("color".to_string(), orig("theme/styles.yaml", 4, 3, "text.color"));
    text_origins.insert("align".to_string(), orig("theme/styles.yaml", 5, 3, "text.align"));
    text_origins.insert("valign".to_string(), orig("theme/styles.yaml", 6, 3, "text.valign"));
    text_origins.insert("insets".to_string(), orig("theme/styles.yaml", 7, 3, "text.insets"));
    styles.text = TextProperties {
        font: Some("body".to_string()),
        size: Some(16.0),
        color: Some(Color::theme("dark1")),
        align: Some("left".to_string()),
        valign: Some("top".to_string()),
        insets: Some(vec![7.2, 3.6, 7.2, 3.6]),
        origins: text_origins,
        ..Default::default()
    };

    let mut level1_origins = IndexMap::new();
    level1_origins.insert(
        "bullet".to_string(),
        orig("theme/styles.yaml", 9, 10, "text.levels.1.bullet"),
    );
    level1_origins.insert(
        "indent".to_string(),
        orig("theme/styles.yaml", 9, 23, "text.levels.1.indent"),
    );
    let mut level1_prop_origins = IndexMap::new();
    level1_prop_origins.insert(
        "space_before".to_string(),
        orig("theme/styles.yaml", 9, 35, "text.levels.1.space_before"),
    );
    styles.levels.insert(
        1,
        Level {
            bullet: Some("•".to_string()),
            indent: Some(18.0),
            properties: TextProperties {
                space_before: Some(6.0),
                origins: level1_prop_origins,
                ..Default::default()
            },
            origins: level1_origins,
            ..Default::default()
        },
    );

    let mut level2_origins = IndexMap::new();
    level2_origins.insert(
        "bullet".to_string(),
        orig("theme/styles.yaml", 10, 10, "text.levels.2.bullet"),
    );
    level2_origins.insert(
        "indent".to_string(),
        orig("theme/styles.yaml", 10, 33, "text.levels.2.indent"),
    );
    let mut level2_prop_origins = IndexMap::new();
    level2_prop_origins.insert(
        "size".to_string(),
        orig("theme/styles.yaml", 10, 23, "text.levels.2.size"),
    );
    styles.levels.insert(
        2,
        Level {
            bullet: Some("–".to_string()),
            indent: Some(36.0),
            properties: TextProperties {
                size: Some(14.0),
                origins: level2_prop_origins,
                ..Default::default()
            },
            origins: level2_origins,
            ..Default::default()
        },
    );

    let mut shape_text_origins = IndexMap::new();
    shape_text_origins.insert(
        "align".to_string(),
        orig("theme/styles.yaml", 12, 15, "shape_text.align"),
    );
    shape_text_origins.insert(
        "valign".to_string(),
        orig("theme/styles.yaml", 12, 30, "shape_text.valign"),
    );
    styles.shape_text = TextProperties {
        align: Some("center".to_string()),
        valign: Some("middle".to_string()),
        origins: shape_text_origins,
        ..Default::default()
    };

    styles.picture_fit = Some("contain".to_string());
    styles.origins.insert(
        "picture.fit".to_string(),
        orig("theme/styles.yaml", 14, 12, "picture.fit"),
    );

    styles.shape_fill = Some(Color::theme("light2"));
    styles.origins.insert(
        "shape.fill".to_string(),
        orig("theme/styles.yaml", 16, 10, "shape.fill"),
    );

    let mut shape_stroke_origins = IndexMap::new();
    shape_stroke_origins.insert(
        "color".to_string(),
        orig("theme/styles.yaml", 16, 33, "shape.stroke.color"),
    );
    shape_stroke_origins.insert(
        "width".to_string(),
        orig("theme/styles.yaml", 16, 47, "shape.stroke.width"),
    );
    styles.shape_stroke = Some(Stroke {
        color: Some(Color::theme("dark1")),
        width: Some(1.0),
        origins: shape_stroke_origins,
        ..Default::default()
    });

    let mut line_stroke_origins = IndexMap::new();
    line_stroke_origins.insert(
        "color".to_string(),
        orig("theme/styles.yaml", 18, 17, "line.stroke.color"),
    );
    line_stroke_origins.insert(
        "width".to_string(),
        orig("theme/styles.yaml", 18, 31, "line.stroke.width"),
    );
    styles.line_stroke = Some(Stroke {
        color: Some(Color::theme("dark1")),
        width: Some(1.0),
        origins: line_stroke_origins,
        ..Default::default()
    });

    // Named styles (lines 21-26 in DeckFixture.Styles)
    styles.styles.insert(
        "title".to_string(),
        TextProperties {
            font: Some("heading".to_string()),
            size: Some(28.0),
            origins: IndexMap::from([
                ("font".to_string(), orig("theme/styles.yaml", 21, 12, "styles.title.font")),
                ("size".to_string(), orig("theme/styles.yaml", 21, 27, "styles.title.size")),
            ]),
            ..Default::default()
        },
    );
    styles.styles.insert(
        "caption".to_string(),
        TextProperties {
            size: Some(11.0),
            color: Some(Color::named("muted")),
            origins: IndexMap::from([
                ("size".to_string(), orig("theme/styles.yaml", 22, 14, "styles.caption.size")),
                ("color".to_string(), orig("theme/styles.yaml", 22, 24, "styles.caption.color")),
            ]),
            ..Default::default()
        },
    );
    styles.styles.insert(
        "lead".to_string(),
        TextProperties {
            size: Some(18.0),
            bold: Some(true),
            origins: IndexMap::from([
                ("size".to_string(), orig("theme/styles.yaml", 23, 11, "styles.lead.size")),
                ("bold".to_string(), orig("theme/styles.yaml", 23, 21, "styles.lead.bold")),
            ]),
            ..Default::default()
        },
    );
    styles.styles.insert(
        "callout".to_string(),
        TextProperties {
            size: Some(20.0),
            color: Some(Color::theme("accent1")),
            origins: IndexMap::from([
                ("size".to_string(), orig("theme/styles.yaml", 24, 14, "styles.callout.size")),
                ("color".to_string(), orig("theme/styles.yaml", 24, 24, "styles.callout.color")),
            ]),
            ..Default::default()
        },
    );
    styles.styles.insert(
        "emphasis".to_string(),
        TextProperties {
            bold: Some(true),
            color: Some(Color::theme("accent1")),
            origins: IndexMap::from([
                ("bold".to_string(), orig("theme/styles.yaml", 25, 15, "styles.emphasis.bold")),
                ("color".to_string(), orig("theme/styles.yaml", 25, 27, "styles.emphasis.color")),
            ]),
            ..Default::default()
        },
    );
    styles.styles.insert(
        "negative".to_string(),
        TextProperties {
            color: Some(Color::hex("#C00000")),
            origins: IndexMap::from([(
                "color".to_string(),
                orig("theme/styles.yaml", 26, 15, "styles.negative.color"),
            )]),
            ..Default::default()
        },
    );

    // Chart base & minimal style
    styles.chart = ChartProperties {
        series_colors: Some(vec![
            Color::theme("accent1"),
            Color::theme("accent2"),
            Color::theme("accent3"),
        ]),
        legend: Some("bottom".to_string()),
        origins: IndexMap::from([
            ("series_colors".to_string(), orig("theme/styles.yaml", 29, 3, "chart.series_colors")),
            ("text.size".to_string(), orig("theme/styles.yaml", 30, 10, "chart.text.size")),
            ("text.color".to_string(), orig("theme/styles.yaml", 30, 20, "chart.text.color")),
            ("value_axis.gridlines".to_string(), orig("theme/styles.yaml", 31, 16, "chart.value_axis.gridlines")),
            ("legend".to_string(), orig("theme/styles.yaml", 32, 3, "chart.legend")),
        ]),
        ..Default::default()
    };
    styles.chart.text.size = Some(11.0);
    styles.chart.text.color = Some(Color::theme("dark1"));
    styles.chart.value_axis.gridlines = Some(true);

    let mut minimal_chart = ChartProperties {
        origins: IndexMap::from([
            (
                "value_axis.visible".to_string(),
                orig("theme/styles.yaml", 36, 17, "charts.minimal.value_axis.visible"),
            ),
            (
                "data_labels.show".to_string(),
                orig("theme/styles.yaml", 37, 18, "charts.minimal.data_labels.show"),
            ),
            (
                "data_labels.position".to_string(),
                orig("theme/styles.yaml", 37, 31, "charts.minimal.data_labels.position"),
            ),
        ]),
        ..Default::default()
    };
    minimal_chart.value_axis.visible = Some(false);
    minimal_chart.data_labels.show = Some("value".to_string());
    minimal_chart.data_labels.position = Some("center".to_string());
    styles.charts.insert("minimal".to_string(), minimal_chart);

    styles.formats.insert(
        "billions".to_string(),
        NumberFormat {
            scale: Some(0.001),
            decimals: Some(1),
            prefix: Some("$".to_string()),
            suffix: Some("B".to_string()),
            negative: Some("parentheses".to_string()),
            negative_style: Some("negative".to_string()),
            ..Default::default()
        },
    );
    styles.formats.insert(
        "dollars".to_string(),
        NumberFormat {
            negative: Some("parentheses".to_string()),
            negative_style: Some("negative".to_string()),
            ..Default::default()
        },
    );
    styles.formats.insert(
        "long_date".to_string(),
        NumberFormat {
            date: Some("MMMM D, YYYY".to_string()),
            ..Default::default()
        },
    );

    let mut plain_rows = IndexMap::new();
    plain_rows.insert(
        "header".to_string(),
        TableFormatting {
            fill: Some(Color::theme("light2")),
            border_bottom: Some(Stroke {
                color: Some(Color::theme("dark1")),
                width: Some(1.0),
                origins: IndexMap::from([
                    ("color".to_string(), orig("theme/styles.yaml", 46, 48, "tables.plain.header.border_bottom.color")),
                    ("width".to_string(), orig("theme/styles.yaml", 46, 62, "tables.plain.header.border_bottom.width")),
                ]),
                ..Default::default()
            }),
            properties: TextProperties {
                bold: Some(true),
                origins: IndexMap::from([(
                    "bold".to_string(),
                    orig("theme/styles.yaml", 46, 15, "tables.plain.header.bold"),
                )]),
                ..Default::default()
            },
            origin: orig("theme/styles.yaml", 46, 5, "tables.plain.header"),
            origins: IndexMap::from([(
                "fill".to_string(),
                orig("theme/styles.yaml", 46, 27, "tables.plain.header.fill"),
            )]),
            ..Default::default()
        },
    );
    plain_rows.insert(
        "total".to_string(),
        TableFormatting {
            border_top: Some(Stroke {
                color: Some(Color::theme("dark1")),
                width: Some(1.0),
                origins: IndexMap::from([
                    ("color".to_string(), orig("theme/styles.yaml", 47, 38, "tables.plain.total.border_top.color")),
                    ("width".to_string(), orig("theme/styles.yaml", 47, 52, "tables.plain.total.border_top.width")),
                ]),
                ..Default::default()
            }),
            border_bottom: Some(Stroke {
                color: Some(Color::theme("dark1")),
                width: Some(2.0),
                origins: IndexMap::from([
                    ("color".to_string(), orig("theme/styles.yaml", 47, 78, "tables.plain.total.border_bottom.color")),
                    ("width".to_string(), orig("theme/styles.yaml", 47, 92, "tables.plain.total.border_bottom.width")),
                ]),
                ..Default::default()
            }),
            properties: TextProperties {
                bold: Some(true),
                origins: IndexMap::from([(
                    "bold".to_string(),
                    orig("theme/styles.yaml", 47, 14, "tables.plain.total.bold"),
                )]),
                ..Default::default()
            },
            origin: orig("theme/styles.yaml", 47, 5, "tables.plain.total"),
            ..Default::default()
        },
    );
    styles.tables.insert(
        "plain".to_string(),
        TableStyle {
            rows: plain_rows,
            banded: Some(Color {
                theme: Some("light2".to_string()),
                lighter: Some(50),
                ..Default::default()
            }),
            indent: Some(12.0),
            origins: IndexMap::from([
                ("banded".to_string(), orig("theme/styles.yaml", 48, 5, "tables.plain.banded")),
                ("indent".to_string(), orig("theme/styles.yaml", 49, 5, "tables.plain.indent")),
            ]),
        },
    );

    let mut theme_areas = IndexMap::new();
    theme_areas.insert(
        "content".to_string(),
        Area {
            rect: vec![40.0, 100.0, 880.0, 380.0],
            origin: orig_src("theme/theme.yaml", 25, 12, "areas.content", "[40, 100, 880, 380]"),
        },
    );
    theme_areas.insert(
        "left".to_string(),
        Area {
            rect: vec![40.0, 100.0, 430.0, 380.0],
            origin: orig_src("theme/theme.yaml", 26, 9, "areas.left", "[40, 100, 430, 380]"),
        },
    );

    let theme_title = Placeholder {
        frame: Some(Frame {
            rect: vec![40.0, 24.0, 880.0, 56.0],
            area: None,
        }),
        style: Some("title".to_string()),
        origin: orig("theme/theme.yaml", 22, 8, "title"),
        origins: IndexMap::from([
            (
                "frame".to_string(),
                orig_src("theme/theme.yaml", 22, 17, "title.frame", "[40, 24, 880, 56]"),
            ),
            ("style".to_string(), orig("theme/theme.yaml", 22, 43, "title.style")),
        ]),
        ..Default::default()
    };

    let page_elem = Element {
        id: "page".to_string(),
        kind: "text".to_string(),
        frame: Some(Frame {
            rect: vec![860.0, 510.0, 60.0, 16.0],
            area: None,
        }),
        style: Some("caption".to_string()),
        text: Some(vec![pintura_model::Paragraph {
            runs: vec![Run {
                field: Some("slide".to_string()),
                origin: orig("theme/layouts/content.yaml", 4, 13, "elements.page.text"),
                ..Default::default()
            }],
            origin: orig("theme/layouts/content.yaml", 4, 13, "elements.page.text"),
            ..Default::default()
        }]),
        origin: orig("theme/layouts/content.yaml", 3, 5, "elements.page"),
        origins: IndexMap::from([
            (
                "frame".to_string(),
                orig_src("theme/layouts/content.yaml", 6, 14, "elements.page.frame", "[860, 510, 60, 16]"),
            ),
            ("style".to_string(), orig("theme/layouts/content.yaml", 5, 14, "elements.page.style")),
            ("text".to_string(), orig("theme/layouts/content.yaml", 4, 13, "elements.page.text")),
        ]),
        ..Default::default()
    };

    let content_layout = Layout {
        id: "content".to_string(),
        name: "Content".to_string(),
        elements: vec![page_elem],
        ..Default::default()
    };

    let cover_title = Placeholder {
        frame: Some(Frame {
            rect: vec![60.0, 190.0, 840.0, 90.0],
            area: None,
        }),
        properties: TextProperties {
            color: Some(Color::theme("light1")),
            origins: IndexMap::from([(
                "color".to_string(),
                orig("theme/layouts/cover.yaml", 2, 39, "title.color"),
            )]),
            ..Default::default()
        },
        origin: orig("theme/layouts/cover.yaml", 2, 8, "title"),
        origins: IndexMap::from([(
            "frame".to_string(),
            orig_src("theme/layouts/cover.yaml", 2, 17, "title.frame", "[60, 190, 840, 90]"),
        )]),
        ..Default::default()
    };

    let mut cover_placeholders = IndexMap::new();
    cover_placeholders.insert(
        "subtitle".to_string(),
        Placeholder {
            frame: Some(Frame {
                rect: vec![60.0, 290.0, 840.0, 40.0],
                area: None,
            }),
            style: Some("caption".to_string()),
            origin: orig("theme/layouts/cover.yaml", 4, 13, "placeholders.subtitle"),
            origins: IndexMap::from([
                (
                    "frame".to_string(),
                    orig_src(
                        "theme/layouts/cover.yaml",
                        4,
                        22,
                        "placeholders.subtitle.frame",
                        "[60, 290, 840, 40]",
                    ),
                ),
                (
                    "style".to_string(),
                    orig("theme/layouts/cover.yaml", 4, 48, "placeholders.subtitle.style"),
                ),
            ]),
            ..Default::default()
        },
    );

    let mut cover_areas = IndexMap::new();
    cover_areas.insert(
        "left".to_string(),
        Area {
            rect: vec![60.0, 340.0, 400.0, 100.0],
            origin: orig_src("theme/layouts/cover.yaml", 6, 9, "areas.left", "[60, 340, 400, 100]"),
        },
    );

    let cover_layout = Layout {
        id: "cover".to_string(),
        name: "Cover".to_string(),
        title: Some(cover_title),
        placeholders: cover_placeholders,
        areas: cover_areas,
        ..Default::default()
    };

    let mut layouts = IndexMap::new();
    layouts.insert("content".to_string(), content_layout);
    layouts.insert("cover".to_string(), cover_layout);

    let theme = Theme {
        name: "Test".to_string(),
        colors,
        named_colors,
        fonts,
        background: Color::theme("light1"),
        title: Some(theme_title),
        areas: theme_areas,
        styles,
        layouts,
        display: "theme".to_string(),
        ..Default::default()
    };

    let mut fields = IndexMap::new();
    fields.insert(
        "footer".to_string(),
        Field {
            value: "Confidential".to_string(),
            origin: orig_src(
                "deck/presentation.yaml",
                4,
                11,
                "fields.footer",
                "Confidential",
            ),
        },
    );

    let sections = vec![
        Section {
            name: None,
            origin: None,
            slides: vec!["one".to_string()],
        },
        Section {
            name: Some("Results".to_string()),
            origin: Some(orig_src(
                "deck/presentation.yaml",
                7,
                14,
                "slides[2].section",
                "Results",
            )),
            slides: vec!["two".to_string()],
        },
    ];

    let slide_one = Slide {
        id: "one".to_string(),
        number: 1,
        section: None,
        layout: "cover".to_string(),
        title: Some(Placeholder {
            text: Some(vec![Run {
                text: "Hello".to_string(),
                origin: orig_src("deck/slides/one.yaml", 2, 8, "title", "Hello"),
                ..Default::default()
            }]),
            origin: orig_src("deck/slides/one.yaml", 2, 8, "title", "Hello"),
            ..Default::default()
        }),
        placeholders: IndexMap::from([(
            "subtitle".to_string(),
            Placeholder {
                text: Some(vec![Run {
                    field: Some("footer".to_string()),
                    origin: orig_src(
                        "deck/slides/one.yaml",
                        4,
                        13,
                        "placeholders.subtitle",
                        "${footer}",
                    ),
                    ..Default::default()
                }]),
                origin: orig_src(
                    "deck/slides/one.yaml",
                    4,
                    13,
                    "placeholders.subtitle",
                    "${footer}",
                ),
                ..Default::default()
            },
        )]),
        origin: orig("deck/slides/one.yaml", 1, 1, ""),
        ..Default::default()
    };

    let slide_two = Slide {
        id: "two".to_string(),
        number: 2,
        section: Some("Results".to_string()),
        layout: "content".to_string(),
        title: Some(Placeholder {
            text: Some(vec![
                Run {
                    text: "Results in ".to_string(),
                    origin: orig("deck/slides/two.yaml", 2, 8, "title"),
                    ..Default::default()
                },
                Run {
                    field: Some("section".to_string()),
                    origin: orig("deck/slides/two.yaml", 2, 8, "title"),
                    ..Default::default()
                },
            ]),
            origin: orig("deck/slides/two.yaml", 2, 8, "title"),
            ..Default::default()
        }),
        origin: orig("deck/slides/two.yaml", 1, 1, ""),
        ..Default::default()
    };

    Presentation {
        name: "Test deck".to_string(),
        size: vec![960.0, 540.0],
        fields,
        theme,
        sections,
        slides: vec![slide_one, slide_two],
        origin: orig("deck/presentation.yaml", 1, 1, ""),
        ..Default::default()
    }
}

pub fn markup_ctx(p: &Presentation) -> MarkupContext {
    MarkupContext::for_presentation(p)
}

pub fn parse_markup(p: &Presentation, file: &str, start_line: usize, text: &str) -> Vec<pintura_model::Paragraph> {
    let ctx = markup_ctx(p);
    Markup::parse_str(
        text,
        |idx| orig(file, start_line + idx, 7, ""),
        &ctx,
    )
    .expect("valid test markup")
}

pub fn item(p: &Presentation, slide_id: &str, id: &str) -> SceneItem {
    let slide = p
        .slides
        .iter()
        .find(|s| s.id == slide_id)
        .expect("slide not found");
    SceneBuilder::build(p, slide)
        .expect("scene build succeeds")
        .items
        .into_iter()
        .find(|i| i.id == id)
        .expect("item not found")
}

pub fn stroke_all(color: Color, width: f64, file: &str, line: usize, path: &str) -> Stroke {
    Stroke {
        color: Some(color),
        width: Some(width),
        origins: IndexMap::from([
            ("color".to_string(), orig(file, line, 1, &format!("{path}.color"))),
            ("width".to_string(), orig(file, line, 1, &format!("{path}.width"))),
        ]),
        ..Default::default()
    }
}

pub fn shadow_all(
    color: Option<Color>,
    opacity: Option<f64>,
    blur: Option<f64>,
    distance: Option<f64>,
    angle: Option<f64>,
    file: &str,
    line: usize,
    path: &str,
) -> Shadow {
    let mut origins = IndexMap::new();
    if color.is_some() {
        origins.insert("color".to_string(), orig(file, line, 1, &format!("{path}.color")));
    }
    if opacity.is_some() {
        origins.insert("opacity".to_string(), orig(file, line, 1, &format!("{path}.opacity")));
    }
    if blur.is_some() {
        origins.insert("blur".to_string(), orig(file, line, 1, &format!("{path}.blur")));
    }
    if distance.is_some() {
        origins.insert("distance".to_string(), orig(file, line, 1, &format!("{path}.distance")));
    }
    if angle.is_some() {
        origins.insert("angle".to_string(), orig(file, line, 1, &format!("{path}.angle")));
    }
    Shadow {
        color,
        opacity,
        blur,
        distance,
        angle,
        origins,
        ..Default::default()
    }
}
