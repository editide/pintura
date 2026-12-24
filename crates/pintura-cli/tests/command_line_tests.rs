mod common;

use common::{DeckFixture, TempFolder, repo_root};
use pintura_cli::{
    AccountCommand, CommandLineOptions, Documentation, HeadlessCommand, HeadlessRunner,
    PresentationDiscovery, TOPICS,
};
use pintura_scene::SceneBuilder;

#[test]
fn element_takes_a_slide_and_an_id() {
    let options =
        CommandLineOptions::parse(&["deck", "--element", "revenue", "takeaway", "--json"]).unwrap();

    assert_eq!(options.root.as_deref(), Some("deck"));
    assert_eq!(options.command, Some(HeadlessCommand::Element));
    assert_eq!(options.slide.as_deref(), Some("revenue"));
    assert_eq!(options.element.as_deref(), Some("takeaway"));
    assert!(options.json);
}

#[test]
fn options_parse_into_what_they_name() {
    let cases = [
        (
            "--check --json",
            Some(HeadlessCommand::Check),
            None,
            None,
            true,
            false,
        ),
        (
            "deck --comments --json",
            Some(HeadlessCommand::Comments),
            None,
            None,
            true,
            false,
        ),
        (
            "deck --screenshot all --output sheet.png",
            Some(HeadlessCommand::Screenshot),
            Some("all"),
            Some("sheet.png"),
            false,
            false,
        ),
        (
            "deck --port 5000 --no-open",
            None,
            None,
            None,
            false,
            true,
        ),
    ];

    for (arguments, command, slide, output, json, no_open) in cases {
        let args: Vec<&str> = arguments.split(' ').collect();
        let options = CommandLineOptions::parse(&args).unwrap();
        assert_eq!(options.command, command);
        assert_eq!(options.slide.as_deref(), slide);
        assert_eq!(options.output.as_deref(), output);
        assert_eq!(options.json, json);
        assert_eq!(options.no_open, no_open);
    }
}

#[test]
fn slides_narrow_an_export_an_import_a_check_a_diff_or_the_comments() {
    let export =
        CommandLineOptions::parse(&["deck", "--export", "out.pptx", "--slides", "cover,3-4"])
            .unwrap();
    let import =
        CommandLineOptions::parse(&["--import", "deck.pptx", "out", "--slides", "2"]).unwrap();
    let check = CommandLineOptions::parse(&["deck", "--check", "--diff", "--slides", "2"]).unwrap();
    let diff = CommandLineOptions::parse(&["deck", "--diff", "main", "--slides", "2"]).unwrap();
    let comments = CommandLineOptions::parse(&["deck", "--comments", "--slides", "2"]).unwrap();
    let resolved =
        CommandLineOptions::parse(&["deck", "--comments", "--resolved", "--slides", "2"]).unwrap();

    assert!(export.slides.is_some());
    assert!(import.slides.is_some());
    assert!(check.slides.is_some());
    assert!(diff.slides.is_some());
    assert!(comments.slides.is_some());
    assert!(resolved.slides.is_some());
}

#[test]
fn slides_combine_with_nothing_else() {
    for arguments in [
        "deck --list --slides 1",
        "deck --picks --resolved --slides 1",
        "deck --screenshot all --slides 1",
        "--import deck.pptx out --theme --slides 1",
    ] {
        let args: Vec<&str> = arguments.split(' ').collect();
        let err = CommandLineOptions::parse(&args).unwrap_err();
        assert!(err.0.contains("--slides"), "{arguments} -> {err}");
    }
}

#[test]
fn diff_compares_against_head_unless_given_a_revision() {
    let head = CommandLineOptions::parse(&["deck", "--diff", "--json"]).unwrap();
    let range = CommandLineOptions::parse(&["deck", "--diff", "main..HEAD"]).unwrap();

    assert_eq!(head.command, Some(HeadlessCommand::Diff));
    assert_eq!(head.revision.as_deref(), Some("HEAD"));
    assert!(head.json);
    assert_eq!(range.revision.as_deref(), Some("main..HEAD"));
}

#[test]
fn diff_against_a_deck_lists_its_changes_and_does_nothing_else() {
    let options = CommandLineOptions::parse(&["deck", "--diff", "edited.pptx"]).unwrap();
    let err = CommandLineOptions::parse(&["deck", "--diff", "edited.pptx", "--check"]).unwrap_err();

    assert_eq!(options.command, Some(HeadlessCommand::Diff));
    assert_eq!(options.revision.as_deref(), Some("edited.pptx"));
    assert!(err.0.contains(".pptx"));
}

