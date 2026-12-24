use pintura_edit::{FormatRange, ListEntry, Patcher, SlideMove, TextFormat, ValueEdit};
use pintura_model::MarkupContext;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

const SLIDE: &str = "\
layout: content
# The chart sits in the left area.
title: Connectivity revenue nearly tripled
placeholders:
  kicker: \"Board update, ${date}\"

elements:
  - id: chart
    chart: revenue
    frame: left   # moved with the area
  - id: arrow
    line: { from: [100, 200], to: [300, 200] }
    end: arrow
  - id: takeaway
    frame: [490, 100, 430, 170]
    text: |
      {.lead}
      Revenue of [$11.4B]{.positive} in ${date}
      - Up **33%** on 2024";

const DECK: &str = "\
name: Board update
theme: ../../themes/acme

slides:
  - cover
  - section: Financial performance
  - revenue   # the chart slide
  - segments
  - section: Capital allocation
  - capital";

const SHAPES: &str = "\
elements:
  - id: step
    shape: chevron
    frame: [40, 200, 180, 60]
    fill: accent1
    stroke: none
    text: Launch
  - id: note
    shape: rectangle
    frame: [320, 120, 200, 56]
    stroke: { color: accent3, width: 1.5 }
    text: |
      Twelve launches
      in the quarter
  - id: link
    line: { from: [230, 230], to: [300, 230] }";

fn ctx() -> MarkupContext {
    MarkupContext {
        is_style: Box::new(|s| matches!(s, "lead" | "positive")),
        field_problem: Box::new(|f| {
            if matches!(f, "date" | "slide") {
                None
            } else {
                Some(format!("unknown field {f}"))
            }
        }),
        is_named_color: Box::new(|_| false),
        levels: 2,
    }
}

fn apply(text: &str, edits: &[ValueEdit]) -> String {
    Patcher::apply(text, edits, &ctx()).unwrap().text
}

fn undo(text: &str, edits: &[ValueEdit]) -> String {
    let patched = Patcher::apply(text, edits, &ctx()).unwrap();
    Patcher::apply(&patched.text, &patched.undo, &ctx())
        .unwrap()
        .text
}

fn changed(before: &str, after: &str) -> Vec<String> {
    let old: Vec<&str> = before.split('\n').collect();
    let lines: Vec<&str> = after.split('\n').collect();
    assert_eq!(lines.len(), old.len(), "line count changed:\nBEFORE:\n{before}\nAFTER:\n{after}");
    lines
        .into_iter()
        .zip(old)
        .filter(|(l, o)| l != o)
        .map(|(l, _)| l.to_string())
        .collect()
}

fn edit_numbers(path: &str, source: Option<&str>, numbers: &[f64]) -> ValueEdit {
    ValueEdit {
        path: path.to_string(),
        source: source.map(str::to_string),
        numbers: Some(numbers.to_vec()),
        ..Default::default()
    }
}

fn edit_paragraphs(path: &str, source: Option<&str>, paragraphs: &[&str]) -> ValueEdit {
    ValueEdit {
        path: path.to_string(),
        source: source.map(str::to_string),
        paragraphs: Some(paragraphs.iter().map(|s| (*s).to_string()).collect()),
        ..Default::default()
    }
}

fn edit_value(path: &str, source: Option<&str>, value: &str) -> ValueEdit {
    ValueEdit {
        path: path.to_string(),
        source: source.map(str::to_string),
        value: Some(value.to_string()),
        ..Default::default()
    }
}

fn edit_delete(path: &str, source: Option<&str>) -> ValueEdit {
    ValueEdit {
        path: path.to_string(),
        source: source.map(str::to_string),
        delete: true,
        ..Default::default()
    }
}

fn edit_format(
    mark: &str,
    on: bool,
    paragraph: i32,
    start: i32,
    end: i32,
    slide: &str,
    paragraphs: Option<&[&str]>,
) -> ValueEdit {
    let paras = paragraphs.unwrap_or(&["Revenue of $11.4B in \u{FFFC}", "Up 33% on 2024"]);
    ValueEdit {
        path: "elements.takeaway.text".to_string(),
        source: Patcher::source_at(slide, "elements.takeaway.text").unwrap(),
        paragraphs: Some(paras.iter().map(|s| (*s).to_string()).collect()),
        formats: Some(vec![TextFormat {
            mark: mark.to_string(),
            on,
            ranges: vec![FormatRange {
                paragraph,
                start,
                end,
            }],
        }]),
        ..Default::default()
    }
}

#[test]
fn an_element_moved_out_of_its_area_trades_the_area_name_for_numbers_on_the_same_line() {
    let patched = apply(SLIDE, &[edit_numbers("elements.chart.frame", Some("left"), &[52.0, 110.0, 400.0, 300.0])]);
    assert_eq!(changed(SLIDE, &patched), vec!["    frame: [52, 110, 400, 300]   # moved with the area"]);
}

#[test]
fn values_round_to_hundredths_of_a_point() {
    let patched = apply(
        SLIDE,
        &[edit_numbers(
            "elements.takeaway.frame",
            Some("[490, 100, 430, 170]"),
            &[674.18000000000006, 12.5, 429.605, -0.001],
        )],
    );
    assert_eq!(changed(SLIDE, &patched), vec!["    frame: [674.18, 12.5, 429.61, 0]"]);
}

#[test]
fn a_value_changed_since_the_page_drew_it_is_a_conflict() {
    let edited = SLIDE.replace("frame: left", "frame: [40, 100, 430, 380]");
    let err = Patcher::apply(
        &edited,
        &[edit_numbers("elements.chart.frame", Some("left"), &[52.0, 110.0, 400.0, 300.0])],
        &ctx(),
    )
    .unwrap_err();
    assert!(err.conflict);
}

#[test]
fn an_edit_elsewhere_in_the_file_leaves_the_patch_to_find_its_value() {
    let edited = SLIDE.replace(
        "elements:\n",
        "elements:\n  - id: note\n    text: Added by an agent\n    frame: [0, 0, 10, 10]\n",
    );
    let patched = apply(
        &edited,
        &[edit_numbers("elements.chart.frame", Some("left"), &[52.0, 110.0, 400.0, 300.0])],
    );
    assert_eq!(changed(&edited, &patched), vec!["    frame: [52, 110, 400, 300]   # moved with the area"]);
}

#[test]
fn a_line_moves_both_endpoints_on_its_one_line() {
    let patched = apply(
        SLIDE,
        &[
            edit_numbers("elements.arrow.line.from", Some("[100, 200]"), &[110.0, 210.0]),
            edit_numbers("elements.arrow.line.to", Some("[300, 200]"), &[310.0, 210.0]),
        ],
    );
    assert_eq!(changed(SLIDE, &patched), vec!["    line: { from: [110, 210], to: [310, 210] }"]);
}

