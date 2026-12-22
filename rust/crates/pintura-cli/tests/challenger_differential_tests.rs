mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use common::{TempFolder, repo_root};
use pintura_loader::load_presentation;
use pintura_model::json;
use pintura_scene::PayloadBuilder;

fn pintura_bin() -> &'static str {
    env!("CARGO_BIN_EXE_pintura")
}

fn oracle_bin() -> Option<PathBuf> {
    let p = std::env::var_os("PINTURA_ORACLE")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from("/home/daniel/.gemini/antigravity-cli/scratch/teamwork_tmp/51094886-39d5-4b69-b741-4b9bcf4cff4c/oracle/bin/Oracle")
        });
    if p.is_file() { Some(p) } else { None }
}

const THEME_YAML: &str = r##"name: Test
colors:
  dark1: "#000000"
  light1: "#FFFFFF"
  dark2: "#44546A"
  light2: "#E7E6E6"
  accent1: "#4472C4"
  accent2: "#ED7D31"
  accent3: "#A5A5A5"
  accent4: "#FFC000"
  accent5: "#5B9BD5"
  accent6: "#70AD47"
  hyperlink: "#0563C1"
  followed_hyperlink: "#954F72"
named_colors:
  muted: dark1 lighter 50
fonts:
  heading: Georgia
  body: Arial
title: { frame: [40, 24, 880, 56], style: title }
areas:
  content: [40, 100, 880, 380]
  left: [40, 100, 430, 380]
"##;

const STYLES_YAML: &str = r##"text:
  font: body
  size: 16
  color: dark1
  align: left
  valign: top
  insets: [7.2, 3.6, 7.2, 3.6]
  levels:
    1: { bullet: "•", indent: 18, space_before: 6 }
    2: { bullet: "–", size: 14, indent: 36 }
shape_text: { align: center, valign: middle }
picture: { fit: contain }
shape: { fill: light2, stroke: { color: dark1, width: 1 } }
line: { stroke: { color: dark1, width: 1 } }
styles:
  title: { font: heading, size: 28 }
  caption: { size: 11, color: muted }
  negative: { color: "#C00000" }
chart:
  series_colors: [accent1, accent2, accent3]
  text: { size: 11, color: dark1 }
  value_axis: { gridlines: true }
  legend: bottom
formats:
  billions: { scale: 0.001, decimals: 1, prefix: "$", suffix: B, negative: parentheses, negative_style: negative }
tables:
  plain:
    header: { bold: true, fill: light2, border_bottom: { color: dark1, width: 1 } }
    total: { bold: true, border_top: { color: dark1, width: 1 }, border_bottom: { color: dark1, width: 2 } }
"##;

const LAYOUT_CONTENT: &str = r##"name: Content
elements:
  - id: page
    text: ${slide}
    style: caption
    frame: [860, 510, 60, 16]
"##;

fn setup_base_deck(tmp: &TempFolder) -> PathBuf {
    tmp.write("theme/theme.yaml", THEME_YAML);
    tmp.write("theme/styles.yaml", STYLES_YAML);
    tmp.write("theme/layouts/content.yaml", LAYOUT_CONTENT);
    tmp.write(
        "deck/presentation.yaml",
        "name: Test\ntheme: ../theme\nslides:\n  - s1\n",
    );
    tmp.write("deck/slides/s1.yaml", "layout: content\ntitle: Hello\n");
    tmp.path_to("deck")
}

fn assert_cli_matches_oracle(oracle: &Path, args: &[&str], envs: &[(&str, &str)], label: &str) {
    let mut o_cmd = Command::new(oracle);
    o_cmd.args(args);
    for (k, v) in envs {
        o_cmd.env(k, v);
    }
    let o = o_cmd.output().unwrap();

    let mut r_cmd = Command::new(pintura_bin());
    r_cmd.args(args);
    for (k, v) in envs {
        r_cmd.env(k, v);
    }
    let r = r_cmd.output().unwrap();

    assert_eq!(
        r.status.code(),
        o.status.code(),
        "[{label}] exit code mismatch: rust={:?} oracle={:?}\nrust stderr: {}\noracle stderr: {}",
        r.status.code(),
        o.status.code(),
        String::from_utf8_lossy(&r.stderr),
        String::from_utf8_lossy(&o.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&r.stdout),
        String::from_utf8_lossy(&o.stdout),
        "[{label}] stdout mismatch"
    );
    assert_eq!(
        String::from_utf8_lossy(&r.stderr),
        String::from_utf8_lossy(&o.stderr),
        "[{label}] stderr mismatch"
    );
}