#[test]
fn diff_narrows_a_check_and_pairs_a_screenshot_and_nothing_else() {
    let check = CommandLineOptions::parse(&["deck", "--diff", "main", "--check", "--json"]).unwrap();
    let screenshot =
        CommandLineOptions::parse(&["deck", "--screenshot", "cover", "--diff"]).unwrap();
    let list = CommandLineOptions::parse(&["deck", "--list", "--diff"]).unwrap_err();

    assert_eq!(check.command, Some(HeadlessCommand::Check));
    assert_eq!(check.revision.as_deref(), Some("main"));
    assert!(check.json);
    assert_eq!(screenshot.command, Some(HeadlessCommand::Screenshot));
    assert_eq!(screenshot.revision.as_deref(), Some("HEAD"));
    assert_eq!(
        list.0,
        "--diff combines only with --check and --screenshot."
    );
}

#[test]
fn export_html_takes_the_file_it_writes() {
    let options = CommandLineOptions::parse(&["deck", "--export-html", "deck.html"]).unwrap();
    let missing = CommandLineOptions::parse(&["deck", "--export-html"]).unwrap_err();

    assert_eq!(options.command, Some(HeadlessCommand::ExportHtml));
    assert_eq!(options.output.as_deref(), Some("deck.html"));
    assert_eq!(missing.0, "--export-html requires 1 value(s).");
}

#[test]
fn export_with_a_file_writes_the_deck_and_combines_with_nothing() {
    let options = CommandLineOptions::parse(&["deck", "--export", "deck.pptx"]).unwrap();
    let err = CommandLineOptions::parse(&["deck", "--check", "--export", "deck.pptx"]).unwrap_err();

    assert_eq!(options.command, Some(HeadlessCommand::ExportPptx));
    assert_eq!(options.output.as_deref(), Some("deck.pptx"));
    assert!(!options.export);
    assert!(err.0.starts_with("Use only one of"));
}

#[test]
fn export_adds_to_check_and_nothing_else() {
    let options = CommandLineOptions::parse(&["deck", "--check", "--export"]).unwrap();
    let err = CommandLineOptions::parse(&["deck", "--export"]).unwrap_err();

    assert!(options.export);
    assert_eq!(err.0, "--export requires --check.");
}

#[test]
fn contradictory_or_incomplete_options_are_rejected() {
    for arguments in [
        "--json",
        "--screenshot",
        "--screenshot cover --json",
        "--check --output out.png",
        "--export-html deck.html --output other.html",
        "--export deck.pptx --output other.pptx",
        "--check --port 5000",
        "--list --slide cover",
        "--element cover",
        "--docs fonts",
        "--docs charts waterfalls --json",
        "--list --port 5000",
        "deck --login",
        "--whoami --json",
        "--check --no-open",
        "--docs --no-open",
        "--login --no-open",
        "deck --list --all",
        "deck --comments --resolved --all",
        "deck --comments --last 5",
        "deck --picks --resolved --last 5",
        "deck --comments --resolved --last 0",
        "deck --comments --resolved --last abc",
    ] {
        let args: Vec<&str> = arguments.split(' ').collect();
        assert!(
            CommandLineOptions::parse(&args).is_err(),
            "expected error for: {arguments}"
        );
    }
}

#[test]
fn account_commands_stand_alone() {
    for (arg, expected) in [
        ("--login", AccountCommand::Login),
        ("--logout", AccountCommand::Logout),
        ("--whoami", AccountCommand::WhoAmI),
    ] {
        let options = CommandLineOptions::parse(&[arg]).unwrap();
        assert_eq!(options.account, Some(expected));
        assert_eq!(options.command, None);
    }
}

#[test]
fn every_documentation_topic_is_packaged() {
    let mut topics = vec![""];
    topics.extend(TOPICS);

    for topic in topics {
        let mut buf = Vec::new();
        Documentation::write(topic, &mut buf, None).unwrap();
        let text = String::from_utf8(buf).unwrap();
        let prefix = if topic.is_empty() {
            "# Pintura".to_string()
        } else {
            format!("# {topic}")
        };
        assert!(text.starts_with(&prefix), "topic={topic}");
    }
}

#[test]
fn docs_section_parses_and_prints_only_the_matching_section() {
    let options = CommandLineOptions::parse(&["--docs", "charts", "waterfalls"]).unwrap();
    let mut buf = Vec::new();
    Documentation::write(
        options.documentation.as_deref().unwrap(),
        &mut buf,
        options.documentation_section.as_deref(),
    )
    .unwrap();
    let output = String::from_utf8(buf).unwrap();

    assert_eq!(options.documentation.as_deref(), Some("charts"));
    assert_eq!(
        options.documentation_section.as_deref(),
        Some("waterfalls")
    );
    assert!(output.starts_with("## Waterfalls"));
    assert!(!output.contains("## Series"));
    assert!(!output.contains("## Data"));
}

