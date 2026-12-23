use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write;
use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use indexmap::IndexMap;
use pintura_edit::PickEditor;
use pintura_loader::{BookError, BookReader, LibretaReader};
use pintura_model::files::decode_utf8_text;
use pintura_model::{Presentation, is_svg, json, svg_paint};
use pintura_scene::PayloadBuilder;
use pintura_scene::payload::{
    CellPayload, ChartPayload, DeckPayload, EditPayload, FormatPayload, ItemPayload,
    ParagraphPayload, TablePayload, TextPayload,
};
use serde::Serialize;

use crate::PictureCache;

const SCRIPTS: [&str; 6] =
    ["shapes.js", "render.js", "charts.js", "book.js", "navigation.js", "export.js"];
const STYLESHEETS: [&str; 2] = ["slide.css", "export.css"];
/// Fonts every Windows, Mac, and iPhone has, though Android and Linux may draw a lookalike.
const EVERYWHERE: [&str; 6] =
    ["Arial", "Courier New", "Georgia", "Times New Roman", "Trebuchet MS", "Verdana"];

const SIDEBAR_ICON: &str = r#"<svg class="icon" viewBox="0 0 20 20" aria-hidden="true"><rect x="2.5" y="3" width="15" height="14" rx="1.5"></rect><path d="M7.5 3v14"></path></svg>"#;
const BACK_ICON: &str = r#"<svg class="icon" viewBox="0 0 20 20" aria-hidden="true"><path d="M16 10H4.5M9 5l-5 5 5 5"></path></svg>"#;
const PREVIOUS_ICON: &str = r#"<svg class="icon" viewBox="0 0 20 20" aria-hidden="true"><path d="M12.5 4.5 7 10l5.5 5.5"></path></svg>"#;
const NEXT_ICON: &str = r#"<svg class="icon" viewBox="0 0 20 20" aria-hidden="true"><path d="M7.5 4.5 13 10l-5.5 5.5"></path></svg>"#;
const CLOSE_ICON: &str = r#"<svg class="icon" viewBox="0 0 20 20" aria-hidden="true"><path d="M5 5l10 10M15 5 5 15"></path></svg>"#;

/// What the export is doing, with how far it is when it can tell.
pub type Progress<'a> = dyn Fn(&str, Option<f64>) + Sync + 'a;

/// What an export reads and reports to; the defaults are the user's own Libreta and picture cache.
#[derive(Default)]
pub struct HtmlOptions<'a> {
    pub books: Option<&'a dyn BookReader>,
    pub pictures: Option<&'a PictureCache>,
    pub progress: Option<&'a Progress<'a>>,
}

/// One HTML file that draws the presentation with no server: the page's renderer, its stylesheet, the deck, and every
/// picture inlined, for sending to someone who has only a browser.
pub struct HtmlExport;

impl HtmlExport {
    pub fn build(
        presentation: &Presentation,
        assets: &Path,
        options: &HtmlOptions,
    ) -> Result<String, String> {
        let books = options.books.unwrap_or_else(|| LibretaReader::shared());
        let user;
        let pictures = match options.pictures {
            Some(pictures) => pictures,
            None => {
                user = PictureCache::user();
                &user
            }
        };
        let report = |stage: &str, fraction: Option<f64>| {
            if let Some(progress) = options.progress {
                progress(stage, fraction);
            }
        };

        let (deck, pages) = thread::scope(|scope| {
            // A book's page, exported by Libreta, needs nothing of the slides, so it's exported while the pictures
            // encode.
            let exporting = scope.spawn(|| {
                presentation
                    .books
                    .values()
                    .map(|book| Ok((book.id.clone(), books.page(&book.root)?)))
                    .collect::<Result<IndexMap<String, String>, BookError>>()
            });
            let deck = draw(presentation, pictures, &report)?;
            if !presentation.books.is_empty() {
                let one = presentation.books.len() == 1;
                report(if one { "Exporting the book" } else { "Exporting the books" }, None);
            }
            let pages = exporting
                .join()
                .map_err(|_| "exporting the books failed".to_string())?
                .map_err(|error| error.to_string())?;
            Ok::<_, String>((deck, pages))
        })?;
        page(presentation, assets, &deck, &pages)
    }

