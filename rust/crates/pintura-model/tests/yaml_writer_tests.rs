use indexmap::IndexMap;
use pintura_model::{SourceFile, YamlValue, YamlWriter};

#[test]
fn text_with_a_line_break_or_control_character_reads_back_as_written() {
    let cases = [
        "Q2 2026\rBoard",
        "Q2 2026\u{2028}Board",
        "Q2 2026\u{0085}Board",
        "first\nsecond\rthird",
        "bell\u{0007}",
    ];
    for text in cases {
        let mut map = IndexMap::new();
        map.insert("text".to_string(), YamlValue::from(text));
        map.insert("items".to_string(), YamlValue::List(vec![YamlValue::from(text)]));

        let yaml = YamlWriter::write(&map);
        let root = SourceFile::new("test.yaml", "test.yaml")
            .load_text(yaml, "slides")
            .expect("valid yaml");
        let mut m = root.as_map().expect("map");
        assert_eq!(m.require("text").unwrap().as_string().unwrap(), text);
        let items = m.require("items").unwrap().as_list().unwrap();
        assert_eq!(items[0].as_string().unwrap(), text);
    }
}

#[test]
fn a_very_small_or_large_number_is_written_with_an_exponent() {
    let cases = [
        (0.0001, "0.0001"),
        (0.000001, "1E-06"),
        (0.0000025, "2.5E-06"),
        (1e16, "10000000000000000"),
        (1e21, "1E+21"),
        (-0.0, "0"),
    ];
    for (value, written) in cases {
        assert_eq!(YamlWriter::number(value), written);
    }
}

#[test]
fn a_quoted_text_escapes_the_characters_a_reader_cant_see() {
    assert_eq!(YamlWriter::quoted("MMMM\u{A0}D “é” 😀\u{7F}"), r#""MMMM\u00A0D “é” \uD83D\uDE00\u007F""#);
}
