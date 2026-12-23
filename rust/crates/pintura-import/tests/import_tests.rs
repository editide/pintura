mod common;

use std::fs;
use std::path::Path;

use common::{DeckFixture, STYLES, TempFolder, copy_folder, load, repository};
use pintura_import::{ImportCommand, Importer};
use pintura_model::{Color, SlideSelection};
use serde_json::{Map, Value, json};

fn example() -> std::path::PathBuf {
    repository("presentations/example")
}

fn default_theme() -> std::path::PathBuf {
    repository("presentations/default-theme")
}

fn snapshot(folder: &Path) -> Value {
    Importer::snapshot(&load(folder)).expect("a snapshot")
}

fn array(node: &Value) -> &Vec<Value> {
    node.as_array().expect("a list")
}

fn array_mut(node: &mut Value) -> &mut Vec<Value> {
    node.as_array_mut().expect("a list")
}

fn slide_items(deck: &Value) -> impl Iterator<Item = &Value> {
    array(&deck["slides"]).iter().flat_map(|slide| array(&slide["items"]))
}

fn slide_items_mut(deck: &mut Value) -> impl Iterator<Item = &mut Value> {
    array_mut(&mut deck["slides"]).iter_mut().flat_map(|slide| array_mut(&mut slide["items"]))
}

fn paragraphs(deck: &Value) -> impl Iterator<Item = &Value> {
    slide_items(deck).flat_map(|item| item["paragraphs"].as_array().into_iter().flatten())
}

fn paragraphs_mut(deck: &mut Value) -> impl Iterator<Item = &mut Value> {
    slide_items_mut(deck).flat_map(|item| item["paragraphs"].as_array_mut().into_iter().flatten())
}

/// The paragraphs of plain text boxes that have no bullet and one run.
fn plain_paragraphs(deck: &mut Value) -> impl Iterator<Item = &mut Value> {
    slide_items_mut(deck)
        .filter(|item| item["kind"] == "text" && item["role"].is_null())
        .flat_map(|item| item["paragraphs"].as_array_mut().into_iter().flatten())
        .filter(|paragraph| paragraph["level"] == 0 && array(&paragraph["runs"]).len() == 1)
}

fn words(paragraph: &Value) -> String {
    array(&paragraph["runs"]).iter().filter_map(|run| run["text"].as_str()).collect()
}

fn bulleted(deck: &Value) -> usize {
    paragraphs(deck).filter(|paragraph| paragraph["level"].as_i64().expect("a level") > 0).count()
}

/// The deck as indented JSON with its keys sorted, and each picture named by its file alone, since the import copies
/// pictures into folders of its own.
fn comparable(deck: &Value) -> String {
    fn sorted(node: &Value) -> Value {
        match node {
            Value::Object(map) => {
                let mut result: Map<String, Value> = map
                    .iter()
                    .map(|(key, value)| match value.as_str().filter(|_| key == "picture") {
                        Some(path) => (key.clone(), path.rsplit('/').next().into()),
                        None => (key.clone(), sorted(value)),
                    })
                    .collect();
                result.sort_keys();
                result.into()
            }
            Value::Array(list) => list.iter().map(sorted).collect(),
            _ => node.clone(),
        }
    }
    serde_json::to_string_pretty(&sorted(deck)).expect("JSON")
}

/// Asserts that a presentation written from its model loads as it was, with no finding.
fn assert_unchanged(root: &Path, output: &TempFolder) {
    let before = snapshot(root);

    let result = Importer::import(before.clone(), root, &output.path_to("imported")).expect("the import");

    assert_eq!(result.findings, Vec::<String>::new());
    assert_eq!(comparable(&snapshot(&output.path_to("imported"))), comparable(&before));
}

/// A copy of the default-theme presentation and its theme, for a test to edit.
fn copy_of_default_theme() -> TempFolder {
    let source = TempFolder::new();
    copy_folder(&repository("themes/default"), &source.path_to("themes/default"));
    copy_folder(&default_theme(), &source.path_to("presentations/default-theme"));
    source
}

fn append(source: &TempFolder, relative: &str, text: &str) {
    source.write(relative, &(source.read(relative) + text));
}