#[test]
fn moving_the_title_writes_its_frame_beside_its_text() {
    let patched = apply(SLIDE, &[edit_numbers("title.frame", None, &[40.0, 30.0, 800.0, 44.0])]);
    assert_eq!(
        changed(SLIDE, &patched),
        vec!["title: { text: Connectivity revenue nearly tripled, frame: [40, 30, 800, 44] }"]
    );
}

#[test]
fn a_title_that_only_reads_as_text_outside_braces_is_quoted_inside_them() {
    let slide = "layout: content\ntitle: Revenue, up 33%\n";
    let patched = apply(slide, &[edit_numbers("title.frame", None, &[40.0, 30.0, 800.0, 44.0])]);
    assert_eq!(patched, "layout: content\ntitle: { text: \"Revenue, up 33%\", frame: [40, 30, 800, 44] }\n");
}

#[test]
fn a_title_written_as_a_map_gains_a_frame_key() {
    let slide = "layout: content\ntitle:\n  text: Revenue\n  size: 30\n";
    let patched = apply(slide, &[edit_numbers("title.frame", None, &[40.0, 30.0, 800.0, 44.0])]);
    assert_eq!(patched, "layout: content\ntitle:\n  text: Revenue\n  frame: [40, 30, 800, 44]\n  size: 30\n");
}

#[test]
fn a_frame_the_page_thought_absent_but_an_agent_wrote_is_a_conflict() {
    let slide = "layout: content\ntitle: { text: Revenue, frame: [0, 0, 10, 10] }\n";
    let err = Patcher::apply(slide, &[edit_numbers("title.frame", None, &[40.0, 30.0, 800.0, 44.0])], &ctx()).unwrap_err();
    assert!(err.conflict);
}

#[test]
fn asterisks_in_a_title_are_text_and_stay_when_words_beside_them_go() {
    let slide = "title: \"Fees *est. and rent *est.\"\n";
    let src = Patcher::source_at(slide, "title").unwrap();
    let patched = apply(slide, &[edit_paragraphs("title", src.as_deref(), &["Fees * rent *est."])]);
    assert_eq!(patched, "title: \"Fees * rent *est.\"\n");
}

#[test]
fn deleting_the_first_word_of_emphasis_moves_the_space_after_it_out_of_the_markers() {
    let note = "elements:\n  - id: note\n    text: |\n      Sales **grew fast** and *rent fell*\n";
    let src = Patcher::source_at(note, "elements.note.text").unwrap();
    let patched = apply(note, &[edit_paragraphs("elements.note.text", src.as_deref(), &["Sales  fast andfell"])]);
    assert_eq!(changed(note, &patched), vec!["      Sales  **fast** and*fell*"]);
}

#[test]
fn deleting_what_parts_two_runs_of_emphasis_merges_them() {
    let note = "elements:\n  - id: note\n    text: |\n      *rent* and *fees*\n";
    let src = Patcher::source_at(note, "elements.note.text").unwrap();
    let patched = apply(note, &[edit_paragraphs("elements.note.text", src.as_deref(), &["rentfees"])]);
    assert_eq!(changed(note, &patched), vec!["      *rentfees*"]);
}

#[test]
fn a_brace_typed_after_a_dollar_sign_stays_text() {
    let slide = "title: Costs of $4B\n";
    let patched = apply(slide, &[edit_paragraphs("title", Some("Costs of $4B"), &["Costs of ${4B"])]);
    assert_eq!(patched, "title: Costs of \\${4B\n");
}

#[test]
fn editing_a_word_in_a_folded_title_keeps_the_wrap_and_fields() {
    let slide = "title: >- # launch date\n  GTA VI launches on ${date},\n  after two delays\n\nlayout: content\n";
    let edit = edit_paragraphs(
        "title",
        Patcher::source_at(slide, "title").unwrap().as_deref(),
        &["GTA VI launched on \u{FFFC}, after two delays"],
    );
    let patched = apply(slide, std::slice::from_ref(&edit));
    assert_eq!(patched, slide.replace("launches", "launched"));
    assert_eq!(undo(slide, &[edit]), slide);
}

#[test]
fn a_title_edit_can_replace_words_across_a_fold() {
    let slide = "title: >- # release\n  Release was\n  expected soon\nlayout: content\n";
    let edit = edit_paragraphs(
        "title",
        Patcher::source_at(slide, "title").unwrap().as_deref(),
        &["Release confirmed"],
    );
    let patched = apply(slide, std::slice::from_ref(&edit));
    assert_eq!(patched, "title: >- # release\n  Release confirmed\nlayout: content\n");
    assert_eq!(undo(slide, &[edit]), slide);
}

#[test]
fn adding_a_line_break_to_a_folded_title_keeps_its_header_comment() {
    let slide = "title: >- # release\n  Launch date\n  confirmed\nlayout: content\n";
    let edit = edit_paragraphs(
        "title",
        Patcher::source_at(slide, "title").unwrap().as_deref(),
        &["Launch date\nconfirmed"],
    );
    let patched = apply(slide, std::slice::from_ref(&edit));
    assert_eq!(patched, "title: |- # release\n  Launch date\n  confirmed\nlayout: content\n");
    assert_eq!(undo(slide, &[edit]), slide);
}

#[test]
fn a_block_whose_first_line_comes_to_start_with_a_space_states_its_indentation() {
    let note = "elements:\n  - id: note\n    text: |\n      Sales grew\n      - Rent fell\n";
    let src = Patcher::source_at(note, "elements.note.text").unwrap();
    let patched = apply(note, &[edit_paragraphs("elements.note.text", src.as_deref(), &[" grew", "Rent fell"])]);
    assert_eq!(patched, "elements:\n  - id: note\n    text: |2\n       grew\n      - Rent fell\n");
}

#[test]
fn text_emptied_of_every_word_loses_its_style_lines() {
    let note = "elements:\n  - id: note\n    text: |\n      {.lead}\n      Sales grew\n";
    let src = Patcher::source_at(note, "elements.note.text").unwrap();
    let patched = apply(note, &[edit_paragraphs("elements.note.text", src.as_deref(), &[""])]);
    let after = Patcher::source_at(&patched, "elements.note.text").unwrap().unwrap();
    assert!(!after.contains("lead"));
}

#[test]
fn joining_paragraphs_keeps_the_break_left_where_it_was_and_escapes_a_typed_marker() {
    let note = "elements:\n  - id: note\n    text: |\n      Fees\n      - [33% of rent](https://a.com)\n      - **sales**\n      Costs\n";
    let src = Patcher::source_at(note, "elements.note.text").unwrap();
    let patched = apply(note, &[edit_paragraphs("elements.note.text", src.as_deref(), &["Fees33%", "sales", "1. Costs"])]);
    assert!(patched.ends_with("      Fees[33%](https://a.com)\n      - **sales**\n      1\\. Costs\n"), "got:\n{patched}");
}

