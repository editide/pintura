#![allow(dead_code)]

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use pintura_import::{Importer, PowerPointDeck, PowerPointMapping};
use pintura_loader::load_presentation;
use pintura_model::Presentation;
use serde_json::Value;
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

pub fn repository(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().expect("the repository").join(relative)
}

pub struct TempFolder {
    pub root: PathBuf,
}

impl TempFolder {
    pub fn new() -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let count = COUNTER.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("pintura-import-test-{}-{count}", std::process::id()));
        fs::create_dir_all(&root).expect("create a temporary folder");
        Self { root }
    }

    pub fn path_to(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }

    pub fn path_str(&self, relative: &str) -> String {
        self.path_to(relative).to_string_lossy().into_owned()
    }

    pub fn write(&self, relative: &str, content: &str) {
        let path = self.path_to(relative);
        fs::create_dir_all(path.parent().expect("a parent")).expect("create a parent folder");
        fs::write(path, content).expect("write a test file");
    }

    pub fn read(&self, relative: &str) -> String {
        fs::read_to_string(self.path_to(relative)).unwrap_or_else(|error| panic!("{relative}: {error}"))
    }

    /// The names in a folder, sorted.
    pub fn names(&self, relative: &str) -> Vec<String> {
        let entries = fs::read_dir(self.path_to(relative)).expect("a folder");
        let mut names: Vec<String> =
            entries.map(|entry| entry.expect("an entry").file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }

    /// The one file under `relative` with this extension.
    pub fn only(&self, relative: &str, extension: &str) -> String {
        let names: Vec<String> = self.names(relative).into_iter().filter(|name| name.ends_with(extension)).collect();
        assert_eq!(names.len(), 1, "{names:?}");
        self.read(&format!("{relative}/{}", names[0]))
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

pub fn copy_folder(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("create a folder");
    for entry in fs::read_dir(from).expect("a folder") {
        let path = entry.expect("an entry").path();
        let target = to.join(path.file_name().expect("a name"));
        if path.is_dir() {
            copy_folder(&path, &target);
        } else {
            fs::copy(&path, &target).expect("copy a file");
        }
    }
}

pub fn load(folder: &Path) -> Presentation {
    load_presentation(folder, None, None, None).unwrap_or_else(|error| panic!("{}: {error}", folder.display()))
}

/// Reworks the recorded decks, each stored as an export wrote it with editide's reads of it, so the import is tested
/// offline.
pub mod power_point {
    use super::*;

    pub fn fixture(name: &str) -> PathBuf {
        repository("src/Pintura.Tests/fixtures/pptx").join(name)
    }

    pub fn reads(name: &str) -> Value {
        let text = fs::read_to_string(fixture(&format!("{name}.reads.json"))).expect("recorded reads");
        serde_json::from_str(&text).expect("the recorded reads parse")
    }

    /// A copy of the example deck with each part's XML changed.
    pub fn changed(output: &TempFolder, changes: &[(&str, &dyn Fn(&str) -> String)]) -> PathBuf {
        let mut source = ZipArchive::new(File::open(fixture("example.pptx")).expect("a deck")).expect("a zip");
        let deck = output.path_to("example.pptx");
        let mut target = ZipWriter::new(File::create(&deck).expect("create a deck"));
        let mut made = 0;
        for index in 0..source.len() {
            let mut entry = source.by_index(index).expect("a part");
            let name = entry.name().to_string();
            let Some((_, change)) = changes.iter().find(|(part, _)| *part == name) else {
                target.raw_copy_file(entry).expect("copy a part");
                continue;
            };
            let mut xml = String::new();
            entry.read_to_string(&mut xml).expect("XML");
            let changed = change(&xml);
            assert_ne!(changed, xml, "{name} is unchanged");
            target.start_file(name, SimpleFileOptions::default()).expect("start a part");
            target.write_all(changed.as_bytes()).expect("write a part");
            made += 1;
        }
        assert_eq!(made, changes.len(), "a changed part is missing");
        target.finish().expect("finish a deck");
        deck
    }

    pub fn map(output: &TempFolder, reads: &Value, deck: &Path) -> PowerPointDeck {
        PowerPointMapping::map(reads, deck, &output.path_to("media"), false).expect("the reads map")
    }

    pub fn map_example(output: &TempFolder, reads: &Value) -> PowerPointDeck {
        map(output, reads, &fixture("example.pptx"))
    }

    /// Writes a mapped deck to `imported`, returning the import's findings.
    pub fn write(output: &TempFolder, mapped: &PowerPointDeck) -> Vec<String> {
        Importer::import(mapped.deck.clone(), &mapped.media, &output.path_to("imported"))
            .expect("the deck imports")
            .findings
    }

    pub fn import(output: &TempFolder, name: &str) -> (Presentation, Vec<String>) {
        let mapped = map(output, &reads(name), &fixture(&format!("{name}.pptx")));
        let mut findings = mapped.findings.clone();
        findings.extend(write(output, &mapped));
        (load(&output.path_to("imported")), findings)
    }

    pub fn imported(output: &TempFolder, reads: &Value) -> Presentation {
        write(output, &map_example(output, reads));
        load(&output.path_to("imported"))
    }
}

pub const THEME: &str = r##"name: Test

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

pub const STYLES: &str = r##"text:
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
  lead: { size: 18, bold: true }
  callout: { size: 20, color: accent1 }
  emphasis: { bold: true, color: accent1 }
  negative: { color: "#C00000" }

chart:
  series_colors: [accent1, accent2, accent3]
  text: { size: 11, color: dark1 }
  value_axis: { gridlines: true }
  legend: bottom

charts:
  minimal:
    value_axis: { visible: false }
    data_labels: { show: value, position: center }

formats:
  billions: { scale: 0.001, decimals: 1, prefix: "$", suffix: B, negative: parentheses, negative_style: negative }
  dollars: { negative: parentheses, negative_style: negative }
  long_date: { date: "MMMM D, YYYY" }

tables:
  plain:
    header: { bold: true, fill: light2, border_bottom: { color: dark1, width: 1 } }
    total: { bold: true, border_top: { color: dark1, width: 1 }, border_bottom: { color: dark1, width: 2 } }
    banded: light2 lighter 50
    indent: 12
"##;

pub struct DeckFixture {
    pub folder: TempFolder,
}

impl DeckFixture {
    pub fn new() -> Self {
        let folder = TempFolder::new();
        folder.write("theme/theme.yaml", THEME);
        folder.write("theme/styles.yaml", STYLES);
        folder.write(
            "theme/layouts/content.yaml",
            "name: Content\nelements:\n  - id: page\n    text: ${slide}\n    style: caption\n    frame: [860, 510, 60, 16]\n",
        );
        folder.write(
            "theme/layouts/cover.yaml",
            "name: Cover\ntitle: { frame: [60, 190, 840, 90], color: light1 }\nplaceholders:\n  subtitle: { frame: [60, 290, 840, 40], style: caption }\nareas:\n  left: [60, 340, 400, 100]\n",
        );
        folder.write(
            "deck/presentation.yaml",
            "name: Test deck\ntheme: ../theme\nfields:\n  footer: Confidential\nslides:\n  - one\n  - section: Results\n  - two\n",
        );
        folder.write("deck/slides/one.yaml", "layout: cover\ntitle: Hello\nplaceholders:\n  subtitle: ${footer}\n");
        folder.write("deck/slides/two.yaml", "layout: content\ntitle: Results in ${section}\n");
        Self { folder }
    }

    pub fn write(&self, relative: &str, content: &str) {
        self.folder.write(relative, content);
    }

    pub fn table(&self, yaml: &str, csv: Option<&str>) {
        let csv_content = csv.unwrap_or("segment,2024,2025\nSpace,3796,4086\nAI,2620,-3201\nTotal,6416,885");
        self.folder.write("deck/tables/results.yaml", yaml);
        self.folder.write("deck/tables/results.csv", csv_content);
        self.folder.write(
            "deck/slides/table.yaml",
            "layout: content\nelements:\n  - id: results\n    table: results\n    frame: content\n",
        );
        self.folder.write("deck/presentation.yaml", "name: Test deck\ntheme: ../theme\nslides:\n  - table\n");
    }

    pub fn load(&self) -> Presentation {
        load_presentation(&self.folder.path_to("deck"), Some(&self.folder.root), None, None)
            .expect("the deck fixture loads")
    }
}
