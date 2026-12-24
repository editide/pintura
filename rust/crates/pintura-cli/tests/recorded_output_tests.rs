mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use common::repo_root;
use pintura_loader::load_presentation;
use pintura_model::json;
use pintura_scene::PayloadBuilder;

const DECKS: &[&str] = &[
    "presentations/example",
    "presentations/board-update",
    "presentations/default-theme",
    "presentations/balance-sheet",
    "src/Pintura.Tests/fixtures/charts",
    "src/Pintura.Tests/fixtures/faults",
];

/// Compares output with its recording in `fixtures/recorded`. The first recordings came from the C# build, so a
/// difference is a change in what Pintura prints: when it's meant, run with `PINTURA_RECORD=1` and review the diff.
fn assert_recorded(name: &str, actual: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/recorded").join(name);
    if std::env::var_os("PINTURA_RECORD").is_some() {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, actual).unwrap();
        return;
    }
    let expected = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    if let Some((number, (e, a))) = expected.lines().zip(actual.lines()).enumerate().find(|(_, (e, a))| e != a) {
        panic!("{name}:{}\n  recorded: {e}\n  actual:   {a}", number + 1);
    }
    assert_eq!(actual.len(), expected.len(), "{name} is longer or shorter than its recording");
}

/// Starts a line at each object, so a change to compact JSON shows as a few lines of a diff and no byte is lost.
fn broken_into_lines(json: &str) -> String {
    let mut lines = String::with_capacity(json.len() + json.len() / 50);
    let (mut quoted, mut escaped) = (false, false);
    for c in json.chars() {
        if c == '{' && !quoted && !lines.is_empty() {
            lines.push('\n');
        }
        if c == '"' && !escaped {
            quoted = !quoted;
        }
        escaped = c == '\\' && !escaped;
        lines.push(c);
    }
    lines.push('\n');
    lines
}

fn with_forward_slashes(json: String) -> String {
    if cfg!(windows) { json.replace("\\\\", "/") } else { json }
}

fn pintura(root: &Path, args: &[&str], envs: &[(&str, &Path)]) -> (i32, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_pintura"))
        .args(args)
        .envs(envs.iter().copied())
        .current_dir(root)
        .output()
        .unwrap();
    (
        output.status.code().unwrap(),
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    )
}

#[test]
fn every_repo_deck_draws_as_recorded() {
    let repo = repo_root();
    for deck in DECKS {
        let presentation = load_presentation(&repo.join(deck), Some(&repo), None, None)
            .unwrap_or_else(|e| panic!("failed to load {deck}: {e}"));
        let relative = |path: &str| Path::new(path).strip_prefix(&repo).unwrap().to_str().unwrap().replace('\\', "/");
        let payload = PayloadBuilder::build(&presentation, 0, |path, _| relative(path), None);
        let name = Path::new(deck).file_name().unwrap().to_str().unwrap();
        let drawn = with_forward_slashes(json::to_string(&payload).unwrap());
        assert_recorded(&format!("{name}.payload.json"), &broken_into_lines(&drawn));
    }
}

#[test]
fn every_repo_deck_exports_its_model_as_recorded() {
    let repo = repo_root();
    for deck in DECKS {
        let (code, stdout, stderr) = pintura(&repo, &[deck, "--export-json"], &[]);
        let name = Path::new(deck).file_name().unwrap().to_str().unwrap();
        assert_eq!((code, stderr.as_str()), (if name == "faults" { 1 } else { 0 }, ""), "{deck}");
        assert_recorded(&format!("{name}.model.json"), &with_forward_slashes(stdout));
    }
}

#[cfg(unix)]
mod commands {
    use std::os::unix::fs::PermissionsExt;

