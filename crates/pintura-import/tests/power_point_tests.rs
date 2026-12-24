mod common;

use common::power_point::{changed, fixture, import, imported, map, map_example, reads, write};
use common::{TempFolder, load, repository};
use pintura_edit::{DeckDiff, DiffCommand, Differ};
use pintura_import::{DeckDiffCommand, PowerPointDeck, PowerPointMapping};
use pintura_model::{Element, Presentation, SlideSelection};
use pintura_scene::SceneBuilder;
use serde_json::{Value, json};

fn original(name: &str) -> Presentation {
    load(&repository("presentations").join(name))
}

fn against(original: &Presentation, reads: &Value) -> DeckDiff {
    DeckDiffCommand::against(original, reads, &fixture("example.pptx")).expect("a comparison").0
}

fn listing(diff: &DeckDiff) -> String {
    let mut listing = Vec::new();
    DiffCommand::write(diff, "the changes", &mut listing).expect("a listing");
    String::from_utf8(listing).expect("UTF-8")
}

/// Rewords the title of the example's second slide.
fn reword(reads: &mut Value) {
    let title = &mut reads["slides"][1]["read"]["text_elements"][0];
    title["text_component"]["paragraph_list"][0]["runs"][0]["text"] = "Financial results".into();
}

fn list(node: &mut Value) -> &mut Vec<Value> {
    node.as_array_mut().expect("a list")
}

fn slide_elements(presentation: &Presentation) -> impl Iterator<Item = &Element> {
    presentation.slides.iter().flat_map(|slide| &slide.elements)
}

#[test]
fn each_fixtures_stored_deck_imports_as_the_fixture() {
    for name in ["example", "default-theme", "balance-sheet", "board-update"] {
        let output = TempFolder::new();

        let (imported, _) = import(&output, name);
        let diff = Differ::compare(&original(name), &imported, true, None);

        let is_gap = |key: &String| DiffCommand::EXPORT_GAPS.contains(&key.as_str());
        let changed: Vec<&String> =
            diff.slides
                .iter()
                .filter(|slide| {
                    slide.status != "changed"
                        || !slide.changes.iter().all(|change| is_gap(&change.key))
                        || slide.items.iter().any(|item| {
                            item.status != "changed" || !item.changes.iter().all(|change| is_gap(&change.key))
                        })
                })
                .map(|slide| &slide.id)
                .collect();
        assert!(changed.is_empty(), "{name}: {}", listing(&diff));
    }
}

#[test]
fn a_deck_as_exported_differs_from_its_presentation_in_nothing() {
    let diff = against(&original("example"), &reads("example"));

    assert!(diff.slides.is_empty(), "{}", listing(&diff));
}

#[test]
fn a_leading_default_section_reads_as_the_slides_before_the_first_section() {
    let mapped = map_example(&TempFolder::new(), &reads("example"));

    let slides = mapped.deck["slides"].as_array().expect("slides");
    let sections: Vec<Option<&str>> = slides.iter().map(|slide| slide["section"].as_str()).collect();
    let performance = Some("Financial performance");
    assert_eq!(sections, [None, performance, performance, performance, performance, Some("Capital allocation")]);
}

#[test]
fn text_reworded_in_powerpoint_shows_on_its_slide_by_the_presentations_ids() {
    let original = original("example");
    let mut reads = reads("example");
    reword(&mut reads);

    let diff = against(&original, &reads);

    let [slide] = &diff.slides[..] else { panic!("{}", listing(&diff)) };
    assert_eq!(slide.id, original.slides[1].id);
    let [title] = &slide.items[..] else { panic!("{}", listing(&diff)) };
    assert_eq!(title.id, "title");
    let texts: Vec<Option<&str>> =
        title.changes.iter().filter(|change| change.key == "text").map(|change| change.after.as_deref()).collect();
    assert_eq!(texts, [Some("Financial results")]);
}

#[test]
fn a_box_added_in_powerpoint_shows_what_it_draws() {
    let mut reads = reads("example");
    list(&mut reads["slides"][1]["read"]["text_elements"]).push(json!({
        "id": 40, "is_placeholder": false, "position": { "left": 600, "top": 400, "z_index": 9 },
        "size": { "height": 30, "width": 200 }, "autofit": "none", "wrap_text": true,
        "text_component": { "paragraph_list": [{ "indent_level": 0, "runs": [{ "text": "Added in PowerPoint" }] }] }
    }));

    let diff = against(&original("example"), &reads);

    let [slide] = &diff.slides[..] else { panic!("{}", listing(&diff)) };
    let [added] = &slide.items[..] else { panic!("{}", listing(&diff)) };
    assert_eq!(added.status, "added");
    for (key, after) in [("text", "Added in PowerPoint"), ("frame", "[600, 400, 200, 30]")] {
        let values: Vec<Option<&str>> =
            added.changes.iter().filter(|change| change.key == key).map(|change| change.after.as_deref()).collect();
        assert_eq!(values, [Some(after)]);
    }
}