#[test]
fn payload_builder_matches_oracle_across_all_repo_decks() {
    let Some(oracle) = oracle_bin() else {
        return;
    };
    let repo = repo_root();
    let decks = [
        "presentations/example",
        "presentations/board-update",
        "presentations/default-theme",
        "presentations/balance-sheet",
        "src/Pintura.Tests/fixtures/charts",
        "src/Pintura.Tests/fixtures/faults",
    ];
    for rel in decks {
        let deck_path = repo.join(rel);
        let out = Command::new(&oracle)
            .arg(&deck_path)
            .arg("--payload")
            .output()
            .unwrap();
        assert_eq!(
            out.status.code(),
            Some(0),
            "oracle --payload failed on {rel}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let oracle_raw = String::from_utf8_lossy(&out.stdout).trim_end().to_string();
        let pres = load_presentation(&deck_path, None, None, None).unwrap();
        let payload = PayloadBuilder::build(&pres, 0, |path, _| path.to_string(), None);
        let rust_raw = json::to_string(&payload).unwrap();

        assert_eq!(
            rust_raw, oracle_raw,
            "PayloadBuilder::build raw JSON differs from Oracle --payload on {rel}"
        );
    }
}

#[test]
fn differential_utf8_block_scalars_flow_collections_nulls_and_empty_yaml() {
    let Some(oracle) = oracle_bin() else {
        return;
    };
    let tmp = TempFolder::new();
    let deck = setup_base_deck(&tmp);
    tmp.write(
        "deck/presentation.yaml",
        r##"name: "UTF-8 • – … — 🚀"
theme: ../theme
fields:
  tilde_val: ~
  null_val: null
  quoted_tilde: "~"
  quoted_null: "null"
  empty_scalar:
slides: [s1, s2, s3]
"##,
    );
    tmp.write(
        "deck/slides/s1.yaml",
        r##"layout: content
title: "Multi-byte • – … — 🚀👩‍🔬"
elements:
  - id: literal
    frame: [40, 100, 400, 120]
    text: |
      First • bullet
      Second – dash — em … 🚀
  - id: literal_strip
    frame: [40, 230, 400, 80]
    text: |-
      Line A
      Line B
  - id: folded_keep
    frame: [40, 320, 400, 80]
    text: >+
      Folded one
      Folded two

  - id: flow_box
    shape: rounded_rectangle
    adjust: { corner: 6 }
    frame: [40, 390, 400, 60]
    text: "Tilde: ${tilde_val} | Null: ${null_val} | Q: ${quoted_tilde} ${quoted_null}"
"##,
    );
    tmp.write("deck/slides/s2.yaml", "");
    tmp.write("deck/slides/s3.yaml", "# comment only\n");

    let deck_s = deck.to_str().unwrap();
    for args in [
        vec![deck_s, "--list"],
        vec![deck_s, "--list", "--json"],
        vec![deck_s, "--outline"],
        vec![deck_s, "--outline", "--json"],
        vec![deck_s, "--slide", "s1"],
        vec![deck_s, "--slide", "s1", "--json"],
        vec![deck_s, "--element", "s1", "literal"],
        vec![deck_s, "--element", "s1", "literal", "--json"],
        vec![deck_s, "--element", "s1", "literal_strip"],
        vec![deck_s, "--element", "s1", "literal_strip", "--json"],
        vec![deck_s, "--element", "s1", "folded_keep"],
        vec![deck_s, "--element", "s1", "folded_keep", "--json"],
        vec![deck_s, "--element", "s1", "flow_box"],
        vec![deck_s, "--element", "s1", "flow_box", "--json"],
        vec![deck_s, "--check"],
        vec![deck_s, "--check", "--json"],
    ] {
        if args.contains(&"--json") {
            let o = Command::new(&oracle).args(&args).output().unwrap();
            let r = Command::new(pintura_bin()).args(&args).output().unwrap();
            assert_eq!(r.status.code(), o.status.code(), "exit code mismatch for {args:?}");
            let jo: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
            let jr: serde_json::Value = serde_json::from_slice(&r.stdout).unwrap();
            assert_eq!(jr, jo, "JSON mismatch for {args:?}");
        } else {
            assert_cli_matches_oracle(&oracle, &args, &[], &args[1..].join(" "));
        }
    }

    // Also verify PayloadBuilder::build against Oracle --payload on this UTF-8 edge deck.
    let out = Command::new(&oracle)
        .args([deck_s, "--payload"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let oracle_json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let pres = load_presentation(&deck, None, None, None).unwrap();
    let rust_str = json::to_string(&PayloadBuilder::build(
        &pres,
        0,
        |path, _| path.to_string(),
        None,
    ))
    .unwrap();
    let rust_json: serde_json::Value = serde_json::from_str(&rust_str).unwrap();
    assert_eq!(rust_json, oracle_json);
}

#[test]
fn differential_fake_libreta_books_views_contra_and_errors() {
    let Some(oracle) = oracle_bin() else {
        return;
    };
    let tmp = TempFolder::new();
    let deck = setup_base_deck(&tmp);
    tmp.write("book/book.yaml", "name: Acme\n");
    let libreta = tmp.path_to("libreta.sh");
    tmp.write(
        "libreta.sh",
        r#"#!/bin/sh
if [ "$2" = "--lines" ]; then
  cat <<'EOF'
[
  {"name": "rev.total", "label": "Total Revenue", "units": "millions", "columns": ["2024", "2025"], "exact": ["1000", "2500"], "display": ["1,000", "2,500"]},
  {"name": "cost.cogs", "label": "COGS", "units": "millions", "columns": ["2024", "2025"], "exact": ["400", "900"], "display": ["400", "900"]},
  {"name": "broken.line", "error": "formula failed"}
]
EOF
  exit 1
fi
if [ "$2" = "--view" ] && [ "$3" = "pnl" ]; then
  cat <<'EOF'
{
  "id": "pnl",
  "columns": [{"name": "2024", "label": "FY 2024"}, {"name": "2025", "label": "FY 2025"}],
  "rows": [
    {"name": "rev.total", "label": "Revenue", "kind": "fact", "indent": 0, "exact": ["1000", "2500"], "display": ["1,000", "2,500"], "contra": [false, false]},
    {"name": "cost.cogs", "label": "COGS", "kind": "fact", "indent": 1, "exact": ["400", "-900"], "display": ["(400)", "900"], "contra": [true, true]},
    {"name": null, "label": null, "kind": "spacer", "style": "compact", "indent": 0},
    {"name": "net", "label": "Gross", "kind": "formula", "style": "total", "indent": 0, "exact": ["600", "1600"], "display": ["600", "1,600"], "contra": [false, false]}
  ]
}
EOF
  exit 0
fi
echo "unknown libreta command: $*" >&2
exit 2
"#,
    );
    fs::set_permissions(&libreta, fs::Permissions::from_mode(0o755)).unwrap();
    tmp.write(
        "deck/presentation.yaml",
        "name: Libreta Test\ntheme: ../theme\nbooks:\n  - id: acme\n    path: ../book\nslides:\n  - s1\n",
    );
    tmp.write("deck/tables/pnl.yaml", "book: acme\nview: pnl\nstyle: plain\n");
    tmp.write(
        "deck/charts/rev.yaml",
        "type: clustered_column\nbook: acme\ncolumns: [\"2024\", \"2025\"]\nseries:\n  - line: rev.total\n  - line: cost.cogs\n",
    );
    tmp.write(
        "deck/slides/s1.yaml",
        "layout: content\ntitle: Revenue ${acme::rev.total[\"2025\"] | billions}\nelements:\n  - id: tbl\n    table: pnl\n    frame: [40, 100, 420, 200]\n  - id: ch\n    chart: rev\n    frame: [480, 100, 400, 200]\n",
    );

    let cache = tmp.path_to("cache");
    let lib_s = libreta.to_str().unwrap();
    let cache_s = cache.to_str().unwrap();
    let deck_s = deck.to_str().unwrap();
    let envs = [("PINTURA_LIBRETA", lib_s), ("PINTURA_CACHE", cache_s)];
    for args in [
        vec![deck_s, "--list", "--json"],
        vec![deck_s, "--outline", "--json"],
        vec![deck_s, "--slide", "s1", "--json"],
        vec![deck_s, "--element", "s1", "title", "--json"],
        vec![deck_s, "--element", "s1", "tbl", "--json"],
        vec![deck_s, "--element", "s1", "ch", "--json"],
        vec![deck_s, "--check", "--json"],
    ] {
        assert_cli_matches_oracle(&oracle, &args, &envs, &args[1..].join(" "));
    }

    // Book error case: libreta fails with stderr message
    let bad_lib = tmp.path_to("bad_libreta.sh");
    tmp.write("bad_libreta.sh", "#!/bin/sh\necho 'bad book syntax' >&2\nexit 2\n");
    fs::set_permissions(&bad_lib, fs::Permissions::from_mode(0o755)).unwrap();
    tmp.write(
        "deck/slides/s1.yaml",
        "layout: content\ntitle: ${acme::rev.total[\"2025\"]}\n",
    );
    let bad_envs = [
        ("PINTURA_LIBRETA", bad_lib.to_str().unwrap()),
        ("PINTURA_CACHE", cache_s),
    ];
    for args in [vec![deck_s, "--check", "--json"], vec![deck_s, "--list", "--json"]] {
        assert_cli_matches_oracle(&oracle, &args, &bad_envs, "book error");
    }
}

#[test]
fn differential_theme_and_manifest_load_errors_and_slides_selections() {
    let Some(oracle) = oracle_bin() else {
        return;
    };

    // Theme LoadError
    let tmp_theme = TempFolder::new();
    let deck_t = setup_base_deck(&tmp_theme);
    tmp_theme.write("theme/theme.yaml", "name: Broken\nunknown_theme_key: 1\n");
    let dt_s = deck_t.to_str().unwrap();
    for args in [
        vec![dt_s, "--check", "--json"],
        vec![dt_s, "--list", "--json"],
        vec![dt_s, "--outline", "--json"],
    ] {
        assert_cli_matches_oracle(&oracle, &args, &[], "theme load error");
    }

    // Manifest LoadError
    let tmp_man = TempFolder::new();
    let deck_m = setup_base_deck(&tmp_man);
    tmp_man.write(
        "deck/presentation.yaml",
        "name: Broken\ntheme: ../theme\nunknown_manifest_key: true\nslides:\n  - s1\n",
    );
    let dm_s = deck_m.to_str().unwrap();
    for args in [
        vec![dm_s, "--check", "--json"],
        vec![dm_s, "--list", "--json"],
        vec![dm_s, "--outline", "--json"],
    ] {
        assert_cli_matches_oracle(&oracle, &args, &[], "manifest load error");
    }

    // --slides selection combinations
    let tmp_sel = TempFolder::new();
    let deck_sel = setup_base_deck(&tmp_sel);
    tmp_sel.write(
        "deck/presentation.yaml",
        "name: Sel\ntheme: ../theme\nslides:\n  - s1\n  - s2\n  - s3\n",
    );
    tmp_sel.write("deck/slides/s2.yaml", "layout: content\ntitle: Two\n");
    tmp_sel.write("deck/slides/s3.yaml", "layout: content\ntitle: Three\n");
    let dsel_s = deck_sel.to_str().unwrap();
    for sel in ["1", "1-2", "s2", "s1,3", "3-1", "99", "nonexistent", "1-abc", ""] {
        assert_cli_matches_oracle(
            &oracle,
            &[dsel_s, "--outline", "--json", "--slides", sel],
            &[],
            &format!("--outline --slides '{sel}'"),
        );
        assert_cli_matches_oracle(
            &oracle,
            &[dsel_s, "--check", "--json", "--slides", sel],
            &[],
            &format!("--check --slides '{sel}'"),
        );
    }
}

#[test]
fn regression_element_property_order_matches_csharp_oracle_on_removed_keys() {
    let Some(oracle) = oracle_bin() else {
        return;
    };
    let repo = repo_root();
    let cases = [
        ("presentations/example", "revenue", "takeaway"),
        ("presentations/example", "capital", "connectivity"),
        ("presentations/example", "capital", "ai"),
        ("presentations/example", "capital", "space"),
        ("src/Pintura.Tests/fixtures/charts", "lines", "left"),
    ];
    for (deck, slide, element) in cases {
        let deck_path = repo.join(deck);
        let deck_s = deck_path.to_str().unwrap();
        assert_cli_matches_oracle(
            &oracle,
            &[deck_s, "--element", slide, element],
            &[],
            &format!("{deck} {slide}/{element} text"),
        );
        assert_cli_matches_oracle(
            &oracle,
            &[deck_s, "--element", slide, element, "--json"],
            &[],
            &format!("{deck} {slide}/{element} json"),
        );
    }
}
