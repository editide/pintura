use indexmap::IndexMap;
use pintura_model::{Color, ColorMath, LoadError, Origin, THEME_COLORS, Theme};

fn office_theme() -> Theme {
    let mut colors = IndexMap::new();
    for name in THEME_COLORS {
        colors.insert(
            name.to_string(),
            if name == "accent1" {
                "#4472C4".to_string()
            } else {
                "#000000".to_string()
            },
        );
    }
    let mut named_colors = IndexMap::new();
    named_colors.insert(
        "brand".to_string(),
        Color {
            theme: Some("accent1".to_string()),
            darker: Some(25),
            ..Default::default()
        },
    );
    Theme {
        colors,
        named_colors,
        ..Default::default()
    }
}

fn parse(text: &str, theme: &Theme) -> Result<Color, LoadError> {
    Color::parse(
        text,
        |name| theme.named_colors.contains_key(name),
        |problem| LoadError::new(problem, Origin::new("theme.yaml", 1, 1), "colors"),
    )
}

#[test]
fn steps_match_powerpoints_palette() {
    let office = office_theme();
    let cases = [
        ("accent1", "#4472C4"),
        ("accent1 lighter 80", "#DAE3F3"),
        ("accent1 lighter 60", "#B4C7E7"),
        ("accent1 lighter 40", "#8FAADC"),
        ("accent1 darker 25", "#2F5597"),
        ("accent1 darker 50", "#203864"),
        ("brand", "#2F5597"),
        ("#c0392b", "#C0392B"),
    ];
    for (text, hex) in cases {
        let color = parse(text, &office).unwrap();
        let resolved = ColorMath::resolve(&color, &office);
        assert_eq!(resolved, hex, "failed for {text}");
    }
}

#[test]
fn bad_colors_say_what_is_wrong() {
    let office = office_theme();
    let cases = [
        ("accent7", "unknown color accent7"),
        (
            "accent1 lighter 100",
            "color steps run from 1 to 99: accent1 lighter 100",
        ),
        (
            "brand lighter 20",
            "brand is a named color, which takes no steps; step the theme color it names instead",
        ),
        ("accent1 60%", "not a color: accent1 60%"),
    ];
    for (text, problem) in cases {
        let err = parse(text, &office).unwrap_err();
        assert_eq!(err.problem, problem, "failed for {text}");
    }
}

#[test]
fn contrast_ratio_matches_wcag() {
    let bw = ColorMath::contrast("#000000", "#FFFFFF");
    assert!((bw - 21.0).abs() < 1e-9);
    let same = ColorMath::contrast("#4472C4", "#4472C4");
    assert!((same - 1.0).abs() < 1e-9);
}
