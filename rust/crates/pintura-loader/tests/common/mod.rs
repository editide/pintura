#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use pintura_loader::{BookReader, PresentationLoader};
use pintura_model::model::Presentation;
use pintura_model::yaml::LoadError;

pub struct TempFolder {
    pub root: PathBuf,
}

impl TempFolder {
    pub fn new() -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "pintura-loader-test-{}-{seq}",
            std::process::id()
        ));
        if root.exists() {
            let _ = fs::remove_dir_all(&root);
        }
        fs::create_dir_all(&root).expect("create temp dir");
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
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent dir");
        }
        fs::write(&path, content).expect("write test file");
    }

    pub fn write_bytes(&self, relative: &str, bytes: &[u8]) {
        let path = self.path_to(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent dir");
        }
        fs::write(&path, bytes).expect("write test bytes");
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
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
    pub books: Option<Box<dyn BookReader>>,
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
        folder.write(
            "deck/slides/one.yaml",
            "layout: cover\ntitle: Hello\nplaceholders:\n  subtitle: ${footer}\n",
        );
        folder.write(
            "deck/slides/two.yaml",
            "layout: content\ntitle: Results in ${section}\n",
        );
        Self {
            folder,
            books: None,
        }
    }

    pub fn write(&self, relative: &str, content: &str) {
        self.folder.write(relative, content);
    }

    pub fn chart(&self, yaml: &str, csv: Option<&str>) {
        let csv_content = csv.unwrap_or("segment,2024,2025\nSpace,3796,4086\nAI,2620,-3201");
        self.folder.write("deck/charts/revenue.yaml", yaml);
        self.folder.write("deck/charts/revenue.csv", csv_content);
        self.folder.write(
            "deck/slides/chart.yaml",
            "layout: content\nelements:\n  - id: chart\n    chart: revenue\n    frame: left\n",
        );
        self.folder.write(
            "deck/presentation.yaml",
            "name: Test deck\ntheme: ../theme\nslides:\n  - chart\n",
        );
    }

    pub fn table(&self, yaml: &str, csv: Option<&str>) {
        let csv_content =
            csv.unwrap_or("segment,2024,2025\nSpace,3796,4086\nAI,2620,-3201\nTotal,6416,885");
        self.folder.write("deck/tables/results.yaml", yaml);
        self.folder.write("deck/tables/results.csv", csv_content);
        self.folder.write(
            "deck/slides/table.yaml",
            "layout: content\nelements:\n  - id: results\n    table: results\n    frame: content\n",
        );
        self.folder.write(
            "deck/presentation.yaml",
            "name: Test deck\ntheme: ../theme\nslides:\n  - table\n",
        );
    }

    pub fn try_load(&self) -> Result<Presentation, LoadError> {
        PresentationLoader::load(
            &self.folder.path_to("deck"),
            Some(&self.folder.root),
            self.books.as_deref(),
            None,
        )
    }

    pub fn load(&self) -> Presentation {
        self.try_load().expect("expected presentation to load")
    }

    pub fn error(&self, slide: &str) -> LoadError {
        match self.try_load() {
            Err(err) => err,
            Ok(pres) => pres
                .slides
                .into_iter()
                .find(|s| s.id == slide)
                .and_then(|s| s.error)
                .unwrap_or_else(|| panic!("slide {slide} loaded without an error")),
        }
    }
}

pub struct Images;

impl Images {
    pub fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = vec![
            0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52,
        ];
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes
    }

    pub fn jpeg(width: u16, height: u16) -> Vec<u8> {
        vec![
            0xff,
            0xd8,
            0xff,
            0xe0,
            0,
            4,
            0,
            0,
            0xff,
            0xc0,
            0,
            11,
            8,
            (height >> 8) as u8,
            height as u8,
            (width >> 8) as u8,
            width as u8,
            1,
            1,
            0x11,
            0,
        ]
    }

    pub fn gif(width: u16, height: u16) -> Vec<u8> {
        let mut bytes = b"GIF89a".to_vec();
        bytes.extend_from_slice(&width.to_le_bytes());
        bytes.extend_from_slice(&height.to_le_bytes());
        bytes.extend_from_slice(&[0, 0, 0]);
        bytes
    }

    pub fn webp(width: u32, height: u32) -> Vec<u8> {
        let packed = (width - 1) | ((height - 1) << 14);
        let mut bytes = b"RIFF\x00\x00\x00\x00WEBPVP8L\x00\x00\x00\x00\x2f".to_vec();
        bytes.extend_from_slice(&packed.to_le_bytes());
        bytes.extend_from_slice(&[0; 5]);
        bytes
    }
}

pub fn git(root: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .expect("run git");
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
}

pub fn git_commit(root: &Path, message: &str, paths: &[&str]) {
    git(root, &["init", "-q"]);
    git(root, &["config", "user.email", "test@example.com"]);
    git(root, &["config", "user.name", "Test User"]);
    if paths.is_empty() {
        git(root, &["add", "-A"]);
    } else {
        let mut args = vec!["add"];
        args.extend_from_slice(paths);
        git(root, &args);
    }
    git(root, &["commit", "-q", "-m", message]);
}
