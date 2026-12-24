mod common;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use common::{BlandTools, DeckFixture, THEME, options};
use pintura_export::node::Object;
use pintura_export::{ExportBilling, ExportManifest, ExportOptions, ExportReport, ExportedSlide, Exporter, Tools};
use pintura_model::SlideSelection;
use serde_json::{Value, json};

/// Answers every call blandly, keeping the slide-level ones in order.
#[derive(Default)]
struct RecordingTools(RefCell<Vec<String>>);

impl Tools for RecordingTools {
    fn call(&self, tool: &str, input: Object) -> Result<Value, String> {
        if matches!(tool, "add_slide" | "move_slide" | "delete_slides") {
            self.0.borrow_mut().push(format!("{tool} {}", Value::from(input)));
        }
        Ok(if tool == "read_slide" { json!({ "text_elements": [] }) } else { json!("ok") })
    }
}

/// A deck of these slides, where a star marks one changed since the last export.
fn model(slides: &[&str]) -> Value {
    let slides: Vec<Value> = slides
        .iter()
        .enumerate()
        .map(|(index, id)| {
            json!({
                "id": id.trim_end_matches('*'),
                "number": index + 1,
                "layout": "content",
                "items": [],
                "hide": [],
                "note": id.ends_with('*').then_some("changed"),
            })
        })
        .collect();
    json!({ "theme": {}, "layouts": [{ "id": "content", "name": "Content" }], "slides": slides })
}

fn hash(slide: &Value) -> String {
    ExportManifest::slide_hash(slide, Path::new(""))
}

fn exported(ids: &[&str]) -> Vec<ExportedSlide> {
    model(ids)["slides"]
        .as_array()
        .unwrap()
        .iter()
        .map(|slide| ExportedSlide {
            id: slide["id"].as_str().unwrap().to_string(),
            hash: hash(slide),
            gaps: vec!["a gap".to_string()],
        })
        .collect()
}

struct Updated {
    calls: Vec<String>,
    gaps: Vec<String>,
    reused: usize,
    billed: ExportBilling,
}

fn update(deck: &Value, previous: &[ExportedSlide]) -> Updated {
    let tools = RecordingTools::default();
    let media = |relative: &str, _: Option<&str>| Ok((relative.to_string(), PathBuf::from(relative)));
    let mut exporter = Exporter::new(&tools, Box::new(media), Path::new(""));
    let hashes: HashMap<String, String> = deck["slides"]
        .as_array()
        .unwrap()
        .iter()
        .map(|slide| (slide["id"].as_str().unwrap().to_string(), hash(slide)))
        .collect();
    exporter.update(deck, previous, &["a design gap".to_string()], &hashes).unwrap();
    Updated {
        gaps: exporter.gaps(),
        reused: exporter.reused,
        billed: exporter.billed,
        calls: tools.0.borrow().clone(),
    }
}

fn billing(slides: usize, layouts: usize, masters: usize) -> ExportBilling {
    ExportBilling { slides, layouts, masters }
}

fn output(fixture: &DeckFixture) -> PathBuf {
    fixture.path_to("out/deck.pptx")
}

fn try_write(fixture: &DeckFixture, tools: &BlandTools) -> Result<ExportReport, String> {
    Exporter::write(&fixture.load(), &output(fixture), tools, &options())
}

fn write(fixture: &DeckFixture, tools: &BlandTools) -> ExportReport {
    try_write(fixture, tools).unwrap()
}

fn try_write_only(fixture: &DeckFixture, tools: &BlandTools, slides: &str) -> Result<ExportReport, String> {
    let only = SlideSelection::parse(slides).unwrap();
    Exporter::write(&fixture.load(), &output(fixture), tools, &ExportOptions { only: Some(&only), ..options() })
}

fn layouts_added(tools: &BlandTools) -> Vec<String> {
    tools.inputs("add_slide").iter().map(|input| input["layout_name"].as_str().unwrap().to_string()).collect()
}

fn manifest_ids(file: &Path) -> Vec<String> {
    ExportManifest::read(file).unwrap().slides.into_iter().map(|slide| slide.id).collect()
}

#[test]
fn an_unchanged_deck_makes_no_slide_calls_and_keeps_every_gap() {
    let updated = update(&model(&["a", "b", "c"]), &exported(&["a", "b", "c"]));

    assert!(updated.calls.is_empty());
    assert_eq!(updated.reused, 3);
    assert_eq!(updated.gaps, ["a design gap", "a gap"]);
}