#[test]
fn a_presentation_written_from_its_model_loads_unchanged() {
    for relative in [
        "presentations/example",
        "presentations/board-update",
        "presentations/default-theme",
        "presentations/balance-sheet",
        "src/Pintura.Tests/fixtures/charts",
    ] {
        assert_unchanged(&repository(relative), &TempFolder::new());
    }
}

#[test]
fn a_formatted_table_imports_its_numeric_values_with_custom_separators() {
    let deck = DeckFixture::new();
    let styles = STYLES.replace("dollars: {", "dollars: { separator: '.', decimal: ',', decimals: 2,");
    deck.write("theme/styles.yaml", &styles);
    deck.table(
        "data: results.csv\nheader_rows: 1\ncolumns:\n  - { format: dollars }",
        Some("Amount\n1234.5\n-9876.25"),
    );
    let model = Importer::snapshot(&deck.load()).expect("a snapshot");

    Importer::import(model, &deck.folder.path_to("deck"), &deck.folder.path_to("imported")).expect("the import");

    let csv = deck.folder.only("imported/tables", ".csv");
    assert_eq!(csv.lines().collect::<Vec<&str>>(), ["Amount", "1234.5", "-9876.25"]);
}

#[test]
fn a_title_drawn_over_an_element_survives_import() {
    let mut before = snapshot(&example());
    let slide = array_mut(&mut before["slides"])
        .iter_mut()
        .find(|slide| {
            array(&slide["items"]).iter().any(|item| item["role"] == "title")
                && array(&slide["items"]).iter().any(|item| item["role"].is_null())
        })
        .expect("a slide with a title and an element");
    let id = slide["id"].clone();
    let items = array_mut(&mut slide["items"]);
    let title = items.remove(items.iter().position(|item| item["role"] == "title").expect("a title"));
    let element = items.iter().position(|item| item["role"].is_null()).expect("an element");
    items.insert(element + 1, title);
    let ids = |items: &[Value]| items.iter().map(|item| item["id"].clone()).collect::<Vec<Value>>();
    let drawn = ids(items);
    let output = TempFolder::new();

    Importer::import(before, &example(), &output.path_to("imported")).expect("the import");

    let after = snapshot(&output.path_to("imported"));
    let slide = array(&after["slides"]).iter().find(|slide| slide["id"] == id).expect("the slide");
    assert_eq!(ids(array(&slide["items"])), drawn);
}

#[test]
fn a_table_cells_empty_paragraph_with_formatting_of_its_own_imports() {
    let mut deck = snapshot(&example());
    let table = slide_items_mut(&mut deck).find(|item| item["kind"] == "table").expect("a table");
    let paragraph = &mut table["properties"]["cells"][0]["paragraphs"][0];
    paragraph["runs"] = json!([]);
    paragraph["properties"]["align"] = "center".into();
    paragraph["properties"]["space_before"] = 7.into();
    let output = TempFolder::new();

    let result = Importer::import(deck, &example(), &output.path_to("imported")).expect("the import");

    assert!(!result.findings.iter().any(|finding| finding.contains("left out")), "{:?}", result.findings);
    let imported = load(&output.path_to("imported"));
    assert!(imported.slides.iter().flat_map(|slide| &slide.elements).any(|element| element.table.is_some()));
}

#[test]
fn each_missing_picture_is_left_out_under_its_own_name() {
    let folder = TempFolder::new();
    let mut deck = snapshot(&example());
    let slide = &mut array_mut(&mut deck["slides"])[1];
    let id = slide["id"].as_str().expect("an id").to_string();
    let picture = |name: &str| {
        json!({ "id": name, "kind": "picture", "paragraphs": [],
            "properties": { "frame": [10, 10, 40, 40], "picture": format!("{name}.png") } })
    };
    let items = array_mut(&mut slide["items"]);
    let kept = items.len();
    items.insert(0, picture("lost_first"));
    items.push(picture("lost_last"));

    let result = Importer::import(deck, &example(), &folder.path_to("deck")).expect("an import");

    let left: Vec<&String> = result.findings.iter().filter(|finding| finding.contains("left out")).collect();
    assert_eq!(left.len(), 2, "{left:?}");
    for name in ["lost_first", "lost_last"] {
        let own = |finding: &&String| finding.starts_with(&format!("slide:{id}/element/{name}:"));
        let finding = left.iter().copied().find(|finding| own(finding)).expect("a finding");
        assert!(finding.contains(&format!("/{name}.png")), "{finding}");
    }
    let imported = snapshot(&folder.path_to("deck"));
    assert_eq!(array(&array(&imported["slides"])[1]["items"]).len(), kept);
}