#[test]
fn rewording_a_paragraph_changes_its_line_alone_and_keeps_its_formatting_and_fields() {
    let src = Patcher::source_at(SLIDE, "elements.takeaway.text").unwrap();
    let patched = apply(
        SLIDE,
        &[edit_paragraphs(
            "elements.takeaway.text",
            src.as_deref(),
            &["Sales of $11.4B in \u{FFFC}", "Up 33% on 2024 alone"],
        )],
    );
    assert_eq!(
        changed(SLIDE, &patched),
        vec![
            "      Sales of [$11.4B]{.positive} in ${date}",
            "      - Up **33%** on 2024 alone"
        ]
    );
}

#[test]
fn rewording_a_paragraph_to_start_like_a_list_item_or_a_style_line_escapes_it() {
    let src = Patcher::source_at(SLIDE, "elements.takeaway.text").unwrap();
    let note = "elements:\n  - id: note\n    text: |\n      Plain words\n";
    let numbered = apply(
        SLIDE,
        &[edit_paragraphs(
            "elements.takeaway.text",
            src.as_deref(),
            &["1. Revenue of $11.4B in \u{FFFC}", "Up 33% on 2024"],
        )],
    );
    let styled = apply(
        note,
        &[edit_paragraphs(
            "elements.note.text",
            Patcher::source_at(note, "elements.note.text").unwrap().as_deref(),
            &["{.lead}"],
        )],
    );
    assert_eq!(changed(SLIDE, &numbered), vec!["      1\\. Revenue of [$11.4B]{.positive} in ${date}"]);
    assert_eq!(changed(note, &styled), vec!["      \\{.lead}"]);
}

#[test]
fn edits_on_either_side_of_formatting_patch_each_stretch_on_its_own() {
    let src = Patcher::source_at(SLIDE, "elements.takeaway.text").unwrap();
    let patched = apply(
        SLIDE,
        &[edit_paragraphs(
            "elements.takeaway.text",
            src.as_deref(),
            &["Revenue of $11.4B in \u{FFFC}", "Now up 33% on 2023"],
        )],
    );
    assert_eq!(changed(SLIDE, &patched), vec!["      - Now up **33%** on 2023"]);
}

#[test]
fn typed_markup_characters_are_escaped_so_they_stay_text() {
    let src = Patcher::source_at(SLIDE, "elements.takeaway.text").unwrap();
    let patched = apply(
        SLIDE,
        &[edit_paragraphs(
            "elements.takeaway.text",
            src.as_deref(),
            &["Revenue of $11.4B in \u{FFFC}", "Up 33% on 2024 [*] ${slide}"],
        )],
    );
    assert_eq!(changed(SLIDE, &patched), vec![r"      - Up **33%** on 2024 \[\*\] \${slide}"]);
}

#[test]
fn deleting_a_line_and_joining_the_next_keeps_the_field_the_page_kept() {
    let slide = "elements:\n  - id: box\n    text: |\n      Titles are ${date}\n      **${slide}** of bookings\n";
    let src = Patcher::source_at(slide, "elements.box.text").unwrap();
    for (kept, line) in [
        ("slide", "      **${slide}** of bookings"),
        ("date", "      ${date} of bookings"),
    ] {
        let mut edit = edit_paragraphs("elements.box.text", src.as_deref(), &["\u{FFFC} of bookings"]);
        edit.fields = Some(vec![kept.to_string()]);
        let patched = apply(slide, &[edit]);
        assert_eq!(patched, format!("elements:\n  - id: box\n    text: |\n{line}\n"));
    }
}

#[test]
fn deleting_a_line_whose_field_is_bold_keeps_the_next_lines_field() {
    let slide = "elements:\n  - id: box\n    text: |\n      Nearly **${date} million** units\n      **${slide}** of revenue\n";
    let src = Patcher::source_at(slide, "elements.box.text").unwrap();
    for text in ["\u{FFFC} of revenue", "\n\u{FFFC} of revenue"] {
        let paras: Vec<&str> = text.split('\n').collect();
        let mut edit = edit_paragraphs("elements.box.text", src.as_deref(), &paras);
        edit.fields = Some(vec!["slide".to_string()]);
        let patched = apply(slide, &[edit]);
        assert!(patched.ends_with("      **${slide}** of revenue\n"), "got:\n{patched}");
    }
}

#[test]
fn moving_words_from_one_side_of_a_field_to_the_other_keeps_the_field() {
    let slide = "title: \"Sales grew, but rent is ${date} of spend, and it has a strange board\"\n";
    let src = Patcher::source_at(slide, "title").unwrap();
    let patched = apply(
        slide,
        &[edit_paragraphs(
            "title",
            src.as_deref(),
            &["Sales grew, but it has a strange board and rent is \u{FFFC} of spend"],
        )],
    );
    assert_eq!(patched, "title: \"Sales grew, but it has a strange board and rent is ${date} of spend\"\n");
}

#[test]
fn typing_over_a_field_writes_the_text_in_its_place() {
    let src = Patcher::source_at(SLIDE, "elements.takeaway.text").unwrap();
    let kicker = Patcher::source_at(SLIDE, "placeholders.kicker").unwrap();
    let reworded = apply(
        SLIDE,
        &[edit_paragraphs("elements.takeaway.text", src.as_deref(), &["Revenue of $11.4B in 2026", "Up 33% on 2024"])],
    );
    let joined = apply(
        SLIDE,
        &[edit_paragraphs("elements.takeaway.text", src.as_deref(), &["Revenue of $11.4B in 2026, up 33% on 2024"])],
    );
    let plain = apply(SLIDE, &[edit_paragraphs("placeholders.kicker", kicker.as_deref(), &["Board update, October"])]);
    assert_eq!(changed(SLIDE, &reworded), vec!["      Revenue of [$11.4B]{.positive} in 2026"]);
    assert!(joined.ends_with("\n      Revenue of [$11.4B]{.positive} in 2026, up **33%** on 2024"));
    assert_eq!(changed(SLIDE, &plain), vec!["  kicker: \"Board update, October\""]);
}

#[test]
fn an_edit_across_formatting_removes_the_letters_and_keeps_the_markers() {
    let src = Patcher::source_at(SLIDE, "elements.takeaway.text").unwrap();
    let note = SLIDE.replace("- Up **33%** on 2024", "- **Against revenue:** sales rose");
    let typed = apply(SLIDE, &[edit_paragraphs("elements.takeaway.text", src.as_deref(), &["Revenue of $11.4B in \u{FFFC}", "Up 3X2024"])]);
    let deleted = apply(
        &note,
        &[edit_paragraphs(
            "elements.takeaway.text",
            Patcher::source_at(&note, "elements.takeaway.text").unwrap().as_deref(),
            &["Revenue of $11.4B in \u{FFFC}", "Against ales rose"],
        )],
    );
    let after = apply(SLIDE, &[edit_paragraphs("elements.takeaway.text", src.as_deref(), &["Revenue of $11.4B in \u{FFFC}", "UpX3% on 2024"])]);
    assert_eq!(changed(SLIDE, &typed), vec!["      - Up **3X**2024"]);
    assert_eq!(changed(&note, &deleted), vec!["      - **Against **ales rose"]);
    assert_eq!(changed(SLIDE, &after), vec!["      - UpX**3%** on 2024"]);
}

