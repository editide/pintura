use std::collections::HashSet;
use std::io::Write;
use std::path::Path;

use pintura_model::{Presentation, SlideSelection, json};
use serde::Serialize;

pub use pintura_edit::checks::{Checks, Finding, FontSetting, plain};
pub use pintura_scene::{
    BoxMeasure, ChartLabel, ChartMeasure, ContrastMeasure, FontMeasure, Measurement,
    PictureMeasure, Runt,
};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CheckReport {
    errors: usize,
    warnings: usize,
    findings: Vec<Finding>,
}

pub struct CheckRunner;

impl CheckRunner {
    pub fn run(
        root: &Path,
        export: bool,
        only: Option<&SlideSelection>,
        json_out: bool,
        output: &mut dyn Write,
    ) -> Result<i32, String> {
        let presentation = match pintura_loader::load_presentation(root, None, None, None) {
            Ok(p) => p,
            Err(err) => {
                let findings = vec![Finding::from_load_error(&err, "presentation")];
                return report(&findings, json_out, output);
            }
        };
        let findings = Checks::all(
            &presentation,
            &Measurement::empty(),
            FontSetting::default_setting(),
            export,
        );
        let filtered = named(findings, &presentation, only)?;
        report(&filtered, json_out, output)
    }
}

fn named(
    findings: Vec<Finding>,
    presentation: &Presentation,
    only: Option<&SlideSelection>,
) -> Result<Vec<Finding>, String> {
    let Some(sel) = only else {
        return Ok(findings);
    };
    let picked: HashSet<String> = presentation
        .named(sel)
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|s| s.id.clone())
        .collect();
    Ok(findings
        .into_iter()
        .filter(|finding| match &finding.slide {
            None => finding.level == "error",
            Some(slide) => picked.contains(slide),
        })
        .collect())
}

fn report(findings: &[Finding], json_out: bool, output: &mut dyn Write) -> Result<i32, String> {
    let errors = findings.iter().filter(|f| f.level == "error").count();
    let warnings = findings.len() - errors;
    if json_out {
        let payload = CheckReport {
            errors,
            warnings,
            findings: findings.to_vec(),
        };
        let text = json::to_string(&payload).map_err(|e| e.to_string())?;
        writeln!(output, "{text}").map_err(|e| e.to_string())?;
    } else {
        write_findings(findings, output).map_err(|e| e.to_string())?;
        if findings.is_empty() {
            writeln!(output, "no findings").map_err(|e| e.to_string())?;
        } else {
            let err_word = if errors == 1 { "error" } else { "errors" };
            let warn_word = if warnings == 1 { "warning" } else { "warnings" };
            writeln!(output, "{errors} {err_word}, {warnings} {warn_word}")
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(if errors > 0 { 1 } else { 0 })
}

fn write_findings(findings: &[Finding], output: &mut dyn Write) -> std::io::Result<()> {
    let width = findings
        .iter()
        .map(|f| f.where_at.chars().count())
        .max()
        .unwrap_or(0);
    for finding in findings {
        writeln!(
            output,
            "{:<8} {:<width$}  {finding}",
            finding.level, finding.where_at
        )?;
    }
    Ok(())
}
