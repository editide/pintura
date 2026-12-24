mod common;

use common::{DeckFixture, Images, STYLES, THEME, TempFolder};
use pintura_model::model::{NumberFormat, repository};
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::symlink;

#[test]
fn an_unknown_key_names_the_file_the_line_and_the_topic() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Results\nelements:\n  - id: note\n    text: Hello\n    frame: [40, 100, 200, 40]\n    colour: accent1\n",
    );
    let err = deck.error("two");
    assert_eq!(
        err.to_string(),
        "unknown key colour in deck/slides/two.yaml:7; see pintura --docs slides"
    );
}

#[test]
fn an_unknown_key_on_a_shape_points_to_the_shapes_topic() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\nelements:\n  - id: box\n    shape: rectangle\n    frame: [40, 100, 200, 40]\n    radius: 4\n",
    );
    let err = deck.error("two");
    assert_eq!(err.topic, "shapes");
    assert_eq!(err.origin.line, 6);
}

#[test]
fn an_unknown_key_in_the_theme_stops_the_whole_presentation() {
    let deck = DeckFixture::new();
    deck.write("theme/styles.yaml", &format!("{STYLES}\nlegend_position: bottom"));
    let err = deck.try_load().unwrap_err();
    assert!(err
        .to_string()
        .starts_with("unknown key legend_position in theme/styles.yaml:"));
    assert_eq!(err.topic, "styles");
}

#[test]
fn elements_are_drawn_by_layouts_never_by_the_theme() {
    let deck = DeckFixture::new();
    deck.write(
        "theme/theme.yaml",
        &format!("{THEME}\nelements:\n  - id: rule\n    line: {{ from: [40, 90], to: [920, 90] }}"),
    );
    let themed = deck.try_load().unwrap_err();
    assert!(themed
        .to_string()
        .starts_with("unknown key elements in theme/theme.yaml:"));

    deck.write("theme/theme.yaml", THEME);
    deck.write("theme/layouts/cover.yaml", "name: Cover\ntheme_elements: false");
    let switched = deck.try_load().unwrap_err();
    assert!(switched
        .to_string()
        .starts_with("unknown key theme_elements in theme/layouts/cover.yaml:2"));
}

#[test]
fn a_styles_levels_take_only_bullets_and_indents_and_only_the_themes_levels() {
    let deck = DeckFixture::new();
    let with_style = |style: &str| STYLES.replace("  negative:", &format!("  {style}\n  negative:"));

    deck.write(
        "theme/styles.yaml",
        &with_style("pros: { levels: { 1: { bullet: \"+\", size: 12 } } }"),
    );
    let size = deck.try_load().unwrap_err();
    assert!(size
        .to_string()
        .starts_with("unknown key size in theme/styles.yaml:26"));

    deck.write(
        "theme/styles.yaml",
        &with_style("pros: { levels: { 3: { bullet: \"+\" } } }"),
    );
    let deeper = deck.try_load().unwrap_err();
    assert!(deeper
        .to_string()
        .starts_with("the theme's text has levels 1 to 2 in theme/styles.yaml:26"));
}

#[test]
fn unquoted_markup_starting_with_a_bracket_asks_for_quotes() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\nelements:\n  - id: note\n    text: [$4.4B]{.emphasis} of income\n    frame: [40, 100, 200, 40]\n",
    );
    let err = deck.error("two");
    assert!(err
        .problem
        .ends_with("quote text starting with [ or {, or write it as a block scalar (|)"));
}

#[test]
fn text_yaml_read_as_a_list_asks_for_quotes() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\nelements:\n  - id: note\n    text: [Draft]\n    frame: [40, 100, 200, 40]\n",
    );
    let err = deck.error("two");
    assert!(err.problem.contains("quote text starting with [ or {"));
    assert_eq!(err.origin.line, 4);
}

#[test]
fn a_markup_error_names_its_line_within_a_block() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\nelements:\n  - id: note\n    frame: content\n    text: |\n      - one\n         - three spaces\n",
    );
    let err = deck.error("two");
    assert_eq!(
        err.to_string(),
        "bullets indent two spaces per level in deck/slides/two.yaml:7; see pintura --docs text"
    );
}