#[test]
fn typing_over_all_of_a_bold_run_keeps_it_bold() {
    let src = Patcher::source_at(SLIDE, "elements.takeaway.text").unwrap();
    let patched = apply(SLIDE, &[edit_paragraphs("elements.takeaway.text", src.as_deref(), &["Revenue of $11.4B in \u{FFFC}", "Up 40 on 2024"])]);
    assert_eq!(changed(SLIDE, &patched), vec!["      - Up **40** on 2024"]);
}

#[test]
fn deleting_all_of_a_bold_run_drops_its_markers_with_it() {
    let src = Patcher::source_at(SLIDE, "elements.takeaway.text").unwrap();
    let leading = SLIDE.replace("- Up **33%** on 2024", "- **Up:** 33% on 2024");
    let alone = apply(SLIDE, &[edit_paragraphs("elements.takeaway.text", src.as_deref(), &["Revenue of $11.4B in \u{FFFC}", "Up  on 2024"])]);
    let spaced = apply(SLIDE, &[edit_paragraphs("elements.takeaway.text", src.as_deref(), &["Revenue of $11.4B in \u{FFFC}", "Up on 2024"])]);
    let first = apply(
        &leading,
        &[edit_paragraphs(
            "elements.takeaway.text",
            Patcher::source_at(&leading, "elements.takeaway.text").unwrap().as_deref(),
            &["Revenue of $11.4B in \u{FFFC}", "33% on 2024"],
        )],
    );
    assert_eq!(changed(SLIDE, &alone), vec!["      - Up  on 2024"]);
    assert_eq!(changed(SLIDE, &spaced), vec!["      - Up on 2024"]);
    assert_eq!(changed(&leading, &first), vec!["      - 33% on 2024"]);
}

#[test]
fn a_quoted_placeholder_keeps_its_quotes_and_its_field() {
    let patched = apply(SLIDE, &[edit_paragraphs("placeholders.kicker", Some("\"Board update, ${date}\""), &["Board meeting, \u{FFFC}"])]);
    assert_eq!(changed(SLIDE, &patched), vec!["  kicker: \"Board meeting, ${date}\""]);
}

#[test]
fn a_title_with_fields_deleted_whole_is_written_empty() {
    let slide = "layout: content\ntitle: \"${date} of notes, as of ${slide}\"\n";
    let src = Patcher::source_at(slide, "title").unwrap();
    let patched = apply(slide, &[edit_paragraphs("title", src.as_deref(), &[])]);
    assert_eq!(patched, "layout: content\ntitle: \"\"\n");
}

#[test]
fn undoing_a_placeholder_reworded_to_nothing_writes_its_words_back() {
    let cover = "layout: cover\ntitle: Results\nplaceholders:\n  subtitle: How the year went\n";
    let cleared = edit_paragraphs("placeholders.subtitle", Some("How the year went"), &[""]);
    let patched = apply(cover, std::slice::from_ref(&cleared));
    let undone = undo(cover, &[cleared]);
    assert_eq!(changed(cover, &patched), vec!["  subtitle:"]);
    assert_eq!(undone, cover);
}

#[test]
fn a_line_break_in_the_title_is_written_as_an_escaped_newline_on_its_line() {
    let broken = edit_paragraphs("title", Some("Connectivity revenue nearly tripled"), &["Connectivity revenue\nnearly tripled"]);
    let patched = apply(SLIDE, std::slice::from_ref(&broken));
    let undone = undo(SLIDE, &[broken]);
    assert_eq!(changed(SLIDE, &patched), vec!["title: \"Connectivity revenue\\nnearly tripled\""]);
    assert_eq!(undone, SLIDE);
}

#[test]
fn deleting_the_last_lines_words_drops_the_empty_paragraph_they_leave() {
    let bubble = "elements:\n  - id: bubble\n    text: |-\n      +${date}\n      YoY\n    style: lead\n";
    let cleared = edit_paragraphs(
        "elements.bubble.text",
        Patcher::source_at(bubble, "elements.bubble.text").unwrap().as_deref(),
        &["+\u{FFFC}", ""],
    );
    let patched = apply(bubble, std::slice::from_ref(&cleared));
    let undone = undo(bubble, &[cleared]);
    assert_eq!(patched, "elements:\n  - id: bubble\n    text: |-\n      +${date}\n    style: lead\n");
    assert_eq!(undone, bubble);
}

#[test]
fn splitting_a_bullet_writes_a_bullet_at_its_level_after_it() {
    let src = Patcher::source_at(SLIDE, "elements.takeaway.text").unwrap();
    let split = edit_paragraphs("elements.takeaway.text", src.as_deref(), &["Revenue of $11.4B in \u{FFFC}", "Up 33%", "on 2024"]);
    let patched = apply(SLIDE, std::slice::from_ref(&split));
    assert!(patched.ends_with("      - Up **33%**\n      - on 2024"));
    assert_eq!(undo(SLIDE, &[split]), SLIDE);
}

#[test]
fn splitting_a_styled_paragraph_styles_both_halves() {
    let src = Patcher::source_at(SLIDE, "elements.takeaway.text").unwrap();
    let patched = apply(SLIDE, &[edit_paragraphs("elements.takeaway.text", src.as_deref(), &["Revenue of ", "$11.4B in \u{FFFC}", "Up 33% on 2024"])]);
    assert!(patched.ends_with("      {.lead}\n      Revenue of \n      {.lead}\n      [$11.4B]{.positive} in ${date}\n      - Up **33%** on 2024"));
}

#[test]
fn splitting_inside_a_span_closes_it_before_the_break_and_opens_it_again_after() {
    let src = Patcher::source_at(SLIDE, "elements.takeaway.text").unwrap();
    let split = edit_paragraphs("elements.takeaway.text", src.as_deref(), &["Revenue of $11.", "4B in \u{FFFC}", "Up 33% on 2024"]);
    let patched = apply(SLIDE, std::slice::from_ref(&split));
    assert!(patched.ends_with("      {.lead}\n      Revenue of [$11.]{.positive}\n      {.lead}\n      [4B]{.positive} in ${date}\n      - Up **33%** on 2024"));
    assert_eq!(undo(SLIDE, &[split]), SLIDE);
}

#[test]
fn splitting_inside_bold_closes_it_before_the_break_and_opens_it_again_after() {
    let src = Patcher::source_at(SLIDE, "elements.takeaway.text").unwrap();
    let patched = apply(SLIDE, &[edit_paragraphs("elements.takeaway.text", src.as_deref(), &["Revenue of $11.4B in \u{FFFC}", "Up 3", "3% on 2024"])]);
    assert!(patched.ends_with("      - Up **3**\n      - **3%** on 2024"));
}

