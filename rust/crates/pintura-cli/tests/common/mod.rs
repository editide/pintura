#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use pintura_loader::BookReader;
use pintura_model::{LoadError, Presentation};
use pintura_scene::{SceneBuilder, SceneItem};

static COUNTER: AtomicU64 = AtomicU64::new(1);

pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

pub struct TempFolder {
    pub root: PathBuf,
}

impl TempFolder {
    pub fn new() -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "pintura-cli-test-{}-{id}",
            std::process::id()
        ));
        if dir.exists() {
            let _ = fs::remove_dir_all(&dir);
        }
        fs::create_dir_all(&dir).unwrap();
        Self { root: dir }
    }

    pub fn path_to(&self, relative: &str) -> PathBuf {
        pintura_model::full_path(&self.root.join(relative))
    }

    pub fn write(&self, relative: &str, content: &str) {
        let path = self.path_to(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

pub struct DeckFixture {
    pub folder: TempFolder,
}

impl DeckFixture {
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

    pub fn new() -> Self {
        let folder = TempFolder::new();
        folder.write("theme/theme.yaml", Self::THEME);
        folder.write("theme/styles.yaml", Self::STYLES);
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
        folder.write(
            "deck/slides/one.yaml",
            "layout: cover\ntitle: Hello\nplaceholders:\n  subtitle: ${footer}\n",
        );
        folder.write(
            "deck/slides/two.yaml",
            "layout: content\ntitle: Results in ${section}\n",
        );
        Self { folder }
    }

    pub fn write(&self, relative: &str, content: &str) {
        self.folder.write(relative, content);
    }

    pub fn chart(&self, yaml: &str) {
        self.chart_with_csv(yaml, "segment,2024,2025\nSpace,3796,4086\nAI,2620,-3201");
    }

    pub fn chart_with_csv(&self, yaml: &str, csv: &str) {
        self.folder.write("deck/charts/revenue.yaml", yaml);
        self.folder.write("deck/charts/revenue.csv", csv);
        self.folder.write(
            "deck/slides/chart.yaml",
            "layout: content\nelements:\n  - id: chart\n    chart: revenue\n    frame: left\n",
        );
        self.folder.write(
            "deck/presentation.yaml",
            "name: Test deck\ntheme: ../theme\nslides:\n  - chart\n",
        );
    }

    pub fn table(&self, yaml: &str) {
        self.table_with_csv(yaml, "segment,2024,2025\nSpace,3796,4086\nAI,2620,-3201\nTotal,6416,885");
    }

    pub fn table_with_csv(&self, yaml: &str, csv: &str) {
        self.folder.write("deck/tables/results.yaml", yaml);
        self.folder.write("deck/tables/results.csv", csv);
        self.folder.write(
            "deck/slides/table.yaml",
            "layout: content\nelements:\n  - id: results\n    table: results\n    frame: content\n",
        );
        self.folder.write(
            "deck/presentation.yaml",
            "name: Test deck\ntheme: ../theme\nslides:\n  - table\n",
        );
    }

    pub fn load(&self) -> Presentation {
        self.load_with_books(None)
    }

    pub fn load_with_books(&self, books: Option<&dyn BookReader>) -> Presentation {
        pintura_loader::load_presentation(
            &self.folder.path_to("deck"),
            Some(&self.folder.root),
            books,
            None,
        )
        .unwrap()
    }

    pub fn error(&self) -> LoadError {
        match pintura_loader::load_presentation(
            &self.folder.path_to("deck"),
            Some(&self.folder.root),
            None,
            None,
        ) {
            Ok(p) => p
                .slides
                .into_iter()
                .find(|s| s.id == "two")
                .and_then(|s| s.error)
                .expect("slide two loaded without an error"),
            Err(err) => err,
        }
    }

    pub fn item(&self, slide_id: &str, id: &str) -> SceneItem {
        let presentation = self.load();
        let slide = presentation
            .slides
            .iter()
            .find(|s| s.id == slide_id)
            .unwrap();
        SceneBuilder::build(&presentation, slide)
            .unwrap()
            .items
            .into_iter()
            .find(|i| i.id == id)
            .unwrap()
    }
}