#[test]
fn a_broken_slide_keeps_its_error_and_the_others_load() {
    let deck = DeckFixture::new();
    deck.write("deck/slides/two.yaml", "layout: missing");
    let pres = deck.load();
    assert!(pres.slides[0].error.is_none());
    assert_eq!(
        pres.slides[1].error.as_ref().unwrap().to_string(),
        "unknown layout missing; the theme's layouts are content, cover in deck/slides/two.yaml:1; see pintura --docs layouts"
    );
}

#[test]
fn a_frame_naming_an_area_takes_the_layouts_rectangle_over_the_themes() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/one.yaml",
        "layout: cover\nelements:\n  - id: note\n    text: Hello\n    frame: left\n",
    );
    let pres = deck.load();
    let note = &pres.slides[0].elements[0];
    let frame = note.frame.as_ref().unwrap();
    assert_eq!(frame.area.as_deref(), Some("left"));
    assert_eq!(frame.rect, vec![60.0, 340.0, 400.0, 100.0]);
}

#[test]
fn an_unknown_area_lists_the_ones_there_are() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\nelements:\n  - id: note\n    text: Hello\n    frame: right\n",
    );
    let err = deck.error("two");
    assert_eq!(err.problem, "unknown area right; areas here are content, left");
}

#[test]
fn an_undefined_field_is_an_error_naming_presentation_fields() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Board update, ${date}\n",
    );
    let err = deck.error("two");
    assert_eq!(
        err.problem,
        "unknown field date; define it in presentation.yaml fields"
    );
    assert_eq!(err.topic, "presentations");
}

#[test]
fn the_themes_shrink_threshold_is_a_percent() {
    let deck = DeckFixture::new();
    deck.write("theme/theme.yaml", &format!("{THEME}\n\nchecks: {{ shrink: 0.7 }}"));
    let valid = deck.load();
    assert_eq!(valid.theme.checks.shrink, Some(0.7));

    deck.write("theme/theme.yaml", &format!("{THEME}\n\nchecks: {{ shrink: 170 }}"));
    let err = deck.error("two");
    assert_eq!(
        err.problem,
        "shrink is a percent, more than 0 and at most 100"
    );
    assert_eq!(err.topic, "checks");
}

#[test]
fn a_placeholder_the_layout_lacks_is_an_error() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\nplaceholders:\n  subtitle: Hello\n",
    );
    let err = deck.error("two");
    assert_eq!(
        err.problem,
        "unknown placeholder subtitle; layout content has none"
    );
}

#[test]
fn an_elements_entry_naming_what_the_slide_doesnt_write_is_an_error() {
    for (name, problem) in [
        (
            "subtitle",
            "subtitle isn't the title or a placeholder this slide writes: title",
        ),
        (
            "missing",
            "missing isn't the title or a placeholder this slide writes: title",
        ),
    ] {
        let deck = DeckFixture::new();
        deck.write(
            "deck/slides/one.yaml",
            &format!("layout: cover\ntitle: Hello\nelements:\n  - {name}\n"),
        );
        let err = deck.error("one");
        assert_eq!(err.problem, problem);
        assert_eq!(err.origin.to_string(), "deck/slides/one.yaml:4 elements[1]");
    }
}

#[test]
fn an_elements_entry_naming_the_title_twice_is_an_error() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/one.yaml",
        "layout: cover\ntitle: Hello\nelements:\n  - title\n  - title\n",
    );
    let err = deck.error("one");
    assert_eq!(err.problem, "title is placed twice");
}

#[test]
fn a_layouts_elements_take_no_entry_naming_the_title() {
    let deck = DeckFixture::new();
    deck.write(
        "theme/layouts/cover.yaml",
        "name: Cover\ntitle: { frame: [60, 190, 840, 90], color: light1 }\nelements:\n  - title\n",
    );
    let err = deck.error("one");
    assert_eq!(err.problem, "elements[1] must be a map of keys");
}

#[test]
fn a_slide_element_reusing_a_layout_elements_id_is_an_error() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\nelements:\n  - id: page\n    text: Hello\n    frame: content\n",
    );
    let err = deck.error("two");
    assert_eq!(err.problem, "duplicate id page, already used by layout content");
}