#[test]
fn splitting_where_markup_ends_breaks_after_its_closer() {
    let cases = [
        ("**Bold**words", "Bold", "words", "**Bold**", "words"),
        ("[Lead]{.lead}words", "Lead", "words", "[Lead]{.lead}", "words"),
        ("***Both***words", "Both", "words", "***Both***", "words"),
        ("**Bold *both***words", "Bold both", "words", "**Bold *both***", "words"),
        ("[**Nested**]{.lead}words", "Nested", "words", "[**Nested**]{.lead}", "words"),
        ("[**Nested**, span]{.lead}", "Nested", ", span", "[**Nested**]{.lead}", "[, span]{.lead}"),
    ];
    for (written, before, after, first, second) in cases {
        let note = format!("elements:\n  - id: note\n    text: |\n      {written}\n    frame: [0, 0, 100, 50]\n");
        let src = Patcher::source_at(&note, "elements.note.text").unwrap();
        let patched = apply(&note, &[edit_paragraphs("elements.note.text", src.as_deref(), &[before, after])]);
        assert!(patched.contains(&format!("      {first}\n      {second}\n")), "case {written}: got:\n{patched}");
    }
}

#[test]
fn undoing_text_written_as_a_block_restores_the_line_it_was_written_on() {
    let line = "elements:\n  - id: head\n    text: Revenue by year\n    style: section_head\n";
    let block = "elements:\n  - id: head\n    text: |-\n      Revenue\n      by year\n    style: section_head\n";
    let split = edit_paragraphs("elements.head.text", Some("Revenue by year"), &["Revenue", "by year"]);
    let joined = edit_paragraphs(
        "elements.head.text",
        Patcher::source_at(block, "elements.head.text").unwrap().as_deref(),
        &["Revenue by year"],
    );
    assert_eq!(undo(line, &[split]), line);
    assert_eq!(undo(block, &[joined]), block);
}

#[test]
fn joining_two_paragraphs_writes_them_on_one_line() {
    let src = Patcher::source_at(SLIDE, "elements.takeaway.text").unwrap();
    let patched = apply(SLIDE, &[edit_paragraphs("elements.takeaway.text", src.as_deref(), &["Revenue of $11.4B in \u{FFFC}, up 33% on 2024"])]);
    assert!(patched.ends_with("      {.lead}\n      Revenue of [$11.4B]{.positive} in ${date}, up **33%** on 2024"));
}

#[test]
fn splitting_text_written_on_one_line_writes_it_as_a_block() {
    let note = "elements:\n  - id: note\n    text: Plain words\n    frame: [0, 0, 100, 50]\n";
    let patched = apply(note, &[edit_paragraphs("elements.note.text", Some("Plain words"), &["Plain", "words"])]);
    assert_eq!(patched, "elements:\n  - id: note\n    text: |-\n      Plain\n      words\n    frame: [0, 0, 100, 50]\n");
}

#[test]
fn a_plain_title_that_needs_quotes_after_an_edit_gets_them() {
    let patched = apply(SLIDE, &[edit_paragraphs("title", Some("Connectivity revenue nearly tripled"), &["Connectivity: revenue nearly tripled"])]);
    assert_eq!(changed(SLIDE, &patched), vec!["title: \"Connectivity: revenue nearly tripled\""]);
}

#[test]
fn undo_redo_and_conflict_on_moves_and_rewords() {
    assert_eq!(undo(SLIDE, &[edit_numbers("elements.chart.frame", Some("left"), &[52.0, 110.0, 400.0, 300.0])]), SLIDE);
    assert_eq!(undo(SLIDE, &[edit_numbers("title.frame", None, &[40.0, 30.0, 800.0, 44.0])]), SLIDE);
    let title_map = "layout: content\ntitle:\n  text: Revenue\n  size: 30\n";
    assert_eq!(undo(title_map, &[edit_numbers("title.frame", None, &[40.0, 30.0, 800.0, 44.0])]), title_map);
    assert_eq!(
        undo(
            SLIDE,
            &[
                edit_numbers("elements.arrow.line.from", Some("[100, 200]"), &[110.0, 210.0]),
                edit_numbers("elements.arrow.line.to", Some("[300, 200]"), &[310.0, 210.0]),
            ]
        ),
        SLIDE
    );
    let src = Patcher::source_at(SLIDE, "elements.takeaway.text").unwrap();
    assert_eq!(
        undo(SLIDE, &[edit_paragraphs("elements.takeaway.text", src.as_deref(), &["Sales of $11.4B in \u{FFFC}", "Up 33% on 2024 alone"])]),
        SLIDE
    );

    let moved = Patcher::apply(SLIDE, &[edit_numbers("title.frame", None, &[40.0, 30.0, 800.0, 44.0])], &ctx()).unwrap();
    let undone = Patcher::apply(&moved.text, &moved.undo, &ctx()).unwrap();
    let redone = Patcher::apply(&undone.text, &undone.undo, &ctx()).unwrap();
    assert_eq!(redone.text, moved.text);
    assert_eq!(Patcher::apply(&redone.text, &redone.undo, &ctx()).unwrap().text, SLIDE);

    let moved_chart = Patcher::apply(SLIDE, &[edit_numbers("elements.chart.frame", Some("left"), &[52.0, 110.0, 400.0, 300.0])], &ctx()).unwrap();
    let edited_conflict = moved_chart.text.replace("[52, 110, 400, 300]", "right");
    assert!(Patcher::apply(&edited_conflict, &moved_chart.undo, &ctx()).unwrap_err().conflict);

    let edited_elsewhere = moved_chart.text.replace("end: arrow", "end: none");
    assert_eq!(
        Patcher::apply(&edited_elsewhere, &moved_chart.undo, &ctx()).unwrap().text,
        SLIDE.replace("end: arrow", "end: none")
    );
}