#[test]
fn an_element_the_format_cant_hold_is_left_out_with_a_finding_and_the_rest_imports() {
    let mut before = snapshot(&default_theme());
    let chart = slide_items_mut(&mut before).find(|item| item["kind"] == "chart").expect("a chart");
    chart["properties"]["type"] = "percent_stacked_column".into();
    chart["properties"]["data_labels.position"] = "outside".into();
    let count = array(&before["slides"]).len();
    let output = TempFolder::new();

    let result = Importer::import(before, &default_theme(), &output.path_to("imported")).expect("the import");

    assert!(result.findings.iter().any(|finding| finding.contains("left out")), "{:?}", result.findings);
    let imported = load(&output.path_to("imported"));
    assert!(imported.slides.iter().all(|slide| slide.error.is_none()));
    assert_eq!(imported.slides.len(), count);
}

#[test]
fn bullets_survive_import_from_a_deck_whose_theme_states_no_levels() {
    let mut before = snapshot(&default_theme());
    before["theme"]["levels"] = json!({});
    let expected = bulleted(&before);
    let output = TempFolder::new();

    let result = Importer::import(before, &default_theme(), &output.path_to("imported")).expect("the import");

    assert!(!result.findings.iter().any(|finding| finding.contains("left out")), "{:?}", result.findings);
    assert!(expected > 0);
    assert_eq!(bulleted(&snapshot(&output.path_to("imported"))), expected);
}

#[test]
fn a_theme_whose_levels_skip_one_keeps_each_it_states_and_fills_the_gap() {
    let mut before = snapshot(&default_theme());
    let first = before["theme"]["levels"]["1"].clone();
    let mut third = first.clone();
    third["bullet"] = "–".into();
    third["indent"] = json!(40.0);
    before["theme"]["levels"] = json!({ "1": first, "3": third });
    let paragraph = paragraphs_mut(&mut before).find(|paragraph| paragraph["level"] == 1).expect("a bullet");
    paragraph["level"] = 3.into();
    let output = TempFolder::new();

    Importer::import(before, &default_theme(), &output.path_to("imported")).expect("the import");

    let after = snapshot(&output.path_to("imported"));
    let levels = after["theme"]["levels"].as_object().expect("levels");
    assert_eq!(levels.keys().collect::<Vec<&String>>(), ["1", "2", "3"]);
    assert_eq!(levels["3"]["bullet"], "–");
    assert_eq!(levels["3"]["indent"].as_f64(), Some(40.0));
}

#[test]
fn a_paragraph_without_a_bullet_that_starts_like_one_survives_import_as_written() {
    let written = ["1. Click the button", "- or press Enter"];
    let mut before = snapshot(&default_theme());
    let mut plain = plain_paragraphs(&mut before);
    for text in written {
        plain.next().expect("a plain paragraph")["runs"][0]["text"] = text.into();
    }
    drop(plain);
    let output = TempFolder::new();

    let result = Importer::import(before, &default_theme(), &output.path_to("imported")).expect("the import");

    assert!(!result.findings.iter().any(|finding| finding.contains("left out")), "{:?}", result.findings);
    let after = snapshot(&output.path_to("imported"));
    for text in written {
        assert!(paragraphs(&after).any(|own| own["level"] == 0 && words(own) == text), "{text}");
    }
}

#[test]
fn a_paragraph_that_reads_like_a_style_line_survives_import_as_written() {
    let mut before = snapshot(&default_theme());
    plain_paragraphs(&mut before).next().expect("a plain paragraph")["runs"][0]["text"] = "{.note}".into();
    let output = TempFolder::new();

    Importer::import(before, &default_theme(), &output.path_to("imported")).expect("the import");

    assert!(paragraphs(&snapshot(&output.path_to("imported"))).any(|own| words(own) == "{.note}"));
}

