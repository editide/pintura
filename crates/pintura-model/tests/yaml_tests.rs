use pintura_model::{Origin, PlainNumber, ScalarStyle, SourceFile, YamlNode, line_start};

#[test]
fn columns_are_one_indexed_and_utf8_spans_are_exact() {
    let text = "title: \"• Revenue – Q1…\"\nitems:\n  - one\n  - two\n";
    let file = SourceFile::new("/tmp/slide.yaml", "slide.yaml");
    let doc = file.load_text(text, "slides").unwrap();
    let mut map = doc.as_map().unwrap();

    let title = map.require("title").unwrap();
    assert_eq!(title.origin().line, 1);
    assert_eq!(title.origin().column, 8);
    assert_eq!(title.span(), "\"• Revenue – Q1…\"");
    assert_eq!(title.as_string().unwrap(), "• Revenue – Q1…");

    let items = map.require("items").unwrap();
    assert_eq!(items.span(), "- one\n  - two");
    let list = items.as_list().unwrap();
    assert_eq!(list[0].origin().line, 3);
    assert_eq!(list[0].origin().column, 5);
    assert_eq!(list[1].as_string().unwrap(), "two");

    map.done().unwrap();
}

#[test]
fn empty_and_comment_only_yaml_load_as_empty_mapping() {
    let file = SourceFile::new("/tmp/empty.yaml", "empty.yaml");
    for text in ["", "   \n", "# just a comment\n# second line\n"] {
        let doc = file.load_text(text, "slides").unwrap();
        assert!(doc.is_map(), "expected map for {text:?}");
        let map = doc.as_map().unwrap();
        assert!(map.raw_entries().is_empty());
        map.done().unwrap();
    }
}

#[test]
fn empty_plain_scalar_value_coerces_to_empty_map_while_tilde_and_null_stay_strings() {
    let text = "styles:\nformats:\n  a: ~\n  b: null\n  c: \"none\"\n  d: none\n";
    let file = SourceFile::new("/tmp/styles.yaml", "styles.yaml");
    let doc = file.load_text(text, "styles").unwrap();
    let mut map = doc.as_map().unwrap();

    let styles = map.require("styles").unwrap();
    assert_eq!(styles.as_string().unwrap(), "");
    assert!(!styles.is_none());
    let styles_map = styles.as_map().unwrap();
    assert!(styles_map.raw_entries().is_empty());

    let mut formats = map.require("formats").unwrap().as_map().unwrap();
    let a = formats.require("a").unwrap();
    assert_eq!(a.as_string().unwrap(), "~");
    assert!(!a.is_none());
    assert!(a.as_map().is_err());

    let b = formats.require("b").unwrap();
    assert_eq!(b.as_string().unwrap(), "null");

    let c = formats.require("c").unwrap();
    assert_eq!(c.as_string().unwrap(), "none");
    assert!(!c.is_none(), "quoted \"none\" is not plain none");

    let d = formats.require("d").unwrap();
    assert!(d.is_none());
}

#[test]
fn flow_sequences_and_mappings_detect_flow_and_compute_extent() {
    let text = "elements:\n  - { id: box, frame: [10, 20, 30, 40] }\n";
    let file = SourceFile::new("/tmp/slide.yaml", "slide.yaml");
    let doc = file.load_text(text, "slides").unwrap();
    let mut map = doc.as_map().unwrap();
    let list = map.require("elements").unwrap().as_list().unwrap();
    let el = &list[0];
    assert!(matches!(el.yaml, YamlNode::Mapping { flow: true, .. }));
    assert_eq!(el.span(), "{ id: box, frame: [10, 20, 30, 40] }");
    let mut el_map = el.as_map().unwrap();
    let frame = el_map.require("frame").unwrap();
    assert!(matches!(frame.yaml, YamlNode::Sequence { flow: true, .. }));
    assert_eq!(frame.span(), "[10, 20, 30, 40]");
    assert_eq!(
        frame.as_numbers(4, "[x, y, w, h]").unwrap(),
        vec![10.0, 20.0, 30.0, 40.0]
    );
}