#[test]
fn deleting_and_undoing_elements() {
    let src = Patcher::source_at(SLIDE, "elements.arrow").unwrap();
    let patched = apply(SLIDE, &[edit_delete("elements.arrow", src.as_deref())]);
    assert_eq!(
        patched,
        SLIDE.replace("  - id: arrow\n    line: { from: [100, 200], to: [300, 200] }\n    end: arrow\n", "")
    );

    for id in ["chart", "arrow", "takeaway"] {
        let path = format!("elements.{id}");
        let s = Patcher::source_at(SLIDE, &path).unwrap();
        assert_eq!(undo(SLIDE, &[edit_delete(&path, s.as_deref())]), SLIDE);
    }

    let spaced = "elements:\n  - id: one\n    text: One\n\n  - id: two\n    text: |\n      Two\n\n  - id: three\n    text: Three";
    for id in ["one", "two", "three"] {
        let path = format!("elements.{id}");
        let s = Patcher::source_at(spaced, &path).unwrap();
        let deleted = Patcher::apply(spaced, &[edit_delete(&path, s.as_deref())], &ctx()).unwrap();
        assert!(!deleted.text.contains("\n\n\n"));
        assert_eq!(Patcher::apply(&deleted.text, &deleted.undo, &ctx()).unwrap().text, spaced);
    }

    let stacked = "title: Hall\nelements:\n  - id: photo\n    picture: hall.png\n    frame: [0, 0, 960, 540]\n  - title\n  - id: note\n    text: On top";
    let del = edit_delete("elements.note", Patcher::source_at(stacked, "elements.note").unwrap().as_deref());
    assert_eq!(undo(stacked, &[del]), stacked);

    let single = "title: Alone\nelements:\n  - id: note\n    text: The only one";
    let del_single = edit_delete("elements.note", Patcher::source_at(single, "elements.note").unwrap().as_deref());
    let deleted = Patcher::apply(single, &[del_single], &ctx()).unwrap();
    assert_eq!(deleted.text, "title: Alone\nelements: []");
    assert_eq!(Patcher::apply(&deleted.text, &deleted.undo, &ctx()).unwrap().text, single);

    let edited = SLIDE.replace("end: arrow", "end: none");
    assert!(Patcher::apply(&edited, &[edit_delete("elements.arrow", src.as_deref())], &ctx()).unwrap_err().conflict);

    let deleted_arrow = Patcher::apply(SLIDE, &[edit_delete("elements.arrow", src.as_deref())], &ctx()).unwrap();
    let edited_beside = deleted_arrow.text.replace("frame: left", "frame: right");
    assert_eq!(Patcher::apply(&edited_beside, &deleted_arrow.undo, &ctx()).unwrap().text, SLIDE.replace("frame: left", "frame: right"));

    let chart_src = Patcher::source_at(&deleted_arrow.text, "elements.chart").unwrap();
    let removed_before = apply(&deleted_arrow.text, &[edit_delete("elements.chart", chart_src.as_deref())]);
    assert!(Patcher::apply(&removed_before, &deleted_arrow.undo, &ctx()).unwrap_err().conflict);

    let del_take = Patcher::apply(
        SLIDE,
        &[edit_delete("elements.takeaway", Patcher::source_at(SLIDE, "elements.takeaway").unwrap().as_deref())],
        &ctx(),
    )
    .unwrap();
    let undone_take = Patcher::apply(&del_take.text, &del_take.undo, &ctx()).unwrap();
    let redone_take = Patcher::apply(&undone_take.text, &undone_take.undo, &ctx()).unwrap();
    assert_eq!(redone_take.text, del_take.text);
}

#[test]
fn formatting_text_bold_italic_underline() {
    assert_eq!(changed(SLIDE, &apply(SLIDE, &[edit_format("bold", true, 0, 0, 7, SLIDE, None)])), vec!["      **Revenue** of [$11.4B]{.positive} in ${date}"]);
    assert_eq!(changed(SLIDE, &apply(SLIDE, &[edit_format("italic", true, 0, 7, 11, SLIDE, None)])), vec!["      Revenue *of* [$11.4B]{.positive} in ${date}"]);
    assert_eq!(changed(SLIDE, &apply(SLIDE, &[edit_format("underline", true, 0, 18, 20, SLIDE, None)])), vec!["      Revenue of [$11.4B]{.positive} [in]{underline=true} ${date}"]);
    assert_eq!(changed(SLIDE, &apply(SLIDE, &[edit_format("bold", true, 0, 11, 17, SLIDE, None)])), vec!["      Revenue of [**$11.4B**]{.positive} in ${date}"]);
    assert_eq!(changed(SLIDE, &apply(SLIDE, &[edit_format("bold", false, 1, 3, 6, SLIDE, None)])), vec!["      - Up 33% on 2024"]);

    let all_bold = SLIDE.replace("- Up **33%** on 2024", "- **Up 33% on 2024**");
    assert_eq!(changed(&all_bold, &apply(&all_bold, &[edit_format("bold", false, 1, 3, 6, &all_bold, None)])), vec!["      - **Up** 33% **on 2024**"]);

    let bold_field = SLIDE.replace("in ${date}", "in **${date}**");
    assert_eq!(changed(&bold_field, &apply(&bold_field, &[edit_format("bold", false, 0, 21, 22, &bold_field, None)])), vec!["      Revenue of [$11.4B]{.positive} in ${date}"]);

    let italic_span = SLIDE.replace("- Up **33%** on 2024", "- Up *[33%]{underline=true}* on 2024");
    assert_eq!(changed(&italic_span, &apply(&italic_span, &[edit_format("italic", false, 1, 3, 6, &italic_span, None)])), vec!["      - Up [33%]{underline=true} on 2024"]);

    let nested_u = SLIDE.replace("- Up **33%** on 2024", "- [Up[ ]{underline=true}33%]{underline=true} on 2024");
    assert_eq!(changed(&nested_u, &apply(&nested_u, &[edit_format("underline", false, 1, 0, 6, &nested_u, None)])), vec!["      - Up 33% on 2024"]);

    let absorb_u = SLIDE.replace("- Up **33%** on 2024", "- Up[ ]{underline=true}33% on 2024");
    assert_eq!(changed(&absorb_u, &apply(&absorb_u, &[edit_format("underline", true, 1, 0, 6, &absorb_u, None)])), vec!["      - [Up 33%]{underline=true} on 2024"]);

    assert_eq!(
        changed(SLIDE, &apply(SLIDE, &[edit_format("bold", true, 0, 0, 5, SLIDE, Some(&["Sales of $11.4B in \u{FFFC}", "Up 33% on 2024"]))])),
        vec!["      **Sales** of [$11.4B]{.positive} in ${date}"]
    );
    assert_eq!(
        changed(SLIDE, &apply(SLIDE, &[edit_format("bold", false, 1, 5, 6, SLIDE, Some(&["Revenue of $11.4B in \u{FFFC}", "Up 33x% on 2024"]))])),
        vec!["      - Up **33**x**%** on 2024"]
    );

    let mut both = edit_format("bold", true, 0, 0, 7, SLIDE, None);
    both.formats = Some(vec![
        TextFormat { mark: "bold".into(), on: true, ranges: vec![FormatRange { paragraph: 0, start: 0, end: 7 }] },
        TextFormat { mark: "italic".into(), on: true, ranges: vec![FormatRange { paragraph: 0, start: 0, end: 7 }] },
    ]);
    assert_eq!(changed(SLIDE, &apply(SLIDE, &[both])), vec!["      ***Revenue*** of [$11.4B]{.positive} in ${date}"]);
    assert_eq!(undo(SLIDE, &[edit_format("bold", true, 0, 0, 7, SLIDE, None)]), SLIDE);

    let style_err = Patcher::apply(SLIDE, &[edit_format("bold", false, 0, 0, 7, SLIDE, None)], &ctx()).unwrap_err();
    assert_eq!(style_err.message, "that text is bold by its style, so bold can't be turned off here");

    let mut title_fmt = edit_paragraphs("title", Some("Connectivity revenue nearly tripled"), &["Connectivity revenue nearly tripled"]);
    title_fmt.formats = Some(vec![TextFormat { mark: "bold".into(), on: true, ranges: vec![FormatRange { paragraph: 0, start: 0, end: 12 }] }]);
    let title_err = Patcher::apply(SLIDE, &[title_fmt], &ctx()).unwrap_err();
    assert!(title_err.message.contains("layout"));
}