    /// Each font the slides draw in that the theme's `fonts/` doesn't carry into the page, so the reader sees it only
    /// if they have it installed. Fonts every Windows, Mac, and iPhone has go unmentioned.
    pub fn warnings(presentation: &Presentation) -> Vec<String> {
        let deck = PayloadBuilder::build(presentation, 0, |path, _| path.to_string(), None);
        let mut seen: HashSet<String> = presentation
            .theme
            .faces
            .iter()
            .map(|face| face.family.to_lowercase())
            .chain(EVERYWHERE.iter().map(|family| family.to_lowercase()))
            .collect();
        let mut missing: Vec<&str> = Vec::new();
        for item in deck.slides.iter().flat_map(|slide| slide.items.iter().flatten()) {
            let runs = texts(item)
                .flat_map(|text| &text.paragraphs)
                .flat_map(|paragraph| std::iter::once(&paragraph.mark).chain(&paragraph.runs))
                .filter_map(|run| run.font.as_deref());
            for family in item.chart.iter().map(|chart| chart.text.font.as_str()).chain(runs) {
                if seen.insert(family.to_lowercase()) {
                    missing.push(family);
                }
            }
        }
        missing.sort_unstable();
        let mut warnings = PickEditor::warnings(presentation);
        warnings.extend(missing.into_iter().map(|family| {
            format!(
                "{family} isn't in the theme's fonts/, so readers without it installed see the text in it in another font"
            )
        }));
        warnings
    }
}

fn texts(item: &ItemPayload) -> impl Iterator<Item = &TextPayload> {
    let cells = item.table.iter().flat_map(|table| &table.cells).map(|cell| &cell.text);
    item.text.iter().chain(cells)
}

/// The deck as the page draws it, its pictures and fonts inlined, without what only its authors have a use for.
fn draw(
    presentation: &Presentation,
    pictures: &PictureCache,
    report: &(dyn Fn(&str, Option<f64>) + Sync),
) -> Result<DeckPayload, String> {
    let mut uris: HashMap<(String, Option<String>), String> = encode_all(presentation, pictures, report)?
        .into_iter()
        .map(|(path, uri)| ((path, None), uri))
        .collect();
    let mut failure = None;
    let mut deck = PayloadBuilder::build(
        presentation,
        0,
        |path, fill| {
            let key = (path.to_string(), fill.map(str::to_string));
            if let Some(uri) = uris.get(&key) {
                return uri.clone();
            }
            match data_uri(path, fill, pictures) {
                Ok(uri) => {
                    uris.insert(key, uri.clone());
                    uri
                }
                Err(error) => {
                    failure.get_or_insert(error);
                    String::new()
                }
            }
        },
        None,
    );
    if let Some(error) = failure {
        return Err(error);
    }
    // What the preview needs to write edits back names the files on this machine, and a sent file has no use for it;
    // the reviewers' comments and picks, with the variants they turned down and why, are for the authors, not whoever
    // the file is sent to.
    deck.comments.clear();
    deck.variants.clear();
    deck.picks.clear();
    deck.resolved.clear();
    for slide in &mut deck.slides {
        slide.pick = None;
        slide.rejected = None;
        for item in slide.items.iter_mut().flatten() {
            item.edit = EditPayload::default();
            let cells = item.table.iter_mut().flat_map(|table| &mut table.cells).map(|cell| &mut cell.text);
            for paragraph in item.text.iter_mut().chain(cells).flat_map(|text| &mut text.paragraphs) {
                for run in std::iter::once(&mut paragraph.mark).chain(&mut paragraph.runs) {
                    run.field_edit = None;
                }
            }
        }
    }
    Ok(deck)
}