#[test]
fn an_update_bills_only_the_slides_it_writes() {
    let updated = update(&model(&["a", "b*", "c", "d"]), &exported(&["a", "b", "c"]));

    assert_eq!(updated.billed, billing(2, 0, 0));
}

#[test]
fn a_changed_slide_is_deleted_and_written_again_where_it_was() {
    let updated = update(&model(&["a", "b*", "c"]), &exported(&["a", "b", "c"]));

    assert_eq!(
        updated.calls,
        [r#"delete_slides {"slide_indices":[2]}"#, r#"add_slide {"layout_name":"Content","slide_index":2}"#]
    );
    assert_eq!(updated.reused, 2);
}

#[test]
fn a_slide_number_alone_changes_nothing() {
    let mut deck = model(&["a", "b"]);
    deck["slides"][0]["number"] = json!(7);

    let updated = update(&deck, &exported(&["a", "b"]));

    assert!(updated.calls.is_empty());
}

#[test]
fn reordered_slides_are_moved_rather_than_written() {
    let updated = update(&model(&["c", "a", "b"]), &exported(&["a", "b", "c"]));

    assert_eq!(updated.calls, [r#"move_slide {"from_index":3,"to_index":1}"#]);
    assert_eq!(updated.reused, 3);
}

#[test]
fn a_removed_slide_is_deleted_and_a_new_one_appended() {
    let updated = update(&model(&["a", "c", "d"]), &exported(&["a", "b", "c"]));

    assert_eq!(
        updated.calls,
        [r#"delete_slides {"slide_indices":[2]}"#, r#"add_slide {"layout_name":"Content"}"#]
    );
}

#[test]
fn when_every_slide_changed_the_new_ones_go_in_before_the_old_are_deleted() {
    let updated = update(&model(&["a*", "b*"]), &exported(&["a", "b"]));

    assert_eq!(
        updated.calls,
        [
            r#"add_slide {"layout_name":"Content","slide_index":1}"#,
            r#"add_slide {"layout_name":"Content","slide_index":2}"#,
            r#"delete_slides {"slide_indices":[3,4]}"#
        ]
    );
}

#[test]
fn a_manifest_is_dropped_once_its_deck_is_edited() {
    let folder = DeckFixture::new();
    let deck = folder.path_to("deck.pptx");
    fs::write(&deck, "as exported").unwrap();
    ExportManifest::new("design", &[], &exported(&["a"])).write(&deck).unwrap();
    assert_eq!(manifest_ids(&deck), ["a"]);

    fs::write(&deck, "edited in PowerPoint").unwrap();

    assert!(ExportManifest::read(&deck).is_none());
}

#[test]
fn a_manifest_missing_what_it_records_reads_as_none() {
    let folder = DeckFixture::new();
    let deck = folder.path_to("deck.pptx");
    fs::write(&deck, "as exported").unwrap();
    ExportManifest::new("design", &[], &exported(&["a"])).write(&deck).unwrap();
    let manifest = ExportManifest::path_for(&deck);
    let mut written: Value = serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    written.as_object_mut().unwrap().remove("slides").unwrap();
    fs::write(&manifest, written.to_string()).unwrap();

    assert!(ExportManifest::read(&deck).is_none());
}

#[test]
fn a_layout_no_slide_uses_is_left_out() {
    let fixture = DeckFixture::new();
    fixture.write("theme/layouts/unused.yaml", "name: Unused");

    let deck = Exporter::model(&fixture.load()).unwrap();

    let mut layouts: Vec<&str> =
        deck["layouts"].as_array().unwrap().iter().map(|layout| layout["id"].as_str().unwrap()).collect();
    layouts.sort();
    assert_eq!(layouts, ["content", "cover"]);
}

#[test]
fn a_presentation_with_no_slides_is_refused_before_any_call() {
    let fixture = DeckFixture::new();
    fixture.write("deck/presentation.yaml", "name: Empty\ntheme: ../theme\nslides: []");
    let tools = BlandTools::default();

    let refused = try_write(&fixture, &tools).unwrap_err();

    assert!(refused.contains("no slides"), "{refused}");
    assert!(tools.calls().is_empty());
}

#[test]
fn a_first_export_bills_the_master_each_layout_and_each_slide() {
    let report = write(&DeckFixture::new(), &BlandTools::default());

    assert_eq!(report.billed, billing(2, 2, 1));
}

#[test]
fn a_second_export_of_an_unchanged_presentation_makes_no_calls() {
    let fixture = DeckFixture::new();
    write(&fixture, &BlandTools::default());
    let tools = BlandTools::default();

    let report = write(&fixture, &tools);

    assert!(tools.calls().is_empty());
    assert_eq!(report.reused, 2);
    assert_eq!(report.billed, billing(0, 0, 0));
}

#[test]
fn a_theme_change_exports_the_whole_deck_again() {
    let fixture = DeckFixture::new();
    write(&fixture, &BlandTools::default());
    fixture.write("theme/theme.yaml", &THEME.replace("#4472C4", "#112233"));
    let tools = BlandTools::default();

    let report = write(&fixture, &tools);

    assert_eq!(tools.count("edit_theme"), 1);
    assert_eq!(tools.count("add_slide"), 2);
    assert_eq!(report.reused, 0);
}

#[test]
fn the_master_takes_the_themes_name_rather_than_the_blank_decks() {
    let tools = BlandTools::default();

    write(&DeckFixture::new(), &tools);

    let edits = tools.inputs("edit_slide");
    let masters: Vec<&Value> = edits.iter().filter(|input| input["target"] == "master").collect();
    assert_eq!(masters.len(), 1);
    assert_eq!(masters[0]["slide"]["name"], "Test");
    assert_eq!(tools.inputs("delete_layout").last().unwrap()["theme_name"], "Test");
}

#[test]
fn slides_export_alone_and_a_later_whole_export_adds_the_rest() {
    let fixture = DeckFixture::new();
    let (tools, whole) = (BlandTools::default(), BlandTools::default());

    let report = try_write_only(&fixture, &tools, "two").unwrap();
    let after = write(&fixture, &whole);

    assert_eq!(report.slides, 1);
    assert_eq!(layouts_added(&tools), ["Content"]);
    assert_eq!(after.reused, 1);
    assert_eq!(whole.count("add_slide"), 1);
}

#[test]
fn slides_exported_into_a_deck_rewrite_only_those_and_leave_the_rest_as_they_were() {
    let fixture = DeckFixture::new();
    write(&fixture, &BlandTools::default());
    fixture.write("deck/slides/one.yaml", "layout: cover\ntitle: Changed, but not named");
    fixture.write("deck/slides/two.yaml", "layout: content\ntitle: Changed and named");
    let (tools, whole) = (BlandTools::default(), BlandTools::default());

    let report = try_write_only(&fixture, &tools, "two").unwrap();
    write(&fixture, &whole);

    assert_eq!(report.slides, 2);
    assert_eq!(report.reused, 1);
    let log = tools.log.borrow();
    let changes: Vec<String> = log
        .iter()
        .filter(|(tool, _)| matches!(tool.as_str(), "add_slide" | "delete_slides"))
        .map(|(_, input)| input.to_string())
        .collect();
    assert_eq!(changes, [r#"{"slide_indices":[2]}"#, r#"{"layout_name":"Content"}"#]);
    assert_eq!(layouts_added(&whole), ["Cover"]);
}

#[test]
fn slides_refuse_a_deck_they_would_replace_rather_than_update() {
    for (change, message) in [
        ("edited", "edited in PowerPoint"),
        ("theme", "theme or layouts changed"),
        ("foreign", "Pintura didn't export"),
    ] {
        let fixture = DeckFixture::new();
        let file = output(&fixture);
        write(&fixture, &BlandTools::default());
        match change {
            "edited" => append(&file, b"edited in PowerPoint"),
            "theme" => fixture.write("theme/theme.yaml", &THEME.replace("#4472C4", "#112233")),
            _ => fs::remove_file(ExportManifest::path_for(&file)).unwrap(),
        }
        let before = fs::read(&file).unwrap();
        let tools = BlandTools::default();

        let refused = try_write_only(&fixture, &tools, "two").unwrap_err();

        assert!(refused.contains(message), "{refused}");
        assert!(tools.calls().is_empty());
        assert!(fs::read(&file).unwrap() == before);
    }
}

fn append(file: &Path, bytes: &[u8]) {
    let mut content = fs::read(file).unwrap();
    content.extend_from_slice(bytes);
    fs::write(file, content).unwrap();
}

#[test]
fn a_failed_save_leaves_the_previous_deck_and_manifest_alone() {
    let fixture = DeckFixture::new();
    let file = output(&fixture);
    write(&fixture, &BlandTools::default());
    let deck = fs::read(&file).unwrap();
    let manifest = fs::read(ExportManifest::path_for(&file)).unwrap();
    fixture.write("deck/slides/two.yaml", "layout: content\ntitle: Changed");
    let failing = BlandTools {
        saving: Box::new(|path| {
            fs::write(path, "half a deck").unwrap();
            Err("downloading the deck failed".to_string())
        }),
        ..Default::default()
    };

    let error = try_write(&fixture, &failing).unwrap_err();

    assert_eq!(error, "downloading the deck failed");
    assert!(fs::read(&file).unwrap() == deck);
    assert!(fs::read(ExportManifest::path_for(&file)).unwrap() == manifest);
    assert!(!Exporter::resume_path(&file).exists());
}

#[test]
fn a_deck_open_in_another_program_is_refused_before_any_call() {
    let fixture = DeckFixture::new();
    let file = output(&fixture);
    write(&fixture, &BlandTools::default());
    fixture.write("deck/slides/two.yaml", "layout: content\ntitle: Changed");
    let tools = BlandTools::default();
    let open = File::open(&file).unwrap();
    open.lock_shared().unwrap();

    let refusal = try_write(&fixture, &tools).unwrap_err();

    assert_eq!(
        refusal,
        format!(
            "can't write {}, as another program, such as PowerPoint, has it open; close it and export again",
            file.display()
        )
    );
    assert!(tools.calls().is_empty());
}

#[test]
fn a_slide_that_fails_to_load_is_refused_before_any_call() {
    let fixture = DeckFixture::new();
    fixture.write("deck/slides/two.yaml", "layout: nowhere");
    let tools = BlandTools::default();

    let refusal = try_write(&fixture, &tools).unwrap_err();

    assert!(refusal.starts_with("slide two failed to load: "), "{refusal}");
    assert!(refusal.ends_with("; fix it and export again"), "{refusal}");
    assert!(tools.calls().is_empty());
}

#[test]
fn a_picture_replaced_during_an_export_is_exported_again_next_time() {
    let png = STANDARD
        .decode(
            "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==",
        )
        .unwrap();
    let fixture = DeckFixture::new();
    let logo = fixture.path_to("deck/logo.png");
    fs::write(&logo, &png).unwrap();
    fixture.write(
        "deck/slides/two.yaml",
        "layout: content\nelements:\n  - { id: logo, picture: ../logo.png, frame: [0, 0, 10, 10] }\n",
    );
    let replacing = BlandTools {
        saving: Box::new(move |_| {
            fs::write(&logo, [&png[..], &[0]].concat()).unwrap();
            Ok(())
        }),
        ..Default::default()
    };
    write(&fixture, &replacing);
    let tools = BlandTools::default();

    let report = write(&fixture, &tools);

    assert_eq!(report.reused, 1);
    assert_eq!(tools.count("add_slide"), 1);
}

#[test]
fn a_deck_saved_in_powerpoint_since_is_set_aside_and_the_presentation_exported_afresh() {
    let fixture = DeckFixture::new();
    let file = output(&fixture);
    write(&fixture, &BlandTools::default());
    fixture.write("out/deck (edited in PowerPoint).pptx", "an earlier one");
    append(&file, b"edited in PowerPoint");
    let edited = fs::read(&file).unwrap();
    let tools = BlandTools::default();

    let report = write(&fixture, &tools);

    let aside = fixture.path_to("out/deck (edited in PowerPoint 2).pptx");
    assert_eq!(report.edited.as_ref(), Some(&aside));
    assert!(fs::read(&aside).unwrap() == edited);
    assert_eq!(fixture.read("out/deck (edited in PowerPoint).pptx"), "an earlier one\n");
    assert_eq!(tools.count("edit_theme"), 1);
    assert!(ExportManifest::read(&file).is_some());
}

#[test]
fn a_slides_hash_follows_the_bytes_of_its_pictures() {
    let folder = DeckFixture::new();
    folder.write("media/logo.png", "first");
    let slide = json!({ "id": "a", "items": [
        { "kind": "picture", "properties": { "picture": "media/logo.png" } }] });
    let before = ExportManifest::slide_hash(&slide, &folder.root);

    folder.write("media/logo.png", "second");

    assert_ne!(ExportManifest::slide_hash(&slide, &folder.root), before);
}

/// Rewrites the fixture's presentation with these as its list.
fn list_slides(fixture: &DeckFixture, slides: &[&str]) {
    let list: String = slides.iter().map(|slide| format!("  - {slide}\n")).collect();
    fixture.write(
        "deck/presentation.yaml",
        &format!("name: Test deck\ntheme: ../theme\nfields:\n  footer: Confidential\nslides:\n{list}"),
    );
}

fn sections(tools: &BlandTools) -> String {
    tools.inputs("edit_sections").last().unwrap()["sections"].to_string()
}

#[test]
fn sections_export_after_the_slides_with_the_run_before_the_first_as_powerpoints_default() {
    let tools = BlandTools::default();

    write(&DeckFixture::new(), &tools);

    assert_eq!(tools.calls().iter().rfind(|call| *call != "attach").unwrap(), "edit_sections");
    assert_eq!(
        sections(&tools),
        r#"[{"name":"Default Section","first_slide":1},{"name":"Results","first_slide":2}]"#
    );
}

#[test]
fn a_first_export_of_a_presentation_without_sections_writes_none() {
    let fixture = DeckFixture::new();
    list_slides(&fixture, &["one", "two"]);
    let tools = BlandTools::default();

    write(&fixture, &tools);

    assert_eq!(tools.count("edit_sections"), 0);
}

#[test]
fn a_renamed_section_is_written_again_on_a_second_export() {
    let fixture = DeckFixture::new();
    write(&fixture, &BlandTools::default());
    list_slides(&fixture, &["one", "section: Outlook", "two"]);
    let tools = BlandTools::default();

    write(&fixture, &tools);

    assert_eq!(
        sections(&tools),
        r#"[{"name":"Default Section","first_slide":1},{"name":"Outlook","first_slide":2}]"#
    );
}

#[test]
fn an_update_that_drops_the_sections_clears_them_from_the_deck() {
    let fixture = DeckFixture::new();
    write(&fixture, &BlandTools::default());
    list_slides(&fixture, &["one", "two"]);
    let tools = BlandTools::default();

    write(&fixture, &tools);

    assert_eq!(sections(&tools), "[]");
}

/// Tools that fail when the second slide is added.
fn failing_on_the_second_slide() -> BlandTools {
    let added = Cell::new(0);
    BlandTools {
        calling: Box::new(move |tool| {
            added.set(added.get() + usize::from(tool == "add_slide"));
            if tool == "add_slide" && added.get() == 2 {
                return Err("editide answered 500".to_string());
            }
            Ok(())
        }),
        ..Default::default()
    }
}

#[test]
fn a_failure_partway_through_saves_finished_slides_so_the_next_export_resumes_incrementally() {
    let fixture = DeckFixture::new();
    let resume = Exporter::resume_path(&output(&fixture));
    let resumed = BlandTools::default();

    let error = try_write(&fixture, &failing_on_the_second_slide()).unwrap_err();
    let saved_partial = resume.exists() && ExportManifest::path_for(&resume).exists();
    let report = write(&fixture, &resumed);

    assert_eq!(error, "editide answered 500 (partial export saved; re-run to resume)");
    assert!(saved_partial);
    assert!(!resume.exists());
    assert!(!ExportManifest::path_for(&resume).exists());
    assert_eq!(report.reused, 1);
    assert_eq!(report.billed, billing(1, 0, 0));
    assert_eq!(resumed.count("edit_theme"), 0);
    assert_eq!(resumed.count("delete_layout"), 1);
    assert_eq!(resumed.count("add_slide"), 1);
}

#[test]
fn a_resumed_export_deletes_the_blank_decks_layout_and_none_of_its_own() {
    let fixture = DeckFixture::new();
    try_write(&fixture, &failing_on_the_second_slide()).unwrap_err();
    let layouts = json!([{ "name": "Title Slide" }, { "name": "Content" }, { "name": "Cover" }]);
    let resumed = BlandTools {
        layouts: json!([{ "theme_name": "Test", "layouts": layouts }]),
        ..Default::default()
    };

    write(&fixture, &resumed);

    assert_eq!(resumed.inputs("delete_layout"), [json!({ "layout_name": "Title Slide", "theme_name": "Test" })]);
}

#[test]
fn a_slide_with_more_pictures_than_the_tools_take_is_refused_before_the_export_starts() {
    let fixture = DeckFixture::new();
    fixture.write("deck/media/a.png", "a");
    fixture.write("deck/media/b.png", "b");
    fixture.write(
        "deck/slides/two.yaml",
        &pictured_slide(&["a: ../media/a.png", "b: ../media/b.png", "again: ../media/a.png"]),
    );
    let tools = BlandTools { most_pictures: Some(1), ..Default::default() };

    let refusal = try_write(&fixture, &tools).unwrap_err();

    assert_eq!(refusal, "slide two uses 2 different pictures, and an export takes at most 1");
    assert!(tools.attached.borrow().is_empty());
}

/// A slide of small pictures, each written as `id: path`.
fn pictured_slide(pictures: &[&str]) -> String {
    let elements: String = pictures
        .iter()
        .map(|picture| {
            let (id, path) = picture.split_once(": ").unwrap();
            format!("  - {{ id: {id}, picture: {path}, frame: [0, 0, 10, 10] }}\n")
        })
        .collect();
    format!("layout: content\nelements:\n{elements}")
}

/// Four slides: the cover, two pictures on two, one on three, and a third on four.
fn pictured() -> DeckFixture {
    let fixture = DeckFixture::new();
    for name in ["a", "b", "c"] {
        fixture.write(&format!("deck/media/{name}.png"), name);
    }
    list_slides(&fixture, &["one", "two", "three", "four"]);
    fixture.write("deck/slides/two.yaml", &pictured_slide(&["a: ../media/a.png", "b: ../media/b.png"]));
    fixture.write("deck/slides/three.yaml", &pictured_slide(&["a: ../media/a.png"]));
    fixture.write("deck/slides/four.yaml", &pictured_slide(&["c: ../media/c.png"]));
    fixture
}

fn two_pictures() -> BlandTools {
    BlandTools { most_pictures: Some(2), ..Default::default() }
}

#[test]
fn a_deck_with_more_pictures_than_the_tools_take_exports_in_passes_into_one_deck() {
    let fixture = pictured();
    let tools = two_pictures();

    let report = write(&fixture, &tools);

    assert_eq!(*tools.attached.borrow(), [vec!["a.png", "b.png"], vec!["c.png"]]);
    assert_eq!(tools.count("add_slide"), 4);
    assert_eq!(tools.count("create_layout"), 2);
    assert_eq!(report.billed, billing(4, 2, 1));
    assert_eq!(report.reused, 0);
    assert_eq!(manifest_ids(&output(&fixture)), ["one", "two", "three", "four"]);
}

#[test]
fn a_deck_exported_in_passes_exports_again_only_its_changed_slides() {
    let fixture = pictured();
    write(&fixture, &two_pictures());
    let changed = |pictures: &[&str]| pictured_slide(pictures).replace("elements:", "title: Changed\nelements:");
    fixture.write("deck/slides/two.yaml", &changed(&["a: ../media/a.png", "b: ../media/b.png"]));
    fixture.write("deck/slides/four.yaml", &changed(&["c: ../media/c.png"]));
    let tools = two_pictures();

    let report = write(&fixture, &tools);

    assert_eq!(*tools.attached.borrow(), [vec!["a.png", "b.png"], vec!["c.png"]]);
    assert_eq!(tools.count("create_layout"), 0);
    assert_eq!(report.billed, billing(2, 0, 0));
    assert_eq!(report.reused, 2);
    assert_eq!(manifest_ids(&output(&fixture)), ["one", "two", "three", "four"]);
}

#[test]
fn an_export_with_a_picture_larger_than_the_tools_take_is_refused_before_it_starts() {
    let fixture = DeckFixture::new();
    fixture.write("deck/media/a.png", "a");
    fs::write(fixture.path_to("deck/media/a.png"), vec![0; 10 * 1024 * 1024 + 1]).unwrap();
    fixture.write("deck/slides/two.yaml", &pictured_slide(&["a: ../media/a.png"]));
    let tools = BlandTools::default();

    let refusal = try_write(&fixture, &tools).unwrap_err();

    assert_eq!(refusal, "picture media/a.png is over 10 MB, the most an export takes");
    assert!(tools.calls().is_empty());
}

#[test]
fn an_svg_in_two_fills_counts_as_two_pictures_against_the_tools_limit() {
    let fixture = DeckFixture::new();
    fixture.write("deck/media/icon.svg", r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"/>"#);
    let icon = |id: &str, fill: &str| {
        format!("  - {{ id: {id}, picture: ../media/icon.svg, frame: [0, 0, 10, 10], fill: {fill} }}\n")
    };
    fixture.write(
        "deck/slides/two.yaml",
        &format!("layout: content\nelements:\n{}{}", icon("a", "accent1"), icon("b", "accent2")),
    );
    let tools = BlandTools { most_pictures: Some(1), ..Default::default() };

    let refusal = try_write(&fixture, &tools).unwrap_err();

    assert_eq!(refusal, "slide two uses 2 different pictures, and an export takes at most 1");
}
