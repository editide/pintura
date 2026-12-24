#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use pintura_loader::load_presentation;
use pintura_model::files::GitObjects;
use pintura_model::model::Presentation;
use pintura_model::yaml::LoadError;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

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
    pub root: PathBuf,
}

impl DeckFixture {
    pub fn new() -> Self {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "pintura-edit-test-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let fixture = Self { root };
        fixture.write("theme/theme.yaml", THEME);
        fixture.write("theme/styles.yaml", STYLES);
        fixture.write(
            "theme/layouts/content.yaml",
            "name: Content\nelements:\n  - id: page\n    text: ${slide}\n    style: caption\n    frame: [860, 510, 60, 16]\n",
        );
        fixture.write(
            "theme/layouts/cover.yaml",
            "name: Cover\ntitle: { frame: [60, 190, 840, 90], color: light1 }\nplaceholders:\n  subtitle: { frame: [60, 290, 840, 40], style: caption }\nareas:\n  left: [60, 340, 400, 100]\n",
        );
        fixture.write(
            "deck/presentation.yaml",
            "name: Test deck\ntheme: ../theme\nfields:\n  footer: Confidential\nslides:\n  - one\n  - section: Results\n  - two\n",
        );
        fixture.write(
            "deck/slides/one.yaml",
            "layout: cover\ntitle: Hello\nplaceholders:\n  subtitle: ${footer}\n",
        );
        fixture.write(
            "deck/slides/two.yaml",
            "layout: content\ntitle: Results in ${section}\n",
        );
        fixture
    }

    pub fn write(&self, relative: &str, content: &str) {
        let path = self.path_to(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        if content.ends_with('\n') {
            fs::write(path, content).unwrap();
        } else {
            fs::write(path, format!("{content}\n")).unwrap();
        }
    }

    pub fn read(&self, relative: &str) -> String {
        fs::read_to_string(self.path_to(relative)).unwrap()
    }

    pub fn exists(&self, relative: &str) -> bool {
        self.path_to(relative).exists()
    }

    pub fn path_to(&self, relative: &str) -> PathBuf {
        if relative.is_empty() {
            self.root.clone()
        } else {
            pintura_model::full_path(&self.root.join(relative))
        }
    }

    pub fn deck_dir(&self) -> PathBuf {
        self.root.join("deck")
    }

    pub fn load(&self) -> Presentation {
        self.try_load().unwrap()
    }

    pub fn try_load(&self) -> Result<Presentation, LoadError> {
        load_presentation(&self.deck_dir(), Some(&self.root), None, None)
    }
}

impl Drop for DeckFixture {
    fn drop(&mut self) {
        GitObjects::close(&self.root);
        let _ = fs::remove_dir_all(&self.root);
    }
}

pub fn git(folder: &Path, args: &[&str]) {
    let mut cmd = Command::new("git");
    cmd.current_dir(folder);
    cmd.args(["-c", "user.name=Test", "-c", "user.email=test@example.com"]);
    cmd.args(args);
    let out = cmd.output().expect("git failed to spawn");
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
    if args.first() == Some(&"init") {
        git(folder, &["config", "core.autocrlf", "false"]);
    }
}

pub fn git_commit(folder: &Path, message: &str, paths: &[&str]) {
    if !folder.join(".git").exists() {
        git(folder, &["init", "-q"]);
    }
    if paths.is_empty() {
        git(folder, &["add", "."]);
    } else {
        let mut args = vec!["add"];
        args.extend_from_slice(paths);
        git(folder, &args);
    }
    git(folder, &["commit", "-q", "-m", message]);
}

pub fn slide_body(title: &str) -> String {
    format!(
        "layout: content\ntitle: {title}\nelements:\n  - id: note\n    text: A note that stays as it was\n    frame: [40, 400, 300, 40]\n  - id: source\n    text: A source that stays as it was\n    frame: [40, 460, 300, 20]\n"
    )
}

pub fn git_rename(deck: &DeckFixture, from: &str, to: &str, title: Option<&str>) {
    git(
        &deck.root,
        &[
            "mv",
            &format!("deck/slides/{from}.yaml"),
            &format!("deck/slides/{to}.yaml"),
        ],
    );
    let manifest = deck.read("deck/presentation.yaml");
    deck.write(
        "deck/presentation.yaml",
        &manifest.replace(&format!("- {from}\n"), &format!("- {to}\n")),
    );
    if let Some(title) = title {
        deck.write(&format!("deck/slides/{to}.yaml"), &slide_body(title));
    }
    git(&deck.root, &["commit", "-q", "-am", &format!("renamed {from} to {to}")]);
}