/// Encoding the pictures is the slow part of the export, so each is encoded once, all at the same time, however many
/// slides draw it.
fn encode_all(
    presentation: &Presentation,
    pictures: &PictureCache,
    report: &(dyn Fn(&str, Option<f64>) + Sync),
) -> Result<Vec<(String, String)>, String> {
    let paths: Vec<String> = PayloadBuilder::presentation_media(presentation)
        .into_iter()
        .filter(|path| matches!(PayloadBuilder::served_type(path), Some("image/png" | "image/jpeg")))
        .collect();
    report("Exporting pictures", Some(0.0));
    let next = AtomicUsize::new(0);
    let encoded: Mutex<Vec<(String, String)>> = Mutex::new(Vec::with_capacity(paths.len()));
    let workers = thread::available_parallelism().map_or(1, usize::from).min(paths.len());
    thread::scope(|scope| {
        let running: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    while let Some(path) = paths.get(next.fetch_add(1, Ordering::Relaxed)) {
                        let uri = data_uri(path, None, pictures)?;
                        // Reported under the lock, so the share never goes back.
                        let mut encoded = encoded.lock().unwrap_or_else(|error| error.into_inner());
                        encoded.push((path.clone(), uri));
                        report("Exporting pictures", Some(encoded.len() as f64 / paths.len() as f64));
                    }
                    Ok::<(), String>(())
                })
            })
            .collect();
        running
            .into_iter()
            .try_for_each(|worker| worker.join().map_err(|_| "encoding a picture failed".to_string())?)
    })?;
    Ok(encoded.into_inner().unwrap_or_else(|error| error.into_inner()))
}

fn data_uri(path: &str, fill: Option<&str>, pictures: &PictureCache) -> Result<String, String> {
    let content_type = PayloadBuilder::served_type(path).unwrap_or("application/octet-stream");
    let original = fs::read(path).map_err(|error| format!("{path}: {error}"))?;
    let (kind, bytes) = match fill {
        Some(hex) if is_svg(path) => {
            let svg = decode_utf8_text(&original).map_err(|error| format!("{path}: {error}"))?;
            (content_type, svg_paint::recolor(&svg, hex)?.into_bytes())
        }
        _ if matches!(content_type, "image/png" | "image/jpeg") => {
            match pictures.get(&original, "webp", || crate::webp::encode(&original)) {
                Some(webp) if webp.len() < original.len() => ("image/webp", webp),
                _ => (content_type, original),
            }
        }
        _ => (content_type, original),
    };
    Ok(format!("data:{kind};base64,{}", STANDARD.encode(bytes)))
}

