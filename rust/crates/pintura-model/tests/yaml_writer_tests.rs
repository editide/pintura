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
