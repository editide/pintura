use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use pintura_export::node::items;
use pintura_export::{DeckReads, ToolHosts, Workarounds};
use pintura_loader::load_presentation;
use pintura_model::files::decode_utf8_text;
use pintura_model::{SlideSelection, Temporary, full_path};
use serde_json::Value;

use crate::importer::{Importer, place, refuse_unless_empty, scratch};
use crate::json::{distinct, unique_suffix};
use crate::power_point::PowerPointMapping;

/// Deletes its folder, if it is there, when dropped.
pub(crate) struct Discarded(pub PathBuf);

impl Drop for Discarded {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// `pintura --import`: a `.pptx`, read through editide's tools, or the model's JSON, into a presentation folder, or its
/// theme alone.
pub struct ImportCommand;

impl ImportCommand {
    pub fn run(
        deck: &str,
        folder: &str,
        theme_only: bool,
        output: &mut dyn Write,
        only: Option<&SlideSelection>,
    ) -> Result<i32, String> {
        let source = full_path(Path::new(deck));
        if !source.is_file() {
            return Err(format!("no file at {}", source.display()));
        }
        let target = full_path(Path::new(folder));
        refuse_unless_empty(&target)?;
        let written = if theme_only { scratch(&target) } else { target.clone() };
        let _written = theme_only.then(|| Discarded(written.clone()));

        let mut findings = Vec::new();
        let mut workarounds = Workarounds::default();
        let mut _media = None;
        let model;
        let pictures;
        if pintura_edit::DiffCommand::is_deck(deck) {
            let media = Temporary::folder(&["import", &unique_suffix()]);
            _media = Some(Discarded(media.clone()));
            let mut reads = DeckReads::read(&source, ToolHosts::default_host()?.as_ref())?;
            if let Some(only) = only {
                reads["slides"] = pick(only, &reads["slides"], |_| None)?;
            }
            let mapped = PowerPointMapping::map(&reads, &source, &media, theme_only)?;
            model = mapped.deck;
            pictures = mapped.media;
            findings.extend(mapped.findings);
            workarounds.extend(&mapped.workarounds);
        } else {
            let mut parsed = read_json(&source)?;
            pictures = source.parent().unwrap_or(Path::new("/")).to_path_buf();
            if let Some(only) = only {
                parsed["slides"] = pick(only, &parsed["slides"], |slide| slide["id"].as_str())?;
            }
            model = parsed;
        }
        findings.extend(Importer::import(model, &pictures, &written)?.findings);
        let presentation = load_presentation(&written, None, None, None).map_err(|error| error.to_string())?;
        let layouts = presentation.theme.layouts.len();
        let mut report = if theme_only {
            place(&written.join("theme"), &target)?;
            format!("{}: {layouts} layouts\n", target.display())
        } else {
            format!("{}: {} slides, {layouts} layouts\n", target.display(), presentation.slides.len())
        };
        for (heading, notes) in [("what didn't land:", distinct(findings)), ("workarounds:", workarounds.notes())] {
            if !notes.is_empty() {
                report.push_str(&format!("\n{heading}\n"));
                notes.iter().for_each(|note| report.push_str(&format!("- {note}\n")));
            }
        }
        output.write_all(report.as_bytes()).map_err(|error| error.to_string())?;
        Ok(0)
    }
}

fn pick(only: &SlideSelection, slides: &Value, id: fn(&Value) -> Option<&str>) -> Result<Value, String> {
    let picked = only.pick(items(slides), id).map_err(|error| error.to_string())?;
    Ok(picked.into_iter().cloned().collect())
}

fn read_json(source: &Path) -> Result<Value, String> {
    let failed = |error: &dyn std::fmt::Display| format!("{}: {error}", source.display());
    let bytes = fs::read(source).map_err(|error| failed(&error))?;
    let text = decode_utf8_text(&bytes).map_err(|error| failed(&error))?;
    serde_json::from_str(&text).map_err(|error| failed(&error))
}