#[test]
fn reordering_deleting_and_restoring_slides() {
    let (moved, _) = Patcher::move_slide(
        DECK,
        &SlideMove {
            slide: "segments".into(),
            from: Some(ListEntry::slide("revenue")),
            to: Some(ListEntry::section("Financial performance")),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        moved,
        DECK.replace("  - revenue   # the chart slide\n  - segments\n", "  - segments\n  - revenue   # the chart slide\n")
    );

    let (joined, _) = Patcher::move_slide(
        DECK,
        &SlideMove {
            slide: "cover".into(),
            from: None,
            to: Some(ListEntry::section("Capital allocation")),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(joined, DECK.replace("  - cover\n", "").replace("allocation\n", "allocation\n  - cover\n"));

    let (first, _) = Patcher::move_slide(
        DECK,
        &SlideMove {
            slide: "capital".into(),
            from: Some(ListEntry::section("Capital allocation")),
            to: None,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(first, DECK.replace("\n  - capital", "").replace("slides:\n", "slides:\n  - capital\n"));

    let (m2, u2) = Patcher::move_slide(
        DECK,
        &SlideMove {
            slide: "revenue".into(),
            from: Some(ListEntry::section("Financial performance")),
            to: Some(ListEntry::slide("capital")),
            ..Default::default()
        },
    )
    .unwrap();
    let (undone, redo) = Patcher::move_slide(&m2, &u2.unwrap()).unwrap();
    assert_eq!(undone, DECK);
    assert_eq!(Patcher::move_slide(&undone, &redo.unwrap()).unwrap().0, m2);

    let crlf_deck = DECK.trim_end_matches('\n').replace('\n', "\r\n");
    let (crlf_moved, _) = Patcher::move_slide(
        &crlf_deck,
        &SlideMove {
            slide: "capital".into(),
            from: Some(ListEntry::section("Capital allocation")),
            to: Some(ListEntry::slide("cover")),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        crlf_moved,
        crlf_deck.replace("\r\n  - capital", "").replace("  - cover\r\n", "  - cover\r\n  - capital\r\n")
    );

    let (noop, noop_undo) = Patcher::move_slide(
        DECK,
        &SlideMove {
            slide: "segments".into(),
            from: Some(ListEntry::slide("revenue")),
            to: Some(ListEntry::slide("revenue")),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(noop, DECK);
    assert!(noop_undo.is_none());

    assert!(Patcher::move_slide(DECK, &SlideMove { slide: "segments".into(), from: Some(ListEntry::slide("cover")), to: None, ..Default::default() }).unwrap_err().conflict);
    assert!(Patcher::move_slide(DECK, &SlideMove { slide: "cover".into(), from: None, to: Some(ListEntry::slide("margins")), ..Default::default() }).unwrap_err().conflict);

    let dup_sec = DECK.replace("Capital allocation", "Financial performance");
    assert!(!Patcher::move_slide(&dup_sec, &SlideMove { slide: "cover".into(), from: None, to: Some(ListEntry::section("Financial performance")), ..Default::default() }).unwrap_err().conflict);

    let flow_deck = "name: Board update\nslides: [cover, revenue]\n";
    assert!(!Patcher::move_slide(flow_deck, &SlideMove { slide: "revenue".into(), from: Some(ListEntry::slide("cover")), to: None, ..Default::default() }).unwrap_err().conflict);

    let (deleted, del_undo) = Patcher::move_slide(
        DECK,
        &SlideMove {
            slide: "revenue".into(),
            from: Some(ListEntry::section("Financial performance")),
            delete: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(deleted, DECK.replace("  - revenue   # the chart slide\n", ""));
    assert_eq!(
        del_undo.unwrap(),
        SlideMove {
            slide: "revenue".into(),
            from: None,
            to: Some(ListEntry::section("Financial performance")),
            restore: Some(String::new()),
            ..Default::default()
        }
    );

    let del_seg = DECK.replace("  - capital", "  - capital\n").replace("  - segments\n", "");
    let (restored, rest_undo) = Patcher::move_slide(
        &del_seg,
        &SlideMove {
            slide: "segments".into(),
            to: Some(ListEntry::slide("revenue")),
            restore: Some("title: Segments\n".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(restored, DECK.replace("  - capital", "  - capital\n"));
    assert_eq!(
        rest_undo.unwrap(),
        SlideMove {
            slide: "segments".into(),
            from: Some(ListEntry::slide("revenue")),
            delete: true,
            ..Default::default()
        }
    );

    let del_seg2 = DECK.replace("  - segments\n", "");
    let (quoted_rest, _) = Patcher::move_slide(
        &del_seg2,
        &SlideMove {
            slide: "#draft".into(),
            to: Some(ListEntry::slide("revenue")),
            restore: Some("title: Draft\n".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(quoted_rest.contains("  - \"#draft\"\n"));
    assert_eq!(
        Patcher::move_slide(&quoted_rest, &SlideMove { slide: "#draft".into(), from: Some(ListEntry::slide("revenue")), delete: true, ..Default::default() }).unwrap().0,
        del_seg2
    );

    let no_break = DECK.trim_end_matches('\n').replace("\n  - capital", "");
    let (last, _) = Patcher::move_slide(&no_break, &SlideMove { slide: "capital".into(), to: Some(ListEntry::section("Capital allocation")), restore: Some(String::new()), ..Default::default() }).unwrap();
    let (first2, _) = Patcher::move_slide(&no_break, &SlideMove { slide: "capital".into(), to: None, restore: Some(String::new()), ..Default::default() }).unwrap();
    assert_eq!(last, format!("{no_break}\n  - capital"));
    assert_eq!(first2, no_break.replace("slides:\n", "slides:\n  - capital\n"));

    let only_slide = "name: Board update\nslides:\n  - section: Opening\n  - cover\n";
    assert!(!Patcher::move_slide(only_slide, &SlideMove { slide: "cover".into(), from: Some(ListEntry::section("Opening")), delete: true, ..Default::default() }).unwrap_err().conflict);
    assert!(Patcher::move_slide(DECK, &SlideMove { slide: "segments".into(), from: Some(ListEntry::slide("cover")), delete: true, ..Default::default() }).unwrap_err().conflict);
    assert!(Patcher::move_slide(DECK, &SlideMove { slide: "segments".into(), to: Some(ListEntry::slide("cover")), restore: Some(String::new()), ..Default::default() }).unwrap_err().conflict);
}

#[test]
fn line_endings_and_a_byte_order_mark_survive_a_patch() {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("pintura_patcher_bom_{nanos}"));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("slide.yaml");
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(SLIDE.replace('\n', "\r\n").as_bytes());
    fs::write(&path, &bytes).unwrap();

    Patcher::apply_to_file(
        &path,
        &[edit_numbers("elements.chart.frame", Some("left"), &[52.0, 110.0, 400.0, 300.0])],
        &ctx(),
        None,
    )
    .unwrap();

    let after = fs::read(&path).unwrap();
    assert_eq!(&after[..3], &[0xEF, 0xBB, 0xBF]);
    let text = std::str::from_utf8(&after[3..]).unwrap();
    assert_eq!(text, SLIDE.replace("frame: left", "frame: [52, 110, 400, 300]").replace('\n', "\r\n"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn reverting_elements_titles_and_whole_slides() {
    let revert = |text: &str, original: &str, path: Option<&str>| -> String {
        let edits = Patcher::revert(text, original, path).unwrap();
        apply(text, &edits)
    };

    let edited = SLIDE
        .replace("frame: [490, 100, 430, 170]", "frame: [500, 120, 400, 170]")
        .replace("- Up **33%** on 2024", "- Up **40%** on 2024")
        .replace("frame: left", "frame: [40, 100, 430, 380]");
    assert_eq!(revert(&edited, SLIDE, Some("elements.takeaway")), SLIDE.replace("frame: left", "frame: [40, 100, 430, 380]"));

    let orig_nl = format!("{SLIDE}\n");
    let added = format!("{orig_nl}  - id: note\n    text: A note\n    frame: [40, 400, 300, 40]\n");
    assert_eq!(revert(&added, &orig_nl, Some("elements.note")), orig_nl);

    let del_arrow = apply(SLIDE, &[edit_delete("elements.arrow", Patcher::source_at(SLIDE, "elements.arrow").unwrap().as_deref())]);
    assert_eq!(revert(&del_arrow, SLIDE, Some("elements.arrow")), SLIDE);

    let orig_one = "layout: content\nelements:\n  - id: note\n    text: A note\n";
    let empty_one = "layout: content\nelements: []\n";
    assert_eq!(revert(empty_one, orig_one, Some("elements.note")), orig_one);

    let title_edited = SLIDE.replace("title: Connectivity revenue nearly tripled", "title: Revenue tripled");
    assert_eq!(revert(&title_edited, SLIDE, Some("title")), SLIDE);

    let unchanged_other = SLIDE.replace("frame: left", "frame: [40, 100, 430, 380]");
    assert!(Patcher::revert(&unchanged_other, SLIDE, Some("elements.takeaway")).unwrap().is_empty());

    let whole_edited = SLIDE.replace("layout: content", "layout: two-column").replace("frame: left", "frame: right");
    let rev = Patcher::apply(&whole_edited, &Patcher::revert(&whole_edited, SLIDE, None).unwrap(), &ctx()).unwrap();
    assert_eq!(rev.text, SLIDE);
    assert_eq!(Patcher::apply(&rev.text, &rev.undo, &ctx()).unwrap().text, whole_edited);

    let whole_conflict_orig = SLIDE.replace("layout: content", "layout: two-column");
    let rev_edits = Patcher::revert(&whole_conflict_orig, SLIDE, None).unwrap();
    assert!(Patcher::apply(&whole_conflict_orig.replace("frame: left", "frame: right"), &rev_edits, &ctx()).unwrap_err().conflict);
}

#[test]
fn fill_outline_alignment_and_style() {
    assert_eq!(changed(SHAPES, &apply(SHAPES, &[edit_value("elements.step.fill", Some("accent1"), "accent2 lighter 40")])), vec!["    fill: accent2 lighter 40"]);
    assert_eq!(changed(SHAPES, &apply(SHAPES, &[edit_value("elements.step.fill", Some("accent1"), "#C0392B")])), vec!["    fill: \"#C0392B\""]);
    assert_eq!(
        apply(SHAPES, &[edit_value("elements.note.fill", None, "light2")]),
        SHAPES.replace("[320, 120, 200, 56]\n", "[320, 120, 200, 56]\n    fill: light2\n")
    );
    assert_eq!(changed(SHAPES, &apply(SHAPES, &[edit_value("elements.note.stroke.width", Some("1.5"), "3")])), vec!["    stroke: { color: accent3, width: 3 }"]);
    assert_eq!(
        changed(SHAPES, &apply(SHAPES, &[edit_value("elements.step.stroke.color", None, "dark1"), edit_value("elements.step.stroke.width", None, "1")])),
        vec!["    stroke: { color: dark1, width: 1 }"]
    );
    assert_eq!(apply(SHAPES, &[edit_value("elements.link.stroke.width", None, "2.25")]), format!("{SHAPES}\n    stroke: {{ width: 2.25 }}"));
    assert_eq!(changed(SHAPES, &apply(SHAPES, &[edit_value("elements.note.stroke", Some("{ color: accent3, width: 1.5 }"), "none")])), vec!["    stroke: none"]);
    assert_eq!(
        undo(SHAPES, &[edit_value("elements.step.stroke.color", None, "dark1"), edit_value("elements.step.stroke.width", None, "1"), edit_value("elements.note.fill", None, "light2")]),
        SHAPES
    );
    assert!(Patcher::apply(SHAPES, &[edit_value("elements.step.fill", Some("accent4"), "accent2")], &ctx()).unwrap_err().conflict);

    assert_eq!(apply(SLIDE, &[edit_value("elements.takeaway.align", None, "center")]), SLIDE.replace("[490, 100, 430, 170]\n", "[490, 100, 430, 170]\n    align: center\n"));
    assert_eq!(apply(SLIDE, &[edit_value("elements.takeaway.style", None, "lead")]), SLIDE.replace("[490, 100, 430, 170]\n", "[490, 100, 430, 170]\n    style: lead\n"));
    assert_eq!(changed(SLIDE, &apply(SLIDE, &[edit_value("title.align", None, "center")])), vec!["title: { text: Connectivity revenue nearly tripled, align: center }"]);
    assert_eq!(changed(SLIDE, &apply(SLIDE, &[edit_value("placeholders.kicker.align", None, "right")])), vec!["  kicker: { text: \"Board update, ${date}\", align: right }"]);
    assert_eq!(undo(SLIDE, &[edit_value("title.align", None, "center")]), SLIDE);

    let multiline = "layout: content\ntitle:\n  text: |\n    First line\n    Second line";
    let patched = apply(multiline, &[edit_numbers("title.frame", None, &[40.0, 20.0, 600.0, 60.0])]);
    assert_eq!(patched, "layout: content\ntitle:\n  frame: [40, 20, 600, 60]\n  text: |\n    First line\n    Second line");
}

#[test]
fn multibyte_unicode_edits_and_formatting_preserve_utf8_boundaries() {
    let slide = "elements:\n  - id: note\n    text: |\n      Anthropic \u{2013} maker of **Claude** \u{00D7} 12\u{00A0}x\n";
    let src = Patcher::source_at(slide, "elements.note.text").unwrap();
    let patched = apply(
        slide,
        &[edit_paragraphs("elements.note.text", src.as_deref(), &["Anthropic \u{2013} creator of Claude \u{00D7} 15\u{00A0}x"])],
    );
    assert_eq!(
        patched,
        "elements:\n  - id: note\n    text: |\n      Anthropic \u{2013} creator of **Claude** \u{00D7} 15\u{00A0}x\n"
    );
}
