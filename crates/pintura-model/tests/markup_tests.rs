use pintura_model::{
    LoadError, Markup, MarkupContext, Node, Paragraph, Run, ScalarStyle, SourceFile, YamlNode,
};

fn context() -> MarkupContext {
    MarkupContext {
        is_style: Box::new(|style| matches!(style, "lead" | "emphasis" | "positive")),
        field_problem: Box::new(|field| {
            if matches!(field, "slide" | "footer") {
                None
            } else {
                Some(format!(
                    "unknown field {field}; define it in presentation.yaml fields"
                ))
            }
        }),
        is_named_color: Box::new(|color| color == "positive"),
        levels: 3,
    }
}

fn parse(text: &str) -> Result<Vec<Paragraph>, LoadError> {
    let yaml = YamlNode::Scalar {
        value: text.to_string(),
        style: ScalarStyle::Literal,
        line: 1,
        column: 1,
        start_byte: 0,
        end_byte: text.len(),
    };
    let node = Node::new(yaml, SourceFile::new("", "slide.yaml"), "text", "text");
    Markup::parse(&node, &context())
}

#[test]
fn each_line_is_a_paragraph_and_bullets_indent_two_spaces_per_level() {
    let paragraphs = parse("Lead\n- one\n  - nested\n- two\n").unwrap();
    let levels: Vec<i32> = paragraphs.iter().map(|p| p.level).collect();
    assert_eq!(levels, vec![0, 1, 2, 1]);
    assert_eq!(paragraphs[2].runs.len(), 1);
    assert_eq!(paragraphs[2].runs[0].text, "nested");
}

#[test]
fn numbering_counts_on_from_the_first_number_written_and_survives_deeper_bullets() {
    let paragraphs = parse("1. one\n1. two\n  - aside\n1. three\nbreak\n1. again").unwrap();
    let numbers: Vec<Option<i32>> = paragraphs.iter().map(|p| p.number).collect();
    assert_eq!(
        numbers,
        vec![Some(1), Some(2), None, Some(3), None, Some(1)]
    );
}

#[test]
fn an_escaped_list_marker_keeps_a_line_without_a_bullet() {
    let paragraphs = parse("1\\. Click\n\\- or press Enter").unwrap();
    let levels: Vec<i32> = paragraphs.iter().map(|p| p.level).collect();
    assert_eq!(levels, vec![0, 0]);
    let texts: Vec<String> = paragraphs
        .iter()
        .map(|p| p.runs.iter().map(|r| r.text.as_str()).collect())
        .collect();
    assert_eq!(texts, vec!["1. Click", "- or press Enter"]);
}

#[test]
fn a_backslash_before_a_dash_or_dot_past_the_line_start_stays_literal() {
    let paragraphs = parse("C:\\Users\\.config and a\\-b").unwrap();
    assert_eq!(paragraphs.len(), 1);
    let combined: String = paragraphs[0].runs.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(combined, "C:\\Users\\.config and a\\-b");
}

#[test]
fn a_style_line_styles_the_next_paragraph() {
    let paragraphs = parse("{.lead}\nHeading\nBody").unwrap();
    assert_eq!(paragraphs.len(), 2);
    assert_eq!(paragraphs[0].style.as_deref(), Some("lead"));
    assert_eq!(paragraphs[1].style, None);
}

#[test]
fn bold_italic_links_and_spans_become_runs() {
    let text = "Revenue of **$18.7B**, *up* [33%]{.positive size=24} per [the filing](https://sec.gov)";
    let runs = &parse(text).unwrap()[0].runs;
    let texts: Vec<&str> = runs.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(
        texts,
        vec![
            "Revenue of ",
            "$18.7B",
            ", ",
            "up",
            " ",
            "33%",
            " per ",
            "the filing"
        ]
    );
    assert_eq!(runs[1].bold, Some(true));
    assert_eq!(runs[3].italic, Some(true));
    assert_eq!(runs[5].styles.as_deref(), Some(&["positive".to_string()][..]));
    assert_eq!(runs[5].properties.as_ref().unwrap().size, Some(24.0));
    assert_eq!(runs[7].link.as_deref(), Some("https://sec.gov"));
}

#[test]
fn three_asterisks_close_bold_and_italic_together() {
    for text in ["***both***", "**bold *both***", "*italic **both***"] {
        let runs = &parse(text).unwrap()[0].runs;
        let both = runs.last().unwrap();
        assert_eq!(both.text, "both", "failed for {text}");
        assert_eq!(both.bold, Some(true), "failed for {text}");
        assert_eq!(both.italic, Some(true), "failed for {text}");
    }
}

#[test]
fn bold_inside_italic_still_opens_at_two_asterisks() {
    let runs = &parse("*an **aside** here*").unwrap()[0].runs;
    let texts: Vec<&str> = runs.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(texts, vec!["an ", "aside", " here"]);
    assert!(runs.iter().all(|r| r.italic == Some(true)));
    assert_eq!(runs[1].bold, Some(true));
}