#[test]
fn invalid_yaml_near_flow_markup_includes_quoting_hint() {
    let text = "text: [$4.4B]{.positive} of income\n";
    let file = SourceFile::new("/tmp/slide.yaml", "slide.yaml");
    let err = file.load_text(text, "slides").unwrap_err();
    assert!(
        err.problem
            .contains("; quote text starting with [ or {, or write it as a block scalar (|)"),
        "got: {}",
        err.problem
    );
    assert_eq!(err.origin.file, "slide.yaml");
    assert_eq!(err.topic, "slides");
}

#[test]
fn unknown_keys_report_exact_key_line_and_column_in_order() {
    let text = "layout: content\ncolour: accent1\nextra: 1\n";
    let file = SourceFile::new("/tmp/two.yaml", "deck/slides/two.yaml");
    let doc = file.load_text(text, "slides").unwrap();
    let mut map = doc.as_map().unwrap();
    let _ = map.take("layout");
    let err = map.done().unwrap_err();
    assert_eq!(err.problem, "unknown key colour");
    assert_eq!(err.origin, Origin::new("deck/slides/two.yaml", 2, 1));
    assert_eq!(
        err.to_string(),
        "unknown key colour in deck/slides/two.yaml:2; see pintura --docs slides"
    );
}

#[test]
fn scalar_number_boolean_and_block_rules_match_csharp() {
    let text = "num: 12.5\nquoted_num: \"12.5\"\nflag: true\nquoted_flag: \"true\"\nbody: |\n  line 1\n  line 2\n";
    let file = SourceFile::new("/tmp/test.yaml", "test.yaml");
    let doc = file.load_text(text, "slides").unwrap();
    let mut map = doc.as_map().unwrap();

    assert_eq!(map.require("num").unwrap().as_number().unwrap(), 12.5);
    assert!(map.require("quoted_num").unwrap().as_number().is_err());
    assert!(map.require("flag").unwrap().as_boolean().unwrap());
    assert!(map.require("quoted_flag").unwrap().as_boolean().is_err());
    let body = map.require("body").unwrap();
    assert!(body.is_block());
    assert!(matches!(
        body.yaml,
        YamlNode::Scalar {
            style: ScalarStyle::Literal,
            ..
        }
    ));

    assert_eq!(PlainNumber::try_parse("42.5"), Some(42.5));
    assert_eq!(PlainNumber::try_parse("NaN"), None);
    assert_eq!(PlainNumber::try_parse("Infinity"), None);
    assert_eq!(PlainNumber::try_parse("-inf"), None);
    assert_eq!(PlainNumber::try_parse("  "), None);
}

#[test]
fn line_start_finds_beginning_of_line() {
    let text = "layout: content\nrejected: p1\ntitle: Hello\n";
    let idx = text.find("rejected").unwrap();
    assert_eq!(line_start(text, idx), 16);
    assert_eq!(line_start(text, 0), 0);
    assert_eq!(line_start("\nabc", 1), 1);
}