#[test]
fn a_border_the_whole_table_sets_reaches_each_cell_a_row_doesnt_override() {
    let mut reads = reads("example");
    reads["slides"][4]["read"]["table_elements"][0]["default_borders"] =
        json!({ "left": { "color": { "scheme": "lt1" }, "weight": 3, "dash_type": "solid" } });

    let presentation = imported(&TempFolder::new(), &reads);

    let scene = SceneBuilder::build(&presentation, &presentation.slides[4]).expect("a scene");
    let tables: Vec<_> = scene.items.iter().filter(|item| item.kind == "table").collect();
    let [item] = tables[..] else { panic!("{} tables", tables.len()) };
    let cells = &item.table.as_ref().expect("a table").cells;
    assert!(cells.iter().all(|cell| cell.properties.contains_key("border_left.color")));
}

#[test]
fn the_overview_counts_each_slides_changes_and_slides_narrow_the_detail() {
    let original = original("example");
    let mut reads = reads("example");
    reword(&mut reads);
    reads["slides"][1]["read"]["text_elements"][0]["position"]["left"] = json!(80.0);
    let diff = against(&original, &reads);
    let mut overview = Vec::new();

    DiffCommand::overview(&diff, "example", &mut overview).expect("an overview");
    let only = SlideSelection::parse("3").expect("a selection");
    let detail = listing(&DiffCommand::only(&diff, &original, &only).expect("slide 3"));

    let overview = String::from_utf8(overview).expect("UTF-8");
    assert!(overview.contains(&format!(" 2 {}  1 reworded, 1 moved", original.slides[1].id)), "{overview}");
    assert!(detail.contains("no changes"), "{detail}");
}

#[test]
fn a_deck_imports_with_its_slides_and_layouts() {
    let (presentation, findings) = import(&TempFolder::new(), "example");

    assert!(presentation.slides.iter().all(|slide| slide.error.is_none()));
    assert_eq!(presentation.slides.len(), 6);
    assert_eq!(presentation.theme.layouts.len(), 4);
    assert_eq!(findings, ["slide 6: a callout's tail may not point where PowerPoint draws it"]);
}

#[test]
fn elements_in_groups_nested_or_not_import_as_they_would_ungrouped() {
    let mut grouped = reads("example");
    let read = &mut grouped["slides"][5]["read"];
    let shared = read["shape_element_shape_style"].clone();
    // A group's children carry their own style in full, since the tools fold none of it into the slide's defaults.
    let mut ungrouped = |id: i64| {
        let shapes = list(&mut read["shape_elements"]);
        let mut shape = shapes.remove(shapes.iter().position(|shape| shape["id"] == id).expect("a shape"));
        let mut style = shared.clone();
        for (key, value) in shape["shape_style"].as_object().into_iter().flatten() {
            style[key] = value.clone();
        }
        shape["shape_style"] = style;
        shape
    };
    let (brace, arrow) = (ungrouped(4), ungrouped(5));
    read["group_elements"] = json!([{
        "id": 90, "shape_elements": [brace], "group_elements": [{ "id": 91, "shape_elements": [arrow] }]
    }]);

    let expected = imported(&TempFolder::new(), &reads("example"));
    let actual = imported(&TempFolder::new(), &grouped);

    let diff = Differ::compare(&expected, &actual, true, None);
    assert!(diff.slides.is_empty(), "{}", listing(&diff));
}

#[test]
fn an_arc_imports_with_its_frame_its_angles_in_degrees_and_its_arrowheads() {
    let mut reads = reads("example");
    list(&mut reads["slides"][5]["read"]["shape_elements"]).push(json!({
        "id": 77, "position": { "left": 100, "top": 120, "z_index": 40 }, "size": { "width": 300, "height": 300 },
        "shape_type": "arc", "shape_adjustments": { "start_angle": 0.75, "end_angle": 0.125 },
        "shape_style": {
            "border_color": { "scheme": "accent1" }, "border_weight": 2, "fill": "transparent",
            "head_arrow": "none", "tail_arrow": "triangle"
        }
    }));

    let presentation = imported(&TempFolder::new(), &reads);

    let arcs: Vec<&Element> = slide_elements(&presentation).filter(|element| element.kind == "arc").collect();
    let [arc] = arcs[..] else { panic!("{} arcs", arcs.len()) };
    assert_eq!(arc.frame.as_ref().expect("a frame").rect, [100.0, 120.0, 300.0, 300.0]);
    assert_eq!(arc.arc.as_deref(), Some(&[270.0, 45.0][..]));
    assert_eq!(arc.start, None);
    assert_eq!(arc.end.as_deref(), Some("triangle"));
    assert_eq!(arc.stroke.as_ref().expect("a stroke").width, Some(2.0));
}