    use super::*;
    use common::TempFolder;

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
    frame: [860, 500, 60, 30]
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


/// Every command's exit code and output, with the temporary folder it ran in written as `{root}`.
fn transcript(tmp: &TempFolder, commands: &[&[&str]], envs: &[(&str, &Path)]) -> String {
    let canonical = tmp.root.canonicalize().unwrap();
    let mut transcript = String::new();
    for args in commands {
        let (code, stdout, stderr) = pintura(&tmp.root, args, envs);
        let quoted: Vec<String> = args.iter().map(|a| if a.is_empty() { "''".to_string() } else { a.to_string() }).collect();
        transcript.push_str(&format!("$ pintura {}\n{stdout}", quoted.join(" ")));
        for line in stderr.lines() {
            transcript.push_str(&format!("stderr: {line}\n"));
        }
        transcript.push_str(&format!("exit {code}\n\n"));
    }
    transcript
        .replace(canonical.to_str().unwrap(), "{root}")
        .replace(tmp.root.to_str().unwrap(), "{root}")
}

#[test]
fn unusual_yaml_reads_as_recorded() {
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

    let mut commands: Vec<Vec<&str>> = vec![vec!["deck", "--list"], vec!["deck", "--outline"], vec!["deck", "--slide", "s1"]];
    for id in ["literal", "literal_strip", "folded_keep", "flow_box"] {
        commands.push(vec!["deck", "--element", "s1", id]);
    }
    commands.push(vec!["deck", "--check"]);
    let with_json: Vec<Vec<&str>> = commands
        .into_iter()
        .flat_map(|command| {
            let mut as_json = command.clone();
            as_json.push("--json");
            [command, as_json]
        })
        .collect();
    let commands: Vec<&[&str]> = with_json.iter().map(Vec::as_slice).collect();
    assert_recorded("unusual-yaml.txt", &transcript(&tmp, &commands, &[]));

    let presentation = load_presentation(&deck, Some(&tmp.root), None, None).unwrap();
    let payload = PayloadBuilder::build(&presentation, 0, |path, _| path.to_string(), None);
    assert_recorded("unusual-yaml.payload.json", &broken_into_lines(&json::to_string(&payload).unwrap()));
}

#[test]
fn a_books_lines_views_and_errors_read_as_recorded() {
    let tmp = TempFolder::new();
    setup_base_deck(&tmp);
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
    tmp.write("deck/tables/pnl.yaml", "data:\n  view: acme::pnl\nstyle: plain\ncolumns:\n  - {}\n  - { format: billions }\n");
    tmp.write(
        "deck/charts/rev.yaml",
        "type: clustered_column\ndata:\n  book: acme\n  columns: [\"2024\", \"2025\"]\n  series:\n    - { line: rev.total }\n    - { line: cost.cogs }\n",
    );
    tmp.write(
        "deck/slides/s1.yaml",
        "layout: content\ntitle: Revenue ${acme::rev.total[\"2025\"] | billions}\nelements:\n  - id: tbl\n    table: pnl\n    frame: [40, 100, 420, 200]\n  - id: ch\n    chart: rev\n    frame: [480, 100, 400, 200]\n",
    );

    let cache = tmp.path_to("cache");
    let envs: [(&str, &Path); 2] = [("PINTURA_LIBRETA", &libreta), ("PINTURA_CACHE", &cache)];
    let read = transcript(
        &tmp,
        &[
            &["deck", "--list", "--json"],
            &["deck", "--outline", "--json"],
            &["deck", "--slide", "s1", "--json"],
            &["deck", "--element", "s1", "title", "--json"],
            &["deck", "--element", "s1", "tbl", "--json"],
            &["deck", "--element", "s1", "ch", "--json"],
            &["deck", "--check", "--json"],
        ],
        &envs,
    );
    assert_recorded("book.txt", &read);

    tmp.write("libreta.sh", "#!/bin/sh\necho 'bad book syntax' >&2\nexit 2\n");
    tmp.write("deck/slides/s1.yaml", "layout: content\ntitle: ${acme::rev.total[\"2025\"]}\n");
    let failed = transcript(&tmp, &[&["deck", "--check", "--json"], &["deck", "--list", "--json"]], &envs);
    assert_recorded("book-error.txt", &failed);
}

#[test]
fn load_errors_and_slide_selections_read_as_recorded() {
    let theme = TempFolder::new();
    setup_base_deck(&theme);
    theme.write("theme/theme.yaml", "name: Broken\nunknown_theme_key: 1\n");
    let manifest = TempFolder::new();
    setup_base_deck(&manifest);
    manifest.write(
        "deck/presentation.yaml",
        "name: Broken\ntheme: ../theme\nunknown_manifest_key: true\nslides:\n  - s1\n",
    );
    let commands: [&[&str]; 3] =
        [&["deck", "--check", "--json"], &["deck", "--list", "--json"], &["deck", "--outline", "--json"]];
    assert_recorded("theme-error.txt", &transcript(&theme, &commands, &[]));
    assert_recorded("manifest-error.txt", &transcript(&manifest, &commands, &[]));

    let selected = TempFolder::new();
    setup_base_deck(&selected);
    selected.write("deck/presentation.yaml", "name: Sel\ntheme: ../theme\nslides:\n  - s1\n  - s2\n  - s3\n");
    selected.write("deck/slides/s2.yaml", "layout: content\ntitle: Two\n");
    selected.write("deck/slides/s3.yaml", "layout: content\ntitle: Three\nelements:\n  - { id: box, shape: rectangle, frame: [900, 100, 200, 40] }\n");
    let selections = ["1", "1-2", "s2", "s1,3", "3-1", "99", "nonexistent", "1-abc", ""];
    let commands: Vec<Vec<&str>> = selections
        .iter()
        .flat_map(|s| ["--outline", "--check"].map(|command| vec!["deck", command, "--json", "--slides", *s]))
        .collect();
    let commands: Vec<&[&str]> = commands.iter().map(Vec::as_slice).collect();
    assert_recorded("slide-selections.txt", &transcript(&selected, &commands, &[]));
}
}

#[test]
fn an_elements_properties_keep_their_recorded_order() {
    let repo = repo_root();
    let mut printed = String::new();
    for (deck, slide, element) in [
        ("presentations/example", "revenue", "takeaway"),
        ("presentations/example", "capital", "connectivity"),
        ("presentations/example", "capital", "ai"),
        ("presentations/example", "capital", "space"),
        ("src/Pintura.Tests/fixtures/charts", "lines", "left"),
    ] {
        for json in [false, true] {
            let mut args = vec![deck, "--element", slide, element];
            args.extend(json.then_some("--json"));
            let (code, stdout, stderr) = pintura(&repo, &args, &[]);
            assert_eq!((code, stderr.as_str()), (0, ""), "{args:?}");
            printed.push_str(&format!("$ pintura {}\n{stdout}\n", args.join(" ")));
        }
    }
    assert_recorded("elements.txt", &with_forward_slashes(printed));
}