fn page(
    presentation: &Presentation,
    assets: &Path,
    deck: &DeckPayload,
    pages: &IndexMap<String, String>,
) -> Result<String, String> {
    let asset = |name: &str| {
        let path = assets.join(name);
        fs::read(&path)
            .and_then(|bytes| decode_utf8_text(&bytes))
            .map_err(|error| format!("{}: {error}", path.display()))
    };
    let mut html = String::new();
    let mut line = |text: &str| {
        html.push_str(text);
        html.push('\n');
    };
    line("<!doctype html>");
    line("<html lang=\"en\">");
    line("<head>");
    line("<meta charset=\"utf-8\">");
    line("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1, viewport-fit=cover\">");
    line(&format!("<title>{}</title>", encode(&presentation.name)));
    for stylesheet in STYLESHEETS {
        line(&format!("<style>\n{}\n</style>", asset(stylesheet)?));
    }
    line("<noscript><style>body.exported { overflow: auto; } .layout { display: none; } .deck-text { display: block; }</style></noscript>");
    line("</head>");
    line("<body class=\"exported\">");
    line(&words(deck));
    line("<div class=\"layout nav-hidden\">");
    line(&format!(
        "<nav class=\"sidebar\" aria-label=\"Slides\"><div class=\"sidebar-head\">\
         <div class=\"deck-name\" id=\"deck-name\"></div>\
         <button type=\"button\" class=\"icon-button\" id=\"nav-hide\" title=\"Hide slides (\\)\" \
         aria-label=\"Hide slides\">{SIDEBAR_ICON}</button>\
         </div><div class=\"sidebar-scroll\"><div id=\"thumbnails\"></div></div></nav>"
    ));
    line(&format!(
        "<main id=\"view\"><div class=\"export-bar\">\
         <button type=\"button\" class=\"icon-button\" id=\"nav-show\" title=\"Show slides (\\)\" \
         aria-label=\"Show slides\">{SIDEBAR_ICON}</button>\
         <button type=\"button\" id=\"present-button\" title=\"Present (P)\">Present</button></div>\
         <div class=\"export-slide\" id=\"slide\"></div>\
         <div class=\"export-turn\"><button type=\"button\" class=\"icon-button\" id=\"previous\" \
         title=\"Previous slide (\u{2190})\" aria-label=\"Previous slide\">{PREVIOUS_ICON}</button>\
         <span id=\"counter\" aria-live=\"polite\"></span>\
         <button type=\"button\" class=\"icon-button\" id=\"next\" title=\"Next slide (\u{2192})\" \
         aria-label=\"Next slide\">{NEXT_ICON}</button></div>\
         <div class=\"trace-hint\" id=\"trace-hint\" hidden><span id=\"trace-hint-text\"></span>\
         <button type=\"button\" id=\"trace-hint-close\" aria-label=\"Close hint\">{CLOSE_ICON}</button></div></main>"
    ));
    line("</div>");
    line(&format!(
        "<div class=\"present\" id=\"present\" hidden>\
         <button type=\"button\" class=\"icon-button\" id=\"present-exit\" title=\"Stop presenting (Esc)\" \
         aria-label=\"Stop presenting\">{CLOSE_ICON}</button>\
         <p class=\"present-hint\">Turn your phone sideways for a larger slide</p></div>"
    ));
    if !pages.is_empty() {
        line(&format!(
            "<div class=\"book\" id=\"book\"><div class=\"book-bar\">\
             <button type=\"button\" id=\"book-back\">{BACK_ICON}<span id=\"book-back-label\"></span></button></div>\
             <iframe id=\"book-frame\" title=\"Book\"></iframe></div>"
        ));
    }
    line(&format!("<script type=\"application/json\" id=\"deck\">{}</script>", script_json(deck)?));
    // A number traced to a book opens it beside the slide, so the reader can follow it without Libreta.
    if !pages.is_empty() {
        line(&format!("<script type=\"application/json\" id=\"books\">{}</script>", script_json(pages)?));
    }
    for script in SCRIPTS {
        line(&format!("<script>\n{}\n</script>", asset(script)?));
    }
    line("</body>");
    line("</html>");
    Ok(html)
}

/// The slides' words, tables, and chart data as a plain document at the top of the page, for whoever reads it without
/// running its scripts: a crawler, a reader view, or a browser with scripts off. The stylesheet hides it wherever the
/// scripts draw the slides. What the layout draws, such as a footer or page number, is left out.
fn words(deck: &DeckPayload) -> String {
    let mut html = String::from("<article class=\"deck-text\" id=\"deck-text\">\n");
    let _ = writeln!(html, "<h1>{}</h1>", encode(&deck.name));
    for slide in &deck.slides {
        let mut items: Vec<&ItemPayload> =
            slide.items.iter().flatten().filter(|item| item.owner == "slide").collect();
        let title = items
            .iter()
            .position(|item| item.role.as_deref() == Some("title"))
            .map(|index| items.remove(index));
        let heading = match title.and_then(|item| item.text.as_ref()) {
            Some(text) => lines(text).join(" "),
            None => encode(slide.title.as_deref().unwrap_or("")),
        };
        let _ = writeln!(html, "<section id=\"slide-{}\">", encode(&slide.id));
        if !heading.is_empty() {
            let _ = writeln!(html, "<h2>{heading}</h2>");
        }
        for item in items {
            if let Some(table) = &item.table {
                write_table(&mut html, table);
            } else if let Some(chart) = &item.chart {
                write_chart(&mut html, chart);
            } else if let Some(text) = &item.text {
                write_paragraphs(&mut html, &text.paragraphs);
            }
        }
        html.push_str("</section>\n");
    }
    html.push_str("</article>");
    html
}