#[test]
fn layouts_sharing_a_picture_survive_import() {
    let source = copy_of_default_theme();
    source.write(
        "themes/default/media/logo.svg",
        &fs::read_to_string(repository("themes/acme/media/logo.svg")).expect("a logo"),
    );
    for layout in ["content", "section"] {
        append(
            &source,
            &format!("themes/default/layouts/{layout}.yaml"),
            "\n  - { id: logo, picture: ../media/logo.svg, frame: [880, 500, 60, 20] }\n",
        );
    }

    assert_unchanged(&source.path_to("presentations/default-theme"), &TempFolder::new());
}

#[test]
fn a_decorative_element_survives_import() {
    let source = copy_of_default_theme();
    append(
        &source,
        "themes/default/layouts/content.yaml",
        "\n  - { id: band, shape: rectangle, frame: [0, 0, 960, 20], decorative: true }\n",
    );
    let output = TempFolder::new();

    assert_unchanged(&source.path_to("presentations/default-theme"), &output);

    assert!(output.read("imported/theme/layouts/content.yaml").contains("decorative: true"));
}

#[test]
fn a_shadow_survives_import_in_the_shape_base_only_when_every_shape_has_it() {
    let cases = [
        (
            "themes/default/styles.yaml",
            "shape: { fill: light2, stroke: { color: dark1 lighter 50, width: 1 } }",
            "shape: { fill: light2, stroke: { color: dark1 lighter 50, width: 1 }, shadow: { color: dark1, opacity: 40, \
             blur: 4, distance: 3, angle: 90 } }",
            true,
        ),
        (
            "presentations/default-theme/slides/operating-income-bridge.yaml",
            "    shape: rounded_rectangle\n",
            "    shape: rounded_rectangle\n    shadow: { color: accent1, distance: 2 }\n",
            false,
        ),
    ];
    for (file, from, to, in_base) in cases {
        let source = copy_of_default_theme();
        let text = source.read(file);
        assert!(text.contains(from));
        source.write(file, &text.replacen(from, to, 1));
        let output = TempFolder::new();

        assert_unchanged(&source.path_to("presentations/default-theme"), &output);

        assert_eq!(output.read("imported/theme/styles.yaml").contains("shadow"), in_base);
    }
}

#[test]
fn a_tables_left_and_right_borders_survive_import() {
    let source = copy_of_default_theme();
    let table = "presentations/default-theme/tables/income-statement.yaml";
    let text = source
        .read(table)
        .replace("- { width: 400 }", "- { width: 400, border_right: { color: dark1, width: 0.75 } }")
        .replace("cells:", "cells:\n  - { row: 10, column: 4, border_left: { color: accent1, width: 2 } }");
    source.write(table, &text);
    let output = TempFolder::new();

    assert_unchanged(&source.path_to("presentations/default-theme"), &output);

    let yaml = output.read("imported/tables/income-statement.yaml");
    assert!(yaml.contains("border_right: { color: dark1, width: 0.75 }"), "{yaml}");
}

#[test]
fn a_cells_top_and_bottom_borders_survive_import_on_the_cell_and_a_whole_rows_on_the_row() {
    let source = copy_of_default_theme();
    let table = "presentations/default-theme/tables/income-statement.yaml";
    let underline = "border_bottom: { color: dark1, width: 0.75 }";
    let cells = format!(
        "cells:\n  - {{ row: 2, column: 2, {underline} }}\n  - {{ row: 2, column: 3, {underline} }}\n  \
         - {{ row: 2, column: 4, {underline} }}\n  - {{ row: 10, column: 1, border_top: {{ width: 3 }} }}"
    );
    let text = source
        .read(table)
        .replace("\nrows:", "\nrows:\n  4: { border_top: { color: accent1, width: 1 } }")
        .replace("cells:", &cells);
    source.write(table, &text);
    let output = TempFolder::new();

    assert_unchanged(&source.path_to("presentations/default-theme"), &output);

    let yaml = output.read("imported/tables/income-statement.yaml");
    assert!(yaml.contains("4: { border_top: { color: accent1, width: 1 } }"), "{yaml}");
    assert!(yaml.contains(&format!("- {{ row: 2, column: 2, {underline} }}")), "{yaml}");
}