#[test]
fn docs_section_matches_by_slug_or_substring() {
    for (topic, section, expected) in [
        ("tables", "table-styles", "## Table styles"),
        ("tables", "table_styles", "## Table styles"),
        ("tables", "styles", "## Table styles"),
        ("charts", "mistakes", "## Usual mistakes"),
        ("charts", "USUAL MISTAKES", "## Usual mistakes"),
    ] {
        let mut buf = Vec::new();
        Documentation::write(topic, &mut buf, Some(section)).unwrap();
        let text = String::from_utf8(buf).unwrap();
        assert!(text.starts_with(expected));
    }
}

#[test]
fn every_documentation_section_prints_by_its_heading() {
    for topic in TOPICS {
        let mut whole = Vec::new();
        Documentation::write(topic, &mut whole, None).unwrap();
        let text = String::from_utf8(whole).unwrap().replace("\r\n", "\n");
        let mut in_fence = false;
        let mut headings = Vec::new();
        for line in text.split('\n') {
            if line.starts_with("```") {
                in_fence = !in_fence;
            } else if !in_fence && line.starts_with("## ") {
                headings.push(line.to_string());
            }
        }
        for heading in headings {
            let mut buf = Vec::new();
            Documentation::write(topic, &mut buf, Some(&heading[3..])).unwrap();
            let out = String::from_utf8(buf).unwrap();
            assert!(
                out.starts_with(&heading),
                "--docs {topic} {}",
                &heading[3..]
            );
        }
    }
}

#[test]
fn docs_section_reports_available_or_ambiguous_sections() {
    let missing = Documentation::write("charts", &mut Vec::new(), Some("nonexistent")).unwrap_err();
    let ambiguous = Documentation::write("charts", &mut Vec::new(), Some("s")).unwrap_err();

    assert_eq!(
        missing.0,
        "Unknown section 'nonexistent' in 'charts'. Available: keys, series, waterfalls, data, example, usual-mistakes."
    );
    assert_eq!(
        ambiguous.0,
        "Section 's' in 'charts' matches multiple sections: keys, series, waterfalls, usual-mistakes."
    );
}

#[test]
fn discovery_finds_each_presentation_and_stops_at_it() {
    let folder = TempFolder::new();
    folder.write("a/presentation.yaml", "");
    folder.write("a/nested/presentation.yaml", "");
    folder.write("b/c/presentation.yaml", "");
    folder.write("bin/d/presentation.yaml", "");

    let found = PresentationDiscovery::find(&folder.root);
    assert_eq!(found, vec![folder.path_to("a"), folder.path_to("b/c")]);
}

#[test]
fn list_prints_slides_under_their_sections() {
    let deck = DeckFixture::new();
    let mut buf = Vec::new();
    let exit = HeadlessRunner::run(
        &deck.folder.path_to("deck"),
        HeadlessCommand::List,
        None,
        None,
        false,
        &mut buf,
        None,
    )
    .unwrap();

    assert_eq!(exit, 0);
    let output = String::from_utf8(buf).unwrap();
    assert_eq!(
        output,
        " 1 one  cover    Hello\n   Results\n 2 two  content  Results in Results\n"
    );
}

#[test]
fn list_exits_nonzero_when_a_slide_fails() {
    let deck = DeckFixture::new();
    deck.write("deck/slides/two.yaml", "layout: content\ncolour: red");
    let mut buf = Vec::new();

    let exit = HeadlessRunner::run(
        &deck.folder.path_to("deck"),
        HeadlessCommand::List,
        None,
        None,
        true,
        &mut buf,
        None,
    )
    .unwrap();

    assert_eq!(exit, 1);
    let doc: serde_json::Value = serde_json::from_slice(&buf).unwrap();
    let err = doc[1]["error"].as_str().unwrap();
    assert!(err.starts_with("unknown key colour in "), "{err}");
}

#[test]
fn element_prints_each_property_beside_the_line_that_set_it() {
    let root = repo_root().join("presentations").join("example");
    let mut buf = Vec::new();

    HeadlessRunner::run(
        &root,
        HeadlessCommand::Element,
        Some("revenue"),
        Some("takeaway"),
        false,
        &mut buf,
        None,
    )
    .unwrap();

    let text = String::from_utf8(buf).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines.iter().any(|l| l.contains("fill")
        && l.contains("accent1 lighter 80 (#")
        && l.ends_with("slides/revenue.yaml:12 elements.takeaway.fill")));
    assert!(lines.iter().any(|l| l.contains("size")
        && l.ends_with("themes/acme/styles.yaml:29 styles.callout.size")));
    assert!(lines.iter().any(|l| l.contains("run \"$11.4B\" .emphasis")));
}