#[test]
fn a_slant_imports_in_points_and_the_default_slant_states_none() {
    let mut reads = reads("example");
    for (id, kind, slant) in [(77, "parallelogram", 0.25), (78, "trapezoid", 0.5), (79, "parallelogram", 0.125)] {
        list(&mut reads["slides"][5]["read"]["shape_elements"]).push(json!({
            "id": id, "position": { "left": 100, "top": id, "z_index": id }, "size": { "width": 200, "height": 100 },
            "shape_type": kind, "shape_adjustments": { "slant": slant },
            "shape_style": { "fill": { "scheme": "accent1" } }
        }));
    }

    let presentation = imported(&TempFolder::new(), &reads);

    let slants: Vec<Option<f64>> = slide_elements(&presentation)
        .filter(|element| matches!(element.shape.as_deref(), Some("parallelogram" | "trapezoid")))
        .map(|element| element.adjust.as_ref()?.get("slant").copied())
        .collect();
    assert_eq!(slants, [Some(50.0), Some(50.0), None]);
}

#[test]
fn each_layout_keeps_the_shapes_it_shows_with_a_picture_copied_once() {
    let output = TempFolder::new();

    let (presentation, _) = import(&output, "example");

    let ids: Vec<&String> = presentation.theme.layouts["content"].elements.iter().map(|own| &own.id).collect();
    assert_eq!(ids, ["slide-number", "picture-1", "line-1", "text-1"]);
    // The layouts show one logo, and the cover a white one.
    assert_eq!(output.names("imported/theme/media").len(), 2);
}

#[test]
fn a_deck_takes_the_layouts_its_slides_use_and_a_theme_alone_takes_them_all() {
    let output = TempFolder::new();
    let mut reads = reads("example");
    let mut unused = reads["layouts"][1].clone();
    unused["id"] = 99.into();
    unused["name"] = "Unused".into();
    unused["slides"] = json!([]);
    list(&mut reads["layouts"]).push(unused);
    let mapped = |folder: &str, whole_theme: bool| {
        PowerPointMapping::map(&reads, &fixture("example.pptx"), &output.path_to(folder), whole_theme)
            .expect("the reads map")
    };
    let layouts = |mapped: &PowerPointDeck| -> Vec<String> {
        let layouts = mapped.deck["layouts"].as_array().expect("layouts");
        layouts.iter().map(|layout| layout["id"].as_str().expect("an id").to_string()).collect()
    };

    let deck = mapped("deck", false);
    let theme = mapped("theme", true);

    assert_eq!(layouts(&deck), ["comparison", "content", "cover", "section"]);
    assert_eq!(layouts(&theme), ["comparison", "content", "cover", "section", "unused"]);
}