#[test]
fn an_import_refuses_a_folder_holding_something_else() {
    let output = TempFolder::new();
    output.write("notes.md", "Mine");

    let error = Importer::import(snapshot(&default_theme()), &default_theme(), &output.root).expect_err("a refusal");

    assert!(error.contains("pick an empty folder"), "{error}");
    assert!(output.path_to("notes.md").exists());
}

#[test]
fn an_import_refuses_a_folder_holding_a_presentation_and_leaves_it_alone() {
    let model = snapshot(&default_theme());
    let output = TempFolder::new();
    let folder = output.path_to("imported");
    Importer::import(model.clone(), &default_theme(), &folder).expect("the first import");
    output.write("imported/review-notes.txt", "Mine");

    let error = Importer::import(model, &default_theme(), &folder).expect_err("a refusal");

    assert!(error.contains("pick an empty folder"), "{error}");
    assert!(folder.join("review-notes.txt").exists());
    assert!(folder.join("presentation.yaml").exists());
}

#[test]
fn a_failed_import_leaves_nothing_behind() {
    let mut deck = snapshot(&default_theme());
    deck["slides"][1]["layout"] = "missing".into();
    let output = TempFolder::new();

    let result = Importer::import(deck, &default_theme(), &output.path_to("imported"));

    assert!(result.is_err());
    assert_eq!(output.names(""), Vec::<String>::new());
}

#[test]
fn importing_a_theme_refuses_a_folder_holding_one_and_leaves_nothing_behind() {
    let output = TempFolder::new();
    output.write("deck.json", &snapshot(&default_theme()).to_string());
    output.write("theme/theme.yaml", "name: Mine\n");

    let result =
        ImportCommand::run(&output.path_str("deck.json"), &output.path_str("theme"), true, &mut std::io::sink(), None);

    let error = result.expect_err("a refusal");
    assert!(error.contains("pick an empty folder"), "{error}");
    assert_eq!(output.read("theme/theme.yaml"), "name: Mine\n");
    assert_eq!(output.names(""), ["deck.json", "theme"]);
}

#[test]
fn importing_slides_writes_those_alone_with_the_whole_theme() {
    let source = load(&default_theme());
    let output = TempFolder::new();
    output.write("deck.json", &Importer::snapshot(&source).expect("a snapshot").to_string());
    let (first, last) = (&source.slides[0].id, &source.slides.last().expect("a slide").id);
    let only = SlideSelection::parse(&format!("1,{last}")).expect("a selection");

    ImportCommand::run(
        &output.path_str("deck.json"),
        &output.path_str("out"),
        false,
        &mut std::io::sink(),
        Some(&only),
    )
    .expect("the import");

    let imported = load(&output.path_to("out"));
    assert_eq!(imported.slides.iter().map(|slide| &slide.id).collect::<Vec<&String>>(), [first, last]);
    assert_eq!(imported.theme.layouts.len(), source.theme.layouts.len());
}

#[test]
fn importing_with_theme_writes_the_theme_alone() {
    let output = TempFolder::new();
    output.write("presentations/example/deck.json", &snapshot(&example()).to_string());
    // The JSON's pictures are relative to its folder, so a copy of the theme sits where they point.
    copy_folder(&repository("themes/acme"), &output.path_to("themes/acme"));

    let code = ImportCommand::run(
        &output.path_str("presentations/example/deck.json"),
        &output.path_str("imported"),
        true,
        &mut std::io::sink(),
        None,
    );

    assert_eq!(code, Ok(0));
    assert_eq!(output.names("imported"), ["layouts", "media", "styles.yaml", "theme.yaml"]);
    assert!(output.read("imported/layouts/content.yaml").contains("picture: ../media/logo.svg"));
}

#[test]
fn a_slides_own_background_survives_import() {
    let deck = DeckFixture::new();
    deck.write("deck/slides/two.yaml", "layout: content\nbackground: dark2");
    let before = Importer::snapshot(&deck.load()).expect("a snapshot");

    Importer::import(before, &deck.folder.path_to("deck"), &deck.folder.path_to("imported")).expect("the import");

    let after = load(&deck.folder.path_to("imported"));
    let background = |id: &str| -> Option<Color> {
        after.slides.iter().find(|slide| slide.id == id).expect("the slide").background.clone()
    };
    assert_eq!(background("two").expect("a background").theme.as_deref(), Some("dark2"));
    assert!(background("one").is_none());
}