fn write_paragraphs(html: &mut String, paragraphs: &[ParagraphPayload]) {
    let mut listing = false;
    for paragraph in paragraphs {
        let line = runs(paragraph);
        if line.is_empty() {
            continue;
        }
        let bulleted = paragraph.bullet.is_some();
        if bulleted != listing {
            html.push_str(if bulleted { "<ul>\n" } else { "</ul>\n" });
            listing = bulleted;
        }
        let tag = if bulleted { "li" } else { "p" };
        let _ = writeln!(html, "<{tag}>{line}</{tag}>");
    }
    if listing {
        html.push_str("</ul>\n");
    }
}

fn lines(text: &TextPayload) -> Vec<String> {
    text.paragraphs.iter().map(runs).filter(|line| !line.is_empty()).collect()
}

fn runs(paragraph: &ParagraphPayload) -> String {
    if paragraph.runs.iter().all(|run| run.text.trim().is_empty()) {
        return String::new();
    }
    let line: String = paragraph
        .runs
        .iter()
        .map(|run| {
            let text = encode(&run.text).replace('\n', "<br>");
            match &run.link {
                Some(link) => format!("<a href=\"{}\">{text}</a>", encode(link)),
                None => text,
            }
        })
        .collect();
    line.trim().to_string()
}

fn write_table(html: &mut String, table: &TablePayload) {
    html.push_str("<table>\n");
    let mut rows: BTreeMap<i32, Vec<&CellPayload>> = BTreeMap::new();
    for cell in &table.cells {
        rows.entry(cell.row).or_default().push(cell);
    }
    for mut row in rows.into_values() {
        row.sort_by_key(|cell| cell.column);
        html.push_str("<tr>");
        for cell in row {
            html.push_str("<td");
            if cell.rows > 1 {
                let _ = write!(html, " rowspan=\"{}\"", cell.rows);
            }
            if cell.columns > 1 {
                let _ = write!(html, " colspan=\"{}\"", cell.columns);
            }
            let _ = write!(html, ">{}</td>", lines(&cell.text).join("<br>"));
        }
        html.push_str("</tr>\n");
    }
    html.push_str("</table>\n");
}

/// A row for each category and a column for each series, each value formatted as its label is, or else as its axis is.
fn write_chart(html: &mut String, chart: &ChartPayload) {
    html.push_str("<table>\n");
    if let Some(title) = chart.title.as_deref().filter(|title| !title.is_empty()) {
        let _ = writeln!(html, "<caption>{}</caption>", encode(title));
    }
    html.push_str("<tr><td></td>");
    for series in &chart.series {
        let _ = write!(html, "<th scope=\"col\">{}</th>", encode(&series.name));
    }
    html.push_str("</tr>\n");
    for (index, category) in chart.categories.iter().enumerate() {
        let _ = write!(html, "<tr><th scope=\"row\">{}</th>", encode(category));
        for series in &chart.series {
            let axis = if series.secondary { &chart.secondary_axis } else { &chart.value_axis };
            let format = series
                .labels
                .as_ref()
                .and_then(|labels| labels.format.as_ref())
                .or_else(|| axis.as_ref().and_then(|axis| axis.format.as_ref()));
            let value = series.values.get(index).copied().flatten();
            let text = value.map_or(String::new(), |value| encode(&number(value, format)));
            let _ = write!(html, "<td>{text}</td>");
        }
        html.push_str("</tr>\n");
    }
    html.push_str("</table>\n");
}

/// A value as charts.js's `formatNumber` labels it, so the text says what the chart shows.
fn number(value: f64, format: Option<&FormatPayload>) -> String {
    let Some(format) = format else {
        return general(value);
    };
    let scaled = value * format.scale;
    let decimals = format.decimals.max(0) as usize;
    let digits = fixed(scaled.abs(), decimals);
    let (whole, fraction) = digits.split_at(digits.len() - decimals);
    let mut text = format.prefix.clone();
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index) % 3 == 0 {
            text.push_str(&format.separator);
        }
        text.push(digit);
    }
    if decimals > 0 {
        text.push_str(&format.decimal);
        text.push_str(fraction);
    }
    text.push_str(&format.suffix);
    if scaled >= 0.0 {
        text
    } else if format.negative == "parentheses" {
        format!("({text})")
    } else {
        format!("-{text}")
    }
}

