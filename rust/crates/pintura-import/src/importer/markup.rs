//! Text as the presentation's files write it: markup, plain text, and CSV.

use pintura_export::node::items;
use pintura_export::vocabulary::is_numbered;
use pintura_model::{Markup, Reference, YamlValue, YamlWriter};
use serde_json::Value;

use super::values::yaml;
use super::{RunSpan, Styling};
use crate::json::{text, whole};

/// Paragraphs as markup, with each paragraph's style and each run's span once the text is styled, and plain until then.
/// A box's markup of several lines ends in a line break, as a YAML block does.
pub fn markup(paragraphs: &[Value], styling: Option<&Styling>, block: bool) -> String {
    let mut lines = Vec::new();
    for (index, paragraph) in paragraphs.iter().enumerate() {
        let runs = items(&paragraph["runs"]);
        // The markup styles a paragraph by the line after its style, which an empty one doesn't have.
        if let Some(style) = styling.and_then(|styling| styling.paragraphs[index].as_ref())
            && !runs.is_empty()
        {
            lines.push(format!("{{.{style}}}"));
        }
        let content = match styling {
            None => plain(runs, false, true),
            Some(styling) => runs.iter().zip(&styling.spans[index]).map(|(run, span)| spanned(run, span)).collect(),
        };
        let level = whole(&paragraph["level"]).unwrap_or(0);
        lines.push(if level > 0 {
            let indent = " ".repeat((level as usize - 1) * 2);
            let bullet = text(paragraph, "bullet").filter(|bullet| is_numbered(bullet)).unwrap_or("-");
            format!("{indent}{bullet} {content}")
        } else {
            Markup::escape_line_start(&content)
        });
    }
    let end = if block && lines.len() > 1 { "\n" } else { "" };
    lines.join("\n") + end
}

pub fn plain(runs: &[Value], plain: bool, links: bool) -> String {
    let word = |run: &Value| {
        let words = words(run, plain);
        match text(run, "link") {
            Some(link) if links => format!("[{words}]({link})"),
            _ => words,
        }
    };
    runs.iter().map(word).collect()
}

/// The run's field, but for a book reference, which the imported folder keeps as the text it showed since it includes
/// no book.
pub fn field(run: &Value) -> Option<&str> {
    text(run, "field").filter(|field| !Reference::looks(field))
}

fn words(run: &Value, plain: bool) -> String {
    match field(run) {
        Some(field) => format!("${{{field}}}"),
        None => escape(text(run, "text").unwrap_or_default(), plain),
    }
}

fn spanned(run: &Value, span: &RunSpan) -> String {
    let mut written = words(run, false);
    if let Some(link) = text(run, "link") {
        written = format!("[{written}]({link})");
    }
    let mut attributes: Vec<String> = span.styles.iter().map(|style| format!(".{style}")).collect();
    for (key, value) in &span.own {
        let value = match yaml(value) {
            YamlValue::Float(number) => YamlWriter::number(number),
            YamlValue::Bool(flag) => flag.to_string(),
            YamlValue::String(text) => text,
            _ => String::new(),
        };
        attributes.push(if value.contains(' ') { format!("{key}=\"{value}\"") } else { format!("{key}={value}") });
    }
    if !attributes.is_empty() {
        written = format!("[{written}]{{{}}}", attributes.join(" "));
    }
    if span.italic {
        written = format!("*{written}*");
    }
    if span.bold {
        written = format!("**{written}**");
    }
    written
}

fn escape(text: &str, plain: bool) -> String {
    let mut escaped = String::with_capacity(text.len());
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        let field = letter == '$' && letters.peek() == Some(&'{');
        if field || (!plain && matches!(letter, '\\' | '*' | '[' | ']')) {
            escaped.push('\\');
        }
        escaped.push(letter);
    }
    escaped
}

/// The CSV the data was read from, or one named for the chart or table when it came from a book, whose values the
/// import keeps.
pub fn csv_path(properties: &Value, stem: &str) -> String {
    match text(properties, "data") {
        Some(data) if data.to_ascii_lowercase().ends_with(".csv") => data.to_string(),
        _ => format!("{stem}.csv"),
    }
}

pub fn csv_line(cells: &[String]) -> String {
    let cells: Vec<String> = cells.iter().map(|cell| csv_cell(cell)).collect();
    cells.join(",") + "\n"
}

/// A CSV cell, quoted where it holds a separator, a quote, a line break, or spaces at either end, which an unquoted
/// cell loses.
fn csv_cell(text: &str) -> String {
    if text.contains([',', '"', '\n']) || text.trim().len() != text.len() {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_string()
    }
}