#[test]
fn a_line_with_a_frame_is_told_to_use_endpoints() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\nelements:\n  - id: rule\n    line: { from: [40, 88], to: [920, 88] }\n    frame: [40, 88, 880, 0]\n",
    );
    let err = deck.error("two");
    assert!(err.problem.starts_with("a line has no frame"));
    assert_eq!(err.topic, "shapes");
}

#[test]
fn an_arc_needs_a_frame_and_two_different_angles_on_the_turn() {
    let deck = DeckFixture::new();
    let error = |arc: &str| {
        deck.write(
            "deck/slides/two.yaml",
            &format!("layout: content\nelements:\n  - id: loop\n{arc}\n"),
        );
        deck.error("two")
    };

    let unframed = error("    arc: { from: 200, to: 290 }");
    let closed = error("    arc: { from: 90, to: 90 }\n    frame: [100, 100, 300, 300]");
    let past = error("    arc: { from: 0, to: 360 }\n    frame: [100, 100, 300, 300]");

    assert_eq!(unframed.problem, "element loop needs a frame");
    assert_eq!(closed.problem, "an arc's from and to are different angles");
    assert_eq!(
        past.problem,
        "an arc's angles are degrees clockwise from the right, from 0 up to 360"
    );
    assert_eq!(past.topic, "shapes");
}

#[test]
fn a_direction_on_a_shape_without_one_is_an_error() {
    let deck = DeckFixture::new();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\nelements:\n  - id: box\n    shape: rectangle\n    direction: right\n    frame: content\n",
    );
    let err = deck.error("two");
    assert_eq!(err.problem, "a rectangle has no direction");
}

#[test]
fn a_missing_theme_color_is_named() {
    let deck = DeckFixture::new();
    deck.write(
        "theme/theme.yaml",
        &THEME.replace("  accent6: \"#70AD47\"\n", ""),
    );
    let err = deck.try_load().unwrap_err();
    assert_eq!(
        err.problem,
        "colors needs all twelve theme colors, and accent6 is missing"
    );
    assert_eq!(err.topic, "colors");
}

#[test]
fn invalid_yaml_names_the_line() {
    let deck = DeckFixture::new();
    deck.write("deck/slides/two.yaml", "layout: content\ntitle: [unclosed");
    let err = deck.error("two");
    assert!(err.to_string().starts_with("invalid YAML"));
    assert_eq!(err.origin.file, "deck/slides/two.yaml");
}

#[test]
fn sections_group_the_slides_after_them() {
    let deck = DeckFixture::new();
    let pres = deck.load();
    let names: Vec<Option<&str>> = pres.sections.iter().map(|s| s.name.as_deref()).collect();
    assert_eq!(names, vec![None, Some("Results")]);
    assert_eq!(pres.slides[1].section.as_deref(), Some("Results"));
    assert_eq!(pres.slides[1].number, 2);
}

fn note(text: &str, extra: &str) -> String {
    format!("layout: content\nelements:\n  - id: note\n    text: \"{text}\"\n    frame: [40, 100, 200, 40]{extra}")
}

fn cropped(deck: &DeckFixture, ext: &str, image: &[u8], crop: &str) {
    deck.folder.write_bytes(&format!("deck/media/photo.{ext}"), image);
    deck.write(
        "deck/slides/two.yaml",
        &format!("layout: content\nelements:\n  - id: photo\n    picture: ../media/photo.{ext}\n    crop: {crop}\n    frame: [40, 100, 300, 200]"),
    );
}

#[test]
fn a_crop_trimming_part_of_each_edge_loads() {
    let deck = DeckFixture::new();
    cropped(&deck, "png", &Images::png(600, 400), "[100, 50, 100, 50]");
    let pres = deck.load();
    assert!(pres.slides.iter().all(|s| s.error.is_none()));
}

#[test]
fn a_picture_can_come_from_a_folder_shared_beside_the_presentation() {
    let deck = DeckFixture::new();
    deck.write(
        "assets/logo.svg",
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"10\"/>",
    );
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\nelements:\n  - id: logo\n    picture: ../../assets/logo.svg\n    frame: [40, 100, 40, 40]\n",
    );
    let pres = deck.load();
    assert!(pres.slides.iter().all(|s| s.error.is_none()));
}