/// A positive number's digits with `decimals` of them after the point, which is left out, rounded half up from the 15
/// digits a double holds, so 2.675 to two decimals is 2.68.
fn fixed(value: f64, decimals: usize) -> String {
    let scientific = format!("{value:.14e}");
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let mut digits: Vec<u8> = mantissa.bytes().filter(|byte| *byte != b'.').collect();
    let kept = exponent.parse::<i64>().unwrap_or(0) + 1 + decimals as i64;
    if kept < 0 {
        digits.clear();
    } else if (kept as usize) < digits.len() {
        let up = digits[kept as usize] >= b'5';
        digits.truncate(kept as usize);
        if up {
            match digits.iter().rposition(|digit| *digit != b'9') {
                Some(last) => {
                    digits[last] += 1;
                    digits[last + 1..].fill(b'0');
                }
                None => {
                    digits.fill(b'0');
                    digits.insert(0, b'1');
                }
            }
        }
    } else {
        digits.resize(kept as usize, b'0');
    }
    let digits = String::from_utf8(digits).unwrap_or_default();
    format!("{digits:0>width$}", width = decimals + 1)
}

/// A number without a format, to ten significant digits.
fn general(value: f64) -> String {
    let rounded: f64 = format!("{value:.9e}").parse().unwrap_or(value);
    let size = rounded.abs();
    if rounded == 0.0 || (1e-5..1e15).contains(&size) {
        return format!("{rounded}");
    }
    let scientific = format!("{rounded:E}");
    match scientific.split_once('E') {
        Some((mantissa, exponent)) => {
            let sign = if exponent.starts_with('-') { '-' } else { '+' };
            format!("{mantissa}E{sign}{:0>2}", exponent.trim_start_matches('-'))
        }
        None => scientific,
    }
}

fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            '\u{a0}'..='\u{ff}' | '\u{10000}'.. => {
                let _ = write!(out, "&#{};", u32::from(character));
            }
            _ => out.push(character),
        }
    }
    out
}

/// "</" would end the script element early, and "<!--<script" would keep the real end from ending it; JSON has "<" only
/// inside strings, where its escape reads the same.
fn script_json<T: Serialize>(value: &T) -> Result<String, String> {
    let text = json::to_string(value).map_err(|error| error.to_string())?;
    Ok(text.replace('<', "\\u003c"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn format(decimals: i32, negative: &str) -> FormatPayload {
        FormatPayload {
            scale: 1.0,
            decimals,
            separator: ",".to_string(),
            decimal: ".".to_string(),
            prefix: "$".to_string(),
            suffix: "M".to_string(),
            negative: negative.to_string(),
            negative_color: None,
        }
    }

    #[test]
    fn a_formatted_number_rounds_half_up_and_groups_its_thousands() {
        for (value, decimals, negative, expected) in [
            (2.675, 2, "minus", "$2.68M"),
            (0.5, 0, "minus", "$1M"),
            (0.04, 0, "minus", "$0M"),
            (0.04, 1, "minus", "$0.0M"),
            (0.06, 1, "minus", "$0.1M"),
            (999_999.95, 1, "minus", "$1,000,000.0M"),
            (1_234_567.0, 0, "minus", "$1,234,567M"),
            (-1234.5, 1, "parentheses", "($1,234.5M)"),
            (-3.0, 0, "minus", "-$3M"),
            (0.0, 2, "minus", "$0.00M"),
        ] {
            assert_eq!(number(value, Some(&format(decimals, negative))), expected, "{value}");
        }
    }

    #[test]
    fn a_number_without_a_format_keeps_ten_digits() {
        for (value, expected) in [
            (0.1 + 0.2, "0.3"),
            (-12.5, "-12.5"),
            (1234.0, "1234"),
            (1.0 / 3.0, "0.3333333333"),
            (2e15, "2E+15"),
            (0.0000025, "2.5E-06"),
        ] {
            assert_eq!(number(value, None), expected);
        }
    }
}