#[test]
fn a_span_inside_bold_is_bold_with_its_own_properties() {
    let runs = &parse("**[$28.5B]{size=40 font=heading}**").unwrap()[0].runs;
    assert_eq!(runs.len(), 1);
    let run = &runs[0];
    assert_eq!(run.bold, Some(true));
    assert_eq!(run.properties.as_ref().unwrap().size, Some(40.0));
    assert_eq!(
        run.properties.as_ref().unwrap().font.as_deref(),
        Some("heading")
    );
}

#[test]
fn several_styles_on_a_span_keep_their_order() {
    let runs = &parse("[x]{.emphasis .positive color=\"positive\"}").unwrap()[0].runs;
    assert_eq!(runs.len(), 1);
    let run = &runs[0];
    assert_eq!(
        run.styles.as_deref(),
        Some(&["emphasis".to_string(), "positive".to_string()][..])
    );
    assert_eq!(
        run.properties
            .as_ref()
            .unwrap()
            .color
            .as_ref()
            .unwrap()
            .named
            .as_deref(),
        Some("positive")
    );
}

#[test]
fn dollars_asterisks_and_brackets_without_their_partners_are_literal() {
    let runs = &parse("$4.7B at 3 * 4 [draft] and \\${slide}").unwrap()[0].runs;
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].text, "$4.7B at 3 * 4 [draft] and ${slide}");
}

#[test]
fn fields_are_runs_of_their_own() {
    let runs = &parse("Page ${slide} of the deck").unwrap()[0].runs;
    let fields: Vec<Option<&str>> = runs.iter().map(|r| r.field.as_deref()).collect();
    assert_eq!(fields, vec![None, Some("slide"), None]);
}

#[test]
fn bold_as_a_span_attribute_points_to_asterisks() {
    let err = parse("[x]{bold=true}").unwrap_err();
    assert_eq!(
        err.problem,
        "bold is not a span attribute; write **bold** or *italic* around the span"
    );
}

#[test]
fn an_odd_indent_is_an_error() {
    let err = parse("- one\n   - three spaces").unwrap_err();
    assert_eq!(err.problem, "bullets indent two spaces per level");
}

#[test]
fn a_level_beyond_the_themes_levels_is_an_error() {
    let err = parse("- 1\n  - 2\n    - 3\n      - 4").unwrap_err();
    assert!(err.problem.starts_with("bullet level 4"));
    assert_eq!(err.topic, "styles");
}

#[test]
fn plain_text_keeps_markup_literal_and_fills_fields() {
    let text = "**Q3** ${footer}";
    let yaml = YamlNode::Scalar {
        value: text.to_string(),
        style: ScalarStyle::Plain,
        line: 1,
        column: 1,
        start_byte: 0,
        end_byte: text.len(),
    };
    let node = Node::new(yaml, SourceFile::new("", "slide.yaml"), "title", "slides");
    let ctx = context();
    let runs: Vec<Run> = Markup::parse_plain(&node, &*ctx.field_problem).unwrap();
    let texts: Vec<&str> = runs.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(texts, vec!["**Q3** ", ""]);
    assert_eq!(runs[1].field.as_deref(), Some("footer"));
}

#[test]
fn escape_line_start_escapes_bullets_numbers_and_style_lines() {
    assert_eq!(Markup::escape_line_start("- item"), "\\- item");
    assert_eq!(Markup::escape_line_start("  1. item"), "  1\\. item");
    assert_eq!(Markup::escape_line_start("{.lead}"), "\\{.lead}");
    assert_eq!(Markup::escape_line_start("plain line"), "plain line");
}

#[test]
fn a_markup_error_in_a_block_scalar_names_its_exact_line() {
    let yaml_text = "\
layout: content
elements:
  - id: note
    frame: [40, 100, 200, 80]
    text: |
      - one
         - three spaces
";
    let doc = SourceFile::new("/tmp/two.yaml", "deck/slides/two.yaml")
        .load_text(yaml_text, "slides")
        .unwrap();
    let els = doc.as_map().unwrap().require("elements").unwrap().as_list().unwrap();
    let text_node = els[0].as_map().unwrap().require("text").unwrap();
    let err = Markup::parse(&text_node, &context()).unwrap_err();
    assert_eq!(err.problem, "bullets indent two spaces per level");
    assert_eq!(err.origin.line, 7);
}

#[test]
fn adjacent_spans_with_separate_properties_do_not_merge_while_plain_or_style_only_spans_merge() {
    let separate = &parse("[foo]{color=accent1}[bar]{color=accent1}").unwrap()[0].runs;
    assert_eq!(separate.len(), 2);
    assert_eq!(separate[0].text, "foo");
    assert_eq!(separate[1].text, "bar");

    let style_only = &parse("[foo]{.lead}[bar]{.lead}").unwrap()[0].runs;
    assert_eq!(style_only.len(), 1);
    assert_eq!(style_only[0].text, "foobar");

    let plain_and_links = &parse("[a](https://x.com)[b](https://x.com)").unwrap()[0].runs;
    assert_eq!(plain_and_links.len(), 1);
    assert_eq!(plain_and_links[0].text, "ab");
}