#[test]
fn block_scalars_start_at_indicator_and_match_yamldotnet_extent() {
    let text = "\
layout: content
elements:
  - id: b1
    text: |
      hello
    frame: [10, 10, 100, 50]
  - id: b2
    text: |-
      strip
    frame: [10, 70, 100, 50]
  - id: b3
    text: |+
      keep

    frame: [10, 130, 100, 50]
  - id: b4
    text: |

      leadblank
    frame: [10, 190, 100, 50]
  - id: b5
    text: >2- # > tricky | comment
        folded
    frame: [10, 250, 100, 50]
  - id: b6
    text: |
    frame: [10, 310, 100, 50]
  - id: b7
    frame: [10, 370, 100, 50]
    text: |
      last";

    let file = SourceFile::new("/tmp/s.yaml", "s.yaml");
    let doc = file.load_text(text, "slides").unwrap();
    let mut map = doc.as_map().unwrap();
    let list = map.require("elements").unwrap().as_list().unwrap();

    let check = |idx: usize, expected_line: usize, expected_col: usize, expected_span: &str| {
        let mut m = list[idx].as_map().unwrap();
        let node = m.require("text").unwrap();
        let origin = node.origin();
        assert_eq!(origin.line, expected_line, "b{} line", idx + 1);
        assert_eq!(origin.column, expected_col, "b{} col", idx + 1);
        assert_eq!(origin.source.as_deref(), Some(expected_span), "b{} span", idx + 1);
        assert!(node.is_block());
    };

    check(0, 4, 11, "|\n      hello\n");
    check(1, 8, 11, "|-\n      strip\n");
    check(2, 12, 11, "|+\n      keep\n\n");
    check(3, 17, 11, "|\n\n      leadblank\n");
    check(4, 22, 11, ">2- # > tricky | comment\n        folded\n");
    check(5, 26, 11, "|\n");
    check(6, 30, 11, "|\n      last");

    // Empty block scalar at EOF
    let eof_empty = "text: |\n";
    let eof_doc = file.load_text(eof_empty, "slides").unwrap();
    let eof_node = eof_doc.as_map().unwrap().require("text").unwrap();
    assert_eq!(eof_node.origin().line, 1);
    assert_eq!(eof_node.origin().column, 7);
    assert_eq!(eof_node.span(), "|\n");
}

#[test]
fn an_anchored_or_tagged_value_spans_only_its_content() {
    let text = "\
frame: &frame [1, 2]
style: !!str lead
text: &words |
  hello
line: &line # shared
  { from: a }
copy: *frame
nested: &nested
  &key k: v
";
    let file = SourceFile::new("/tmp/s.yaml", "s.yaml");
    let mut map = file.load_text(text, "slides").unwrap().as_map().unwrap();

    for (key, line, column, span) in [
        ("frame", 1, 15, "[1, 2]"),
        ("style", 2, 14, "lead"),
        ("text", 3, 14, "|\n  hello\n"),
        ("line", 6, 3, "{ from: a }"),
        ("copy", 1, 15, "[1, 2]"),
        ("nested", 9, 3, "&key k: v"),
    ] {
        let origin = map.require(key).unwrap().origin();
        assert_eq!((origin.line, origin.column, origin.source.as_deref()), (line, column, Some(span)), "{key}");
    }
}

#[test]
fn duplicate_mapping_keys_report_yamldotnet_error_and_line() {
    let file = SourceFile::new("/tmp/s1.yaml", "slides/s1.yaml");
    let err = file
        .load_text("layout: content\ntitle: A\ntitle: B\n", "slides")
        .unwrap_err();
    assert_eq!(err.problem, "invalid YAML (Duplicate key title)");
    assert_eq!(err.origin.line, 3);
    assert_eq!(err.origin.column, 1);
    assert_eq!(err.topic, "slides");
}

#[test]
fn all_repo_presentation_and_theme_yamls_parse_cleanly() {
    let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        ;
    let mut count = 0usize;
    for dir_name in ["presentations", "themes"] {
        let base = repo_root.join(dir_name);
        let mut stack = vec![base];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir).unwrap().flatten() {
                let p = entry.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().and_then(|e| e.to_str()) == Some("yaml") {
                    let sf = SourceFile::for_path(&p, repo_root, None);
                    let node = sf.load("slides").unwrap_or_else(|e| {
                        panic!("failed to parse {}: {e}", p.display());
                    });
                    assert!(
                        node.is_map() || node.is_list(),
                        "unexpected root node in {}",
                        p.display()
                    );
                    count += 1;
                }
            }
        }
    }
    assert!(count > 10, "expected >10 repo yaml files, found {count}");
}
