use std::cell::RefCell;
use std::fs;
use std::io::Write;
use std::path::Path;

use pintura_browser::HeadlessBrowser;
use pintura_export::{
    ExportBuilder, ExportOptions, ExportReport, Exporter, HtmlExport, HtmlOptions, SvgRequest, ToolHost, ToolHosts,
};
use pintura_loader::{PickFile, load_presentation};
use pintura_model::{SlideSelection, full_path, json};
use pintura_server::PreviewServer;

/// `pintura --export-html`, `--export`, and `--export-json`: a standalone web page, a PowerPoint deck, and the model the
/// exporter reads.
pub struct ExportCommand;

impl ExportCommand {
    pub fn html(root: &Path, output: &str, writer: &mut dyn Write) -> Result<i32, String> {
        let file = full_path(Path::new(output));
        let presentation =
            load_presentation(root, None, None, None).map_err(|error| error.to_string())?;
        let html = HtmlExport::build(
            &presentation,
            &PreviewServer::interface_folder(),
            &HtmlOptions::default(),
        )?;
        fs::write(&file, html).map_err(|error| format!("{}: {error}", file.display()))?;
        let mut report = format!("{}\n", file.display());
        let warnings = HtmlExport::warnings(&presentation);
        if !warnings.is_empty() {
            report.push_str("\nwhat the page can't carry:\n");
            for warning in warnings {
                report.push_str(&format!("- {warning}\n"));
            }
        }
        writer.write_all(report.as_bytes()).map_err(|error| error.to_string())?;
        Ok(0)
    }

    /// `error` hears the progress when `interactive`.
    pub fn pptx(
        root: &Path,
        output: &str,
        only: Option<&SlideSelection>,
        writer: &mut dyn Write,
        error: &mut dyn Write,
        interactive: bool,
    ) -> Result<i32, String> {
        Self::pptx_through(&*ToolHosts::default_host()?, root, output, only, writer, error, interactive)
    }

    pub fn pptx_through(
        tools: &dyn ToolHost,
        root: &Path,
        output: &str,
        only: Option<&SlideSelection>,
        writer: &mut dyn Write,
        error: &mut dyn Write,
        interactive: bool,
    ) -> Result<i32, String> {
        let presentation = load_presentation(root, None, None, None).map_err(|error| error.to_string())?;
        let error = RefCell::new(error);
        let show = |text: String| {
            let mut error = error.borrow_mut();
            let _ = error.write_all(text.as_bytes()).and_then(|()| error.flush());
        };
        let progress = |fraction: f64| show(format!("\rexporting {:.0}%", fraction * 100.0));
        let options = ExportOptions {
            progress: interactive.then_some(&progress as &dyn Fn(f64)),
            fresh: false,
            only,
            rasterize: &rasterize,
        };
        let written = Exporter::write(&presentation, Path::new(output), tools, &options);
        if interactive {
            show("\r\u{1b}[K".to_string());
        }
        let report = describe(&written?, &PickFile::warnings(&presentation));
        writer.write_all(report.as_bytes()).map_err(|error| error.to_string())?;
        Ok(i32::from(presentation.slides.iter().any(|slide| slide.error.is_some())))
    }

    pub fn json(root: &Path, writer: &mut dyn Write) -> Result<i32, String> {
        let presentation =
            load_presentation(root, None, None, None).map_err(|error| error.to_string())?;
        let deck = ExportBuilder::build(&presentation)?;
        let text = json::to_string(&deck).map_err(|error| error.to_string())?;
        writeln!(writer, "{text}").map_err(|error| error.to_string())?;
        Ok(i32::from(deck.slides.iter().any(|slide| slide.error.is_some())))
    }
}

fn rasterize(pictures: &[SvgRequest]) -> Result<Vec<Vec<u8>>, String> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?;
    runtime.block_on(HeadlessBrowser::rasterize(pictures)).map_err(|error| error.to_string())
}

fn describe(report: &ExportReport, picks: &[String]) -> String {
    let count = |count: usize, noun: &str| format!("{count} {noun}{}", if count == 1 { "" } else { "s" });
    let reused = match report.reused {
        0 => String::new(),
        reused => format!(" ({reused} unchanged since the last export)"),
    };
    let mut text = format!(
        "{}: {} slides{reused}, {} operations, {:.1}s\n",
        report.file.display(),
        report.slides,
        report.calls,
        report.elapsed.as_secs_f64()
    );
    let billed = report.billed;
    if billed.slides + billed.layouts + billed.masters > 0 {
        text.push_str(&format!("billed: {}", count(billed.slides, "slide")));
        if billed.masters > 0 {
            text.push_str(&format!(
                ", {}, {}\nthe master and layouts bill when the deck is built from scratch, as on a first export or \
                 after a theme or layout change",
                count(billed.layouts, "layout"),
                count(billed.masters, "master")
            ));
        }
        text.push('\n');
    }
    if let Some(aside) = &report.edited {
        text.push_str(&format!(
            "the deck had been saved since the last export, so it was moved to {} and the presentation exported \
             afresh\n",
            aside.display()
        ));
    }
    let mut list = |heading: &str, lines: &[String]| {
        if !lines.is_empty() {
            text.push_str(&format!("\n{heading}\n"));
            lines.iter().for_each(|line| text.push_str(&format!("- {line}\n")));
        }
    };
    list("picks waiting on the reviewer:", picks);
    list("what the deck can't reproduce:", &report.gaps);
    // Empty in release builds.
    list("workarounds:", &report.workarounds);
    text
}