#[test]
fn a_picture_from_a_folder_beside_the_presentation_loads() {
    let deck = DeckFixture::new();
    deck.write("shared/logo.png", "logo");
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\nelements:\n  - { id: logo, picture: ../../shared/logo.png, frame: [0, 0, 10, 10] }\n",
    );
    let pres = deck.load();
    let two = pres.slides.iter().find(|s| s.id == "two").unwrap();
    assert_eq!(two.elements.len(), 1);
    let logo = deck.folder.path_to("shared").join("logo.png");
    assert_eq!(two.elements[0].picture_path.as_deref(), logo.to_str());
}

#[test]
fn a_picture_that_isnt_an_image_is_refused() {
    let deck = DeckFixture::new();
    deck.write("deck/media/notes.txt", "notes");
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\nelements:\n  - { id: notes, picture: ../media/notes.txt, frame: [0, 0, 10, 10] }\n",
    );
    let err = deck.error("two").to_string();
    assert!(err.starts_with("../media/notes.txt isn't a picture"), "{err}");
}

#[cfg(unix)]
#[test]
fn a_link_named_like_a_picture_to_a_file_that_isnt_one_is_refused() {
    let deck = DeckFixture::new();
    deck.write("elsewhere/key", "not a picture");
    fs::create_dir_all(deck.folder.path_to("deck/media")).unwrap();
    symlink(deck.folder.path_to("elsewhere/key"), deck.folder.path_to("deck/media/logo.png")).unwrap();
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\nelements:\n  - { id: logo, picture: ../media/logo.png, frame: [0, 0, 10, 10] }\n",
    );
    let err = deck.error("two").to_string();
    assert!(err.starts_with("../media/logo.png isn't a picture"), "{err}");
}

#[test]
fn a_fill_on_a_picture_that_isnt_an_svg_is_refused() {
    let deck = DeckFixture::new();
    deck.write("deck/media/photo.png", "not read");
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\nelements:\n  - { id: photo, picture: ../media/photo.png, frame: [0, 0, 24, 24], fill: accent1 }\n",
    );
    assert_eq!(
        deck.error("two").problem,
        "fill recolors an SVG picture, and ../media/photo.png isn't one"
    );
}

#[test]
fn a_chart_or_table_reading_a_file_that_isnt_a_csv_is_refused() {
    let charted = DeckFixture::new();
    charted.write("deck/charts/figures.txt", "segment,2025\nSpace,4086");
    charted.chart("type: clustered_column\ndata: figures.txt", None);
    let tabled = DeckFixture::new();
    tabled.write("deck/tables/figures.txt", "segment,2025\nSpace,4086");
    tabled.table("data: figures.txt\nheader_rows: 1", None);
    for err in [charted.error("chart"), tabled.error("table")] {
        assert!(err.to_string().starts_with("figures.txt isn't a CSV file"), "{err}");
    }
}

#[test]
fn a_chart_or_table_named_by_a_path_rather_than_a_stem_is_refused() {
    let deck = DeckFixture::new();
    deck.write("outside/revenue.yaml", "type: clustered_column\ndata: revenue.csv");
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\nelements:\n  - { id: chart, chart: ../../outside/revenue, frame: left }\n",
    );
    let err = deck.error("two").to_string();
    assert!(err.starts_with("name a chart by its file's stem in charts/"), "{err}");
}

#[test]
fn a_repository_is_a_git_folder_with_a_head_or_a_git_file_never_an_empty_git_folder() {
    for (marker, expected) in [
        (None, None),
        (Some("a/.git/HEAD"), Some("a")),
        (Some("a/.git"), Some("a")),
    ] {
        let folder = TempFolder::new();
        fs::create_dir_all(folder.path_to("a/.git")).unwrap();
        fs::create_dir_all(folder.path_to("a/b/deck")).unwrap();
        if let Some(m) = marker {
            fs::remove_dir(folder.path_to("a/.git")).unwrap();
            folder.write(m, "ref: refs/heads/main");
        }
        let found = repository(&folder.path_to("a/b/deck"));
        assert_eq!(found, expected.map(|e| folder.path_to(e)));
    }
}

