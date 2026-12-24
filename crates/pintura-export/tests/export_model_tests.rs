#[path = "../../pintura-edit/tests/common/mod.rs"]
mod common;

use common::DeckFixture;
use pintura_export::{
    ExportBuilder, ExportColor, ExportDeck, ExportFont, ExportFormat, ExportItem, ExportLayout, ExportSlide,
    ExportValue,
};

fn export(deck: &DeckFixture) -> ExportDeck {
    ExportBuilder::build(&deck.load()).unwrap()
}

fn layout<'a>(export: &'a ExportDeck, id: &str) -> &'a ExportLayout {
    export.layouts.iter().find(|layout| layout.id == id).unwrap()
}

fn slide<'a>(export: &'a ExportDeck, id: &str) -> &'a ExportSlide {
    export.slides.iter().find(|slide| slide.id == id).unwrap()
}

fn item<'a>(slide: &'a ExportSlide, id: &str) -> &'a ExportItem {
    slide.items.as_ref().unwrap().iter().find(|item| item.id == id).unwrap()
}

fn ids(items: &[ExportItem]) -> Vec<&str> {
    items.iter().map(|item| item.id.as_str()).collect()
}

fn theme_color(name: &str, lighter: Option<i32>) -> ExportColor {
    ExportColor { theme: Some(name.to_string()), lighter, ..Default::default() }
}

fn write_only_slide(deck: &DeckFixture, name: &str, element: &str) {
    deck.write(&format!("deck/slides/{name}.yaml"), &format!("layout: content\nelements:\n{element}"));
    deck.write("deck/presentation.yaml", &format!("name: Test deck\ntheme: ../theme\nslides:\n  - {name}\n"));
}

fn write_chart(deck: &DeckFixture, yaml: &str) {
    deck.write("deck/charts/revenue.yaml", yaml);
    deck.write("deck/charts/revenue.csv", "segment,2024,2025\nSpace,3796,4086\nAI,2620,-3201");
    write_only_slide(deck, "chart", "  - id: chart\n    chart: revenue\n    frame: left\n");
}

#[test]
fn slides_carry_only_what_they_own_and_the_theme_and_layouts_are_defined_once() {
    let deck = DeckFixture::new();

    let export = export(&deck);

    let mut layouts: Vec<&str> = export.layouts.iter().map(|layout| layout.id.as_str()).collect();
    layouts.sort();
    assert_eq!(layouts, ["content", "cover"]);
    assert_eq!(ids(&layout(&export, "content").elements), ["page"]);
    assert_eq!(ids(slide(&export, "one").items.as_ref().unwrap()), ["title", "subtitle"]);
}

#[test]
fn colors_and_fonts_stay_theme_references_with_named_colors_resolved_to_what_they_name() {
    let deck = DeckFixture::new();

    let export = export(&deck);

    let run = &item(slide(&export, "one"), "subtitle").paragraphs.as_ref().unwrap()[0].runs[0];
    assert_eq!(run.text, "Confidential");
    assert_eq!(run.properties["color"], ExportValue::Color(theme_color("dark1", Some(50))));
    assert_eq!(run.properties["font"], ExportValue::Font(ExportFont::Theme("body".to_string())));
}

#[test]
fn a_slide_number_on_a_layout_keeps_its_field_with_no_text_of_its_own() {
    let deck = DeckFixture::new();

    let export = export(&deck);

    let run = &layout(&export, "content").elements[0].paragraphs.as_ref().unwrap()[0].runs[0];
    assert_eq!(run.field.as_deref(), Some("slide"));
    assert_eq!(run.text, "");
}

#[test]
fn a_layout_title_resolves_over_the_themes_and_a_layout_without_one_inherits_it() {
    let deck = DeckFixture::new();

    let export = export(&deck);

    let title = layout(&export, "cover").title.as_ref().unwrap();
    let paragraph = &title.paragraphs.as_ref().unwrap()[0];
    assert_eq!(title.properties["frame"], ExportValue::Numbers(vec![60.0, 190.0, 840.0, 90.0]));
    assert!(paragraph.runs.is_empty());
    assert_eq!(paragraph.properties["size"], ExportValue::Number(28.0));
    assert!(layout(&export, "content").title.is_none());
    let theme_title = export.theme.title.as_ref().unwrap();
    assert_eq!(theme_title.properties["frame"], ExportValue::Numbers(vec![40.0, 24.0, 880.0, 56.0]));
}

