use chrono::NaiveDate;
use pintura_model::{
    Chart, ChartSeries, NumberFormat, Origin, PropertyLayer, PropertyLayers, PropertyValue,
    Reference, TextProperties, TracePayload, iso_date,
};

#[test]
fn number_format_spells_with_away_from_zero_and_date_patterns() {
    let fmt = NumberFormat {
        scale: Some(0.001),
        decimals: Some(1),
        prefix: Some("$".to_string()),
        suffix: Some("B".to_string()),
        ..Default::default()
    };
    assert_eq!(fmt.spell(1250.0), "$1.3B");
    assert_eq!(fmt.spell(-1250.0), "($1.3B)");

    let minus_fmt = NumberFormat {
        decimals: Some(0),
        negative: Some("minus".to_string()),
        separator: Some("".to_string()),
        ..Default::default()
    };
    assert_eq!(minus_fmt.spell(-1234.5), "-1235");

    let date_fmt = NumberFormat {
        date: Some("MMMM D, YYYY (YY-MM-DD)".to_string()),
        ..Default::default()
    };
    let d = iso_date("2025-03-05").unwrap();
    assert_eq!(d, NaiveDate::from_ymd_opt(2025, 3, 5).unwrap());
    assert_eq!(date_fmt.spell_date(d), "March 5, 2025 (25-03-05)");
    assert_eq!(iso_date("2025-3-5"), None);
}

#[test]
fn reference_parses_formats_and_traces() {
    assert!(Reference::looks("fin::rev[\"2025\"]"));
    let parsed = Reference::parse(" fin::rev.total[\"FY 2025\" ] | currency ").unwrap();
    assert_eq!(parsed.book, "fin");
    assert_eq!(parsed.line, "rev.total");
    assert_eq!(parsed.column, "FY 2025");
    assert_eq!(parsed.format.as_deref(), Some("currency"));
    assert_eq!(
        parsed.to_string(),
        "fin::rev.total[\"FY 2025\"] | currency"
    );
    assert_eq!(
        Reference::trace(Some(&parsed.to_string())),
        Some(TracePayload {
            book: "fin".to_string(),
            line: "rev.total".to_string(),
            column: "FY 2025".to_string(),
        })
    );
    assert_eq!(Reference::trace(Some("slide")), None);
}

#[test]
fn waterfall_bars_and_property_cascade_work() {
    let chart = Chart {
        chart_type: "waterfall".to_string(),
        categories: vec!["Start".into(), "Up".into(), "Gap".into(), "End".into()],
        totals: vec!["End".into()],
        series: vec![ChartSeries {
            name: "V".into(),
            values: vec![Some(100.0), Some(50.0), None, Some(150.0)],
        }],
        ..Default::default()
    };
    assert_eq!(
        chart.bars(),
        vec![
            Some((0.0, 100.0)),
            Some((100.0, 150.0)),
            None,
            Some((0.0, 150.0)),
        ]
    );

    let mut base = TextProperties::default();
    base.size = Some(12.0);
    base.origins
        .insert("size".into(), Origin::new("styles.yaml", 5, 3));
    let mut override_layer = TextProperties::default();
    override_layer.size = Some(18.0);
    override_layer
        .origins
        .insert("size".into(), Origin::new("slide.yaml", 9, 5));

    let layers: [&dyn PropertyLayer; 2] = [&base, &override_layer];
    let (val, origin) = PropertyLayers::cascade(layers, "size").unwrap();
    assert_eq!(val, PropertyValue::Number(18.0));
    assert_eq!(origin.file, "slide.yaml");
}
