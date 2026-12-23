use std::fs;
use std::io::Write;
use std::path::Path;

use pintura_export::{HtmlExport, HtmlOptions};
use pintura_loader::load_presentation;
use pintura_model::full_path;
use pintura_server::PreviewServer;

/// `pintura --export-html`: a standalone web page.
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
}