#[test]
fn element_json_is_compact_and_omits_inspector_only_fields() {
    let root = repo_root().join("presentations").join("example");
    let mut buf = Vec::new();

    HeadlessRunner::run(
        &root,
        HeadlessCommand::Element,
        Some("revenue"),
        Some("takeaway"),
        true,
        &mut buf,
        None,
    )
    .unwrap();

    let raw = String::from_utf8(buf).unwrap();
    let raw = raw.trim_end_matches(['\r', '\n']);
    assert!(!raw.contains('\n'));
    let root_el: serde_json::Value = serde_json::from_str(raw).unwrap();
    assert!(root_el.get("source").is_none());

    let props = root_el["properties"].as_array().unwrap();
    for p in props {
        assert!(p.get("source").is_none());
        assert!(p.get("shown").is_none());
    }
    let find_prop = |k: &str| props.iter().find(|p| p["key"] == k).unwrap();
    assert!(find_prop("frame").get("display").is_none());
    assert!(find_prop("shape").get("display").is_none());
    assert!(find_prop("size").get("display").is_none());
    assert!(find_prop("fill")["display"]
        .as_str()
        .unwrap()
        .starts_with("accent1 lighter 80 (#"));
    assert!(find_prop("font")["display"]
        .as_str()
        .unwrap()
        .starts_with("body ("));

    let run_prop = &root_el["paragraphs"][1]["runs"][1]["properties"][0];
    assert!(run_prop.get("source").is_none());
    assert!(run_prop.get("shown").is_none());

    // Inspector receives full ElementDetail with Source and Shown.
    let presentation = pintura_loader::load_presentation(&root, None, None, None).unwrap();
    let slide = HeadlessRunner::find_slide(&presentation, "revenue").unwrap();
    let item = SceneBuilder::build(&presentation, slide)
        .unwrap()
        .items
        .into_iter()
        .find(|c| c.id == "takeaway")
        .unwrap();
    let inspector = HeadlessRunner::detail(&presentation.theme, slide, &item);
    assert!(inspector.source.is_some());
    let fill = inspector
        .properties
        .iter()
        .find(|p| p.key == "fill")
        .unwrap();
    assert!(fill.shown.is_some());
    assert!(fill.source.is_some());
}

#[test]
fn element_text_caps_key_padding_at_32_characters() {
    let deck = DeckFixture::new();
    deck.chart("type: line\ndata: revenue.csv\nseries:\n  Space:\n    points:\n      \"2024\": { markers: { shape: diamond } }\n");
    let mut buf = Vec::new();

    HeadlessRunner::run(
        &deck.folder.path_to("deck"),
        HeadlessCommand::Element,
        Some("chart"),
        Some("chart"),
        false,
        &mut buf,
        None,
    )
    .unwrap();

    let text = String::from_utf8(buf).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let long_key_line = lines
        .iter()
        .find(|l| l.contains("series.Space.points.2024.markers.shape"))
        .unwrap();
    assert!(long_key_line.contains("series.Space.points.2024.markers.shape  diamond"));
    let short_key_line = lines
        .iter()
        .find(|l| l.trim_start().starts_with("type "))
        .unwrap();
    assert_eq!(short_key_line.find("line"), Some(2 + 32 + 2));
}

#[test]
fn element_names_the_ids_on_the_slide_when_one_is_unknown() {
    let deck = DeckFixture::new();
    let err = HeadlessRunner::run(
        &deck.folder.path_to("deck"),
        HeadlessCommand::Element,
        Some("two"),
        Some("chart"),
        false,
        &mut Vec::new(),
        None,
    )
    .unwrap_err();
    assert_eq!(
        err,
        "No element 'chart' on slide 'two'. Available: page, title"
    );
}

#[test]
fn a_slide_is_found_by_its_number_where_no_slide_has_that_id() {
    let deck = DeckFixture::new();
    let presentation = pintura_loader::load_presentation(
        &deck.folder.path_to("deck"),
        None,
        None,
        None,
    )
    .unwrap();
    let slide = HeadlessRunner::find_slide(&presentation, "2").unwrap();
    let missing = HeadlessRunner::find_slide(&presentation, "3").unwrap_err();

    assert_eq!(slide.id, "two");
    assert_eq!(missing, "No slide '3'. Available: one, two, or 1-2");
}