#[test]
fn the_masters_shapes_go_on_every_layout_behind_its_own() {
    let output = TempFolder::new();
    let picture = concat!(
        r#"<p:pic><p:nvPicPr><p:cNvPr id="901" name="Master logo" /><p:cNvPicPr /><p:nvPr /></p:nvPicPr><p:blipFill>"#,
        r#"<a:blip xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" "#,
        r#"r:embed="RMasterLogo" /><a:stretch><a:fillRect /></a:stretch></p:blipFill><p:spPr><a:xfrm>"#,
        r#"<a:off x="0" y="0" /><a:ext cx="812800" cy="304800" /></a:xfrm><a:prstGeom prst="rect" /></p:spPr></p:pic>"#,
        "</p:spTree>"
    );
    let relationship = concat!(
        r#"<Relationship Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" "#,
        r#"Target="/ppt/media/image2.png" Id="RMasterLogo" /></Relationships>"#
    );
    let deck = changed(
        &output,
        &[
            ("ppt/slideMasters/slideMaster1.xml", &|xml| xml.replace("</p:spTree>", picture)),
            ("ppt/slideMasters/_rels/slideMaster1.xml.rels", &|xml| xml.replace("</Relationships>", relationship)),
        ],
    );
    let mut reads = reads("example");
    reads["master"]["shape_elements"] = json!([{
        "id": 900, "name": "Master band", "is_placeholder": false, "position": { "left": 0, "top": 0, "z_index": 5 },
        "size": { "height": 20, "width": 960 },
        "shape_style": { "border_color": "transparent", "border_weight": 0, "fill": { "scheme": "accent2" } }
    }]);
    reads["master"]["picture_elements"] = json!([
        { "id": 901, "position": { "left": 0, "top": 0, "z_index": 6 }, "size": { "height": 24, "width": 64 } }
    ]);
    for layout in list(&mut reads["layouts"]) {
        let read = &mut layout["read"];
        if !read["shape_elements"].is_array() {
            read["shape_elements"] = json!([]);
        }
        list(&mut read["shape_elements"]).insert(
            0,
            json!({
                "name": "Master band", "lock_source": "master", "is_placeholder": false,
                "position": { "left": 0, "top": 0, "z_index": -1 }, "size": { "height": 20, "width": 960 }
            }),
        );
    }

    let mapped = map(&output, &reads, &deck);
    write(&output, &mapped);
    let presentation = load(&output.path_to("imported"));

    let rect = |element: &Element| element.frame.as_ref().map(|frame| frame.rect.clone()).unwrap_or_default();
    for layout in presentation.theme.layouts.values() {
        let kinds: Vec<&String> = layout.elements.iter().take(2).map(|element| &element.kind).collect();
        assert_eq!(kinds, ["shape", "picture"], "{}", layout.id);
        assert_eq!(rect(&layout.elements[0]), [0.0, 0.0, 960.0, 20.0]);
        let bands = layout.elements.iter().filter(|element| element.kind == "shape" && rect(element)[3] == 20.0);
        assert_eq!(bands.count(), 1);
    }
    assert!(!mapped.findings.iter().any(|finding| finding.contains("picture is left out")), "{:?}", mapped.findings);
}

#[test]
fn a_pictures_border_and_shadow_come_back_and_an_inner_shadow_or_a_glow_with_a_finding() {
    let output = TempFolder::new();
    let mut reads = reads("example");
    for layout in list(&mut reads["layouts"]).iter_mut().filter(|layout| layout["name"] != "Cover") {
        for picture in layout["read"]["picture_elements"].as_array_mut().into_iter().flatten() {
            picture["shape_style"] = json!({
                "border_color": { "scheme": "accent2" }, "border_weight": 2, "border_dash_type": "dot",
                "effects": { "shadow": {
                    "color": { "rgb": "#000000", "alpha": 50 }, "blur": 8, "distance": 5, "angle": 135
                } }
            });
        }
    }
    let shapes = list(&mut reads["slides"][5]["read"]["shape_elements"]);
    shapes.iter_mut().find(|shape| shape["id"] == 4).expect("a shape")["shape_style"] = json!({
        "effects": {
            "shadow": { "color": { "scheme": "dk1" }, "inner": true },
            "glow": { "color": { "scheme": "accent1" }, "radius": 4 }
        }
    });

    let mapped = map_example(&output, &reads);
    write(&output, &mapped);
    let presentation = load(&output.path_to("imported"));

    let pictures: Vec<&Element> =
        presentation.theme.layouts["content"].elements.iter().filter(|element| element.kind == "picture").collect();
    let [logo] = pictures[..] else { panic!("{} pictures", pictures.len()) };
    let stroke = logo.stroke.as_ref().expect("a stroke");
    let color = stroke.color.as_ref().expect("a color");
    assert_eq!(
        (color.theme.as_deref(), stroke.width, stroke.dash.as_deref()),
        (Some("accent2"), Some(2.0), Some("dot"))
    );
    let shadow = logo.shadow.as_ref().expect("a shadow");
    assert_eq!(shadow.color.as_ref().expect("a color").hex.as_deref(), Some("#000000"));
    assert_eq!(
        (shadow.opacity, shadow.blur, shadow.distance, shadow.angle),
        (Some(50.0), Some(8.0), Some(5.0), Some(135.0))
    );
    for ending in [
        "an inner shadow has no match in the format and is left out",
        "a glow has no match in the format and is left out",
    ] {
        assert!(mapped.findings.iter().any(|finding| finding.ends_with(ending)), "{:?}", mapped.findings);
    }
}

#[test]
fn a_placeholder_of_one_line_stays_a_placeholder_named_for_its_prompt() {
    let (presentation, _) = import(&TempFolder::new(), "example");

    let layouts = &presentation.theme.layouts;
    assert_eq!(layouts["cover"].placeholders.keys().collect::<Vec<&String>>(), ["kicker", "subtitle"]);
    assert_eq!(layouts["comparison"].placeholders["right_heading"].style.as_deref(), Some("left_heading"));
}