#[test]
fn a_layout_without_its_own_background_inherits_the_themes() {
    let deck = DeckFixture::new();
    deck.write("theme/layouts/cover.yaml", "name: Cover\nbackground: dark2");
    deck.write("deck/slides/one.yaml", "layout: cover\ntitle: Hello");

    let export = export(&deck);

    assert_eq!(layout(&export, "cover").background, Some(theme_color("dark2", None)));
    assert_eq!(layout(&export, "content").background, None);
}

#[test]
fn formats_carry_their_negative_style_as_the_color_it_names() {
    let deck = DeckFixture::new();

    let export = export(&deck);

    assert_eq!(
        export.theme.formats["billions"],
        ExportFormat {
            scale: Some(0.001),
            decimals: Some(1),
            prefix: Some("$".to_string()),
            suffix: Some("B".to_string()),
            negative: Some("parentheses".to_string()),
            negative_color: Some(ExportColor { hex: Some("#C00000".to_string()), ..Default::default() }),
            ..Default::default()
        }
    );
}

#[test]
fn a_charts_text_font_stays_a_theme_font_reference() {
    let deck = DeckFixture::new();
    write_chart(&deck, "type: stacked_column\ndata: revenue.csv\ntext: { font: heading }");

    let export = export(&deck);

    let chart = item(slide(&export, "chart"), "chart");
    assert_eq!(chart.properties["text.font"], ExportValue::Font(ExportFont::Theme("heading".to_string())));
}

#[test]
fn a_slide_carries_only_a_background_of_its_own() {
    let deck = DeckFixture::new();
    deck.write("deck/slides/two.yaml", "layout: content\nbackground: dark2");

    let export = export(&deck);

    assert_eq!(slide(&export, "two").background, Some(theme_color("dark2", None)));
    assert_eq!(slide(&export, "one").background, None);
}

#[test]
fn a_table_carries_each_cell_with_its_span_and_paragraphs() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/tables/results.yaml",
        "data: results.csv\nheader_rows: 1\ncolumns:\n  - {}\n  - { format: billions }",
    );
    deck.write("deck/tables/results.csv", "segment,2024,2025\nSpace,3796,4086\nAI,2620,-3201\nTotal,6416,885");
    write_only_slide(&deck, "table", "  - id: results\n    table: results\n    frame: content\n");

    let export = export(&deck);

    let results = item(slide(&export, "table"), "results");
    assert_eq!(results.properties["widths"], ExportValue::Numbers(vec![880.0 / 3.0; 3]));
    let ExportValue::Cells(cells) = &results.properties["cells"] else {
        panic!("cells are {:?}", results.properties["cells"]);
    };
    assert_eq!(cells.len(), 12);
    assert_eq!(cells[4].paragraphs[0].runs[0].text, "$3.8B");
}

#[test]
fn a_series_with_keys_of_its_own_carries_them_resolved_and_the_chart_keeps_none() {
    let deck = DeckFixture::new();
    write_chart(
        &deck,
        "type: clustered_column\ndata: revenue.csv\nseries:\n  AI: { type: line, axis: secondary, dash: dot }",
    );

    let export = export(&deck);

    let chart = item(slide(&export, "chart"), "chart");
    let ExportValue::Series(series) = &chart.properties["series"] else {
        panic!("series are {:?}", chart.properties["series"]);
    };
    let (space, ai) = (&series[0], &series[1]);
    assert_eq!((space.series_type.as_str(), space.secondary, &space.labels), ("column", false, &None));
    assert_eq!((ai.series_type.as_str(), ai.secondary, ai.dash.as_deref()), ("line", true, Some("dot")));
    assert!(ai.labels.is_some());
    assert!(!chart.properties.keys().any(|key| key.starts_with("series.")));
}
