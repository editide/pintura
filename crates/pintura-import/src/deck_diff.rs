use std::io::Write;
use std::path::Path;

use pintura_edit::{ChangeEntry, DeckDiff, DiffCommand, Differ, ItemDiff, SlideDiff};
use pintura_export::{DeckReads, ToolHosts};
use pintura_loader::load_presentation;
use pintura_model::{Presentation, SlideSelection, Temporary, full_path, json};
use serde::Serialize;
use serde_json::Value;

use crate::command::Discarded;
use crate::importer::Importer;
use crate::json::{distinct, file_name, unique_suffix};
use crate::power_point::PowerPointMapping;

/// `pintura --diff <deck.pptx>`: what a deck changed from the presentation it was exported from.
pub struct DeckDiffCommand;

#[derive(Serialize)]
struct Report<'a> {
    slides: &'a [SlideDiff],
    causes: &'a [pintura_edit::CauseDiff],
    unread: &'a [String],
}

impl DeckDiffCommand {
    pub fn run(
        root: &Path,
        deck: &str,
        as_json: bool,
        output: &mut dyn Write,
        only: Option<&SlideSelection>,
    ) -> Result<i32, String> {
        let source = full_path(Path::new(deck));
        if !source.is_file() {
            return Err(format!("no file at {}", source.display()));
        }
        let presentation = load_presentation(root, None, None, None).map_err(|error| error.to_string())?;
        let reads = DeckReads::read(&source, ToolHosts::default_host()?.as_ref())?;
        let (mut diff, findings) = Self::against(&presentation, &reads, &source)?;
        if let Some(only) = only {
            diff = DiffCommand::only(&diff, &presentation, only)?;
        }
        let heading = format!("{} → {}", file_name(&full_path(root)), file_name(&source));
        Self::write(&diff, &findings, deck, &heading, only.is_some(), as_json, output)
            .map_err(|error| error.to_string())?;
        Ok(0)
    }

    fn write(
        diff: &DeckDiff,
        findings: &[String],
        deck: &str,
        heading: &str,
        narrowed: bool,
        as_json: bool,
        output: &mut dyn Write,
    ) -> std::io::Result<()> {
        if as_json {
            let report = Report { slides: &diff.slides, causes: &diff.causes, unread: findings };
            return writeln!(output, "{}", json::to_string(&report)?);
        }
        if narrowed {
            DiffCommand::write(diff, heading, output)?;
        } else {
            DiffCommand::overview(diff, heading, output)?;
            if !diff.slides.is_empty() {
                writeln!(output, "\n--diff {deck} --slides <list> lists each change on the slides it names.")?;
            }
        }
        if !findings.is_empty() {
            writeln!(output, "\nnot compared, since the deck's reading of them didn't land:")?;
            for finding in findings {
                writeln!(output, "- {finding}")?;
            }
        }
        Ok(())
    }

    /// What `deck`, as editide's `reads` see it, changed from `presentation`: slides paired by number and items by
    /// kind, frame, and text, since the export keeps no ids, named by the presentation's ids. Values compare as drawn,
    /// so a number a reference renders matches the same number typed in PowerPoint. The findings are what the deck's
    /// import couldn't read.
    pub fn against(presentation: &Presentation, reads: &Value, deck: &Path) -> Result<(DeckDiff, Vec<String>), String> {
        let scratch = Discarded(Temporary::folder(&["compare", &unique_suffix()]));
        let mapped = PowerPointMapping::map(reads, deck, &scratch.0.join("media"), false)?;
        let folder = scratch.0.join("presentation");
        let imported = Importer::import(mapped.deck, &mapped.media, &folder)?;
        let read = load_presentation(&folder, None, None, None).map_err(|error| error.to_string())?;
        let diff = Differ::compare(presentation, &read, true, None);
        // The import's findings name its own slide ids, which mean nothing in the presentation.
        let named = |finding: String| {
            read.slides.iter().fold(finding, |finding, slide| {
                let ours = usize::try_from(slide.number - 1)
                    .ok()
                    .and_then(|index| presentation.slides.get(index))
                    .map_or_else(|| format!("slide {}", slide.number), |own| own.id.clone());
                finding.replace(&format!("slide:{}/", slide.id), &format!("{ours}/"))
            })
        };
        // The deck's side takes its values from a theme the import made up, so no change is the theme's doing.
        let uncaused = |item: ItemDiff| ItemDiff {
            changes: item.changes.into_iter().map(|change| ChangeEntry { cause: None, ..change }).collect(),
            ..item
        };
        let slides = diff
            .slides
            .into_iter()
            .map(|slide| SlideDiff { items: slide.items.into_iter().map(uncaused).collect(), ..slide })
            .collect();
        let own = DeckDiff { slides, causes: Vec::new(), renamed: None };
        // The rest of the import's findings say how its files differ from the deck, which the diff already compares.
        let unread = imported.findings.into_iter().filter(|finding| finding.contains("left out"));
        let findings = distinct(mapped.findings.into_iter().chain(unread).map(named).collect());
        Ok((DiffCommand::without(&own, &DiffCommand::EXPORT_GAPS), findings))
    }
}
