use pintura_export::vocabulary::*;

#[test]
fn theme_color_schemes_round_trip() {
    for (model, tool) in SCHEMES {
        assert_eq!(scheme_to_model(tool), Some(model));
        assert_eq!(scheme_to_model(to_theme_color_slot(model)), Some(model));
    }
    for slot in THEME_COLOR_SLOTS {
        assert!(scheme_to_model(slot).is_some(), "{slot}");
    }
}

#[test]
fn label_positions_round_trip() {
    for (model, dock) in DOCKS {
        assert_eq!(dock_to_tool(model), Some(dock));
        assert_eq!(dock_to_model(dock), Some(model));
    }
}

#[test]
fn autofit_values_round_trip() {
    assert_eq!(autofit_to_model(autofit_to_tool("grow").unwrap()), Some("grow"));
    assert_eq!(autofit_to_model(autofit_to_tool("shrink").unwrap()), Some("shrink"));
    assert_eq!(autofit_to_model(autofit_to_tool("none").unwrap()), None);
}

#[test]
fn date_code_tokens_round_trip() {
    for (pattern, excel) in DATE_CODES {
        assert_eq!(date_to_excel(pattern), Some(excel));
        assert_eq!(date_to_pattern(excel), Some(pattern));
    }
}

#[test]
fn chart_data_keys_round_trip_including_colons_in_names() {
    let encoded = chart_data_key(3, "Q1: Revenue");

    assert_eq!(encoded, "3:Q1: Revenue");
    assert_eq!(parse_chart_data_key(&encoded), Some((3, "Q1: Revenue")));
}