#[test]
fn malformed_inputs_produce_expected_load_errors_without_panicking() {
    let check = |write: &dyn Fn(&DeckFixture, &TempFolder), expected: Option<&str>| {
        let deck = DeckFixture::new();
        let elsewhere = TempFolder::new();
        write(&deck, &elsewhere);
        let res = deck.try_load();
        match (res, expected) {
            (Err(err), Some(prob)) => assert!(
                err.to_string().contains(prob),
                "expected '{prob}' in '{err}'"
            ),
            (Err(err), None) => panic!("unexpected error: {err}"),
            (Ok(pres), None) => {
                let errs: Vec<_> = pres
                    .slides
                    .iter()
                    .filter_map(|s| s.error.as_ref())
                    .collect();
                assert!(errs.is_empty(), "unexpected slide errors: {errs:?}");
            }
            (Ok(pres), Some(prob)) => {
                let errs: Vec<String> = pres
                    .slides
                    .iter()
                    .filter_map(|s| s.error.as_ref().map(|e| e.to_string()))
                    .collect();
                assert_eq!(errs.len(), 1, "expected 1 error containing '{prob}', got {errs:?}");
                assert!(
                    errs[0].contains(prob),
                    "expected '{prob}' in '{}'",
                    errs[0]
                );
            }
        }
    };

    check(
        &|d, _| d.write("deck/slides/two.yaml", &note("Hi", "").replace("[40,", "[NaN,")),
        Some("must be a number"),
    );
    check(
        &|d, _| d.write("deck/slides/two.yaml", &note("Hi", "").replace("[40,", "[1e400,")),
        Some("must be a number"),
    );
    check(
        &|d, _| {
            d.chart(
                "type: clustered_column\ndata: revenue.csv",
                Some("segment,2024,2025\nSpace,nan,4086\nAI,2620,1"),
            )
        },
        Some("isn't a plain number"),
    );
    check(
        &|d, _| {
            d.table(
                "data: results.csv\nstyle: plain\ncolumns:\n  - {}\n  - { format: billions }",
                Some("segment,2024\nSpace,NaN\nAI,1e22"),
            )
        },
        None,
    );
    check(
        &|d, _| {
            d.write(
                "theme/styles.yaml",
                &STYLES.replace("decimals: 1", "decimals: -1"),
            )
        },
        Some("decimals must be a whole number from 0 to 15"),
    );
    check(
        &|d, _| d.write("deck/slides/two.yaml", &note("99999999999. Hi", "")),
        None,
    );
    check(
        &|d, _| {
            d.write(
                "deck/slides/two.yaml",
                &note("Hi", "\n    color: accent1 lighter 99999999999"),
            )
        },
        Some("not a color"),
    );
    check(
        &|d, _| {
            d.chart(
                "type: line\ndata: revenue.csv\ncategory_axis: { step: 99999999999 days }",
                Some("date,value\n2025-01-01,1\n2025-02-01,2"),
            )
        },
        Some("step is a time"),
    );
    check(
        &|d, _| d.write("deck/slides/two.yaml", &note("[Hi]{size=NaN}", "")),
        Some("span size"),
    );
    check(
        &|d, _| {
            d.write(
                "deck/slides/two.yaml",
                "layout: content\nelements:\n  - id: box\n    shape: rectangle\n    frame: [40, 100, 200, 40]\n    stroke: { width: -1 }",
            )
        },
        Some("width must be 0 or more"),
    );
    check(
        &|d, _| {
            d.write("deck/pictures/icon.svg", "<svg><path></svg>");
            d.write(
                "deck/slides/two.yaml",
                "layout: content\nelements:\n  - id: icon\n    picture: ../pictures/icon.svg\n    fill: accent1\n    frame: [40, 100, 40, 40]",
            );
        },
        Some("isn't well-formed SVG"),
    );
    check(
        &|d, e| {
            e.write("private.png", "secret");
            d.write(
                "deck/slides/two.yaml",
                &format!(
                    "layout: content\nelements:\n  - id: leak\n    picture: {}\n    frame: [40, 100, 40, 40]",
                    e.path_str("private.png")
                ),
            );
        },
        Some("outside the presentation"),
    );
    #[cfg(unix)]
    check(
        &|d, e| {
            e.write("private.png", "secret");
            fs::create_dir_all(d.folder.path_to("deck/pictures")).unwrap();
            symlink(
                e.path_to("private.png"),
                d.folder.path_to("deck/pictures/leak.png"),
            )
            .unwrap();
            d.write(
                "deck/slides/two.yaml",
                "layout: content\nelements:\n  - id: leak\n    picture: ../pictures/leak.png\n    frame: [40, 100, 40, 40]",
            );
        },
        Some("outside the presentation"),
    );
    check(
        &|d, _| d.write("deck/slides/two.yaml", &note("[Hi](javascript:alert(1))", "")),
        Some("a link is http"),
    );
    check(
        &|d, _| {
            d.folder
                .write_bytes("deck/media/logo.png", &Images::png(10, 10));
            d.write(
                "deck/slides/two.yaml",
                "layout: content\nelements:\n  - id: logo\n    picture: ../media/logo.png\n    link: javascript:alert(1)\n    frame: [40, 100, 40, 40]",
            );
        },
        Some("a link is http"),
    );
    check(
        &|d, _| {
            d.write("deck/notes.txt", "secret");
            d.write(
                "deck/slides/two.yaml",
                "layout: content\nelements:\n  - id: leak\n    picture: ../notes.txt\n    frame: [40, 100, 40, 40]",
            );
        },
        Some("isn't a picture"),
    );
    check(
        &|d, _| cropped(d, "png", &Images::png(600, 400), "[300, 0, 400, 0]"),
        Some("crop trims 700 of photo.png's 600 pixels across"),
    );
    check(
        &|d, _| cropped(d, "jpg", &Images::jpeg(600, 400), "[0, 100, 0, 300]"),
        Some("crop trims 400 of photo.jpg's 400 pixels down"),
    );
    check(
        &|d, _| cropped(d, "gif", &Images::gif(600, 400), "[600, 0, 0, 0]"),
        Some("of photo.gif's 600 pixels across"),
    );
    check(
        &|d, _| cropped(d, "webp", &Images::webp(600, 400), "[0, 0, 601, 0]"),
        Some("of photo.webp's 600 pixels across"),
    );
    check(
        &|d, _| {
            cropped(
                d,
                "svg",
                b"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 60 40\"/>",
                "[0, 20, 0, 20]",
            )
        },
        Some("of photo.svg's 40 pixels down"),
    );
    check(
        &|d, _| cropped(d, "png", &Images::png(600, 400), "[-10, 0, 0, 0]"),
        Some("crop trims [left, top, right, bottom] pixels from the image's edges, each 0 or more"),
    );
}

#[test]
fn a_format_groups_any_number_of_digits() {
    assert_eq!(NumberFormat::default().spell(1e19), "10,000,000,000,000,000,000");
}

#[test]
fn a_format_supports_custom_thousands_and_decimal_separators() {
    let deck = DeckFixture::new();
    let styles = STYLES.replace(
        "  long_date: { date: \"MMMM D, YYYY\" }",
        "  long_date: { date: \"MMMM D, YYYY\" }\n  count_es: { decimals: 0, separator: \".\" }\n  euros: { decimals: 2, separator: \".\", decimal: \",\", suffix: \" €\" }\n  year: { decimals: 0, separator: false }\n  space_sep: { decimals: 1, separator: \" \", decimal: \",\" }",
    );
    deck.write("theme/styles.yaml", &styles);
    let formats = deck.load().theme.styles.formats;
    assert_eq!(formats["count_es"].spell(20500.0), "20.500");
    assert_eq!(formats["euros"].spell(1234567.89), "1.234.567,89 €");
    assert_eq!(formats["euros"].spell(-1234.5), "(1.234,50 €)");
    assert_eq!(formats["year"].spell(2026.0), "2026");
    assert_eq!(formats["space_sep"].spell(12345.6), "12 345,6");
}
