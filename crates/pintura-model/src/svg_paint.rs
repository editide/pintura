use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::{BytesCData, BytesRef, BytesStart, BytesText, Event};
use quick_xml::{Reader, Writer, XmlVersion};
use regex::Regex;
use std::collections::HashSet;
use std::io::Cursor;
use std::sync::OnceLock;

const PAINT_KEYS: [&str; 3] = ["fill", "stroke", "stop-color"];
const KEYS: [&str; 4] = ["fill", "stroke", "stop-color", "color"];
const UNPAINTED: [&str; 3] = ["none", "transparent", "inherit"];

pub fn is_hex(color: &str) -> bool {
    static HEX_RE: OnceLock<Regex> = OnceLock::new();
    HEX_RE
        .get_or_init(|| Regex::new(r"^#[0-9A-Fa-f]{6}$").expect("valid regex"))
        .is_match(color)
}

pub fn recolor(svg: &str, hex: &str) -> Result<String, String> {
    if let Some(err) = malformed(svg) {
        return Err(err);
    }
    let mut reader = Reader::from_str(svg);
    let mut writer = Writer::new(Cursor::new(Vec::new()));
    let mut is_root = true;
    let mut style_depth = 0usize;
    let mut css = String::new();

    loop {
        let event = reader.read_event();
        if style_depth > 0 {
            match &event {
                Ok(Event::Text(t)) => {
                    css.push_str(&t.xml10_content());
                    continue;
                }
                Ok(Event::GeneralRef(r)) => {
                    css.push_str(&referenced(r)?);
                    continue;
                }
                _ if !css.is_empty() => {
                    writer
                        .write_event(Event::Text(BytesText::new(&declarations(&css, hex))))
                        .map_err(|err| err.to_string())?;
                    css.clear();
                }
                _ => {}
            }
        }
        match event {
            Ok(Event::Start(e)) => {
                let local = e.local_name().as_ref().to_string();
                let is_style_el = local == "style";
                let updated = rewrite_start(e, hex, is_root);
                is_root = false;
                writer
                    .write_event(Event::Start(updated))
                    .map_err(|err| err.to_string())?;
                if is_style_el {
                    style_depth += 1;
                }
            }
            Ok(Event::Empty(e)) => {
                let updated = rewrite_start(e, hex, is_root);
                is_root = false;
                writer
                    .write_event(Event::Empty(updated))
                    .map_err(|err| err.to_string())?;
            }
            Ok(Event::End(e)) => {
                let local = e.local_name().as_ref().to_string();
                if local == "style" && style_depth > 0 {
                    style_depth -= 1;
                }
                writer
                    .write_event(Event::End(e))
                    .map_err(|err| err.to_string())?;
            }
            Ok(Event::CData(c)) => {
                if style_depth > 0 {
                    let replaced = declarations(c.as_ref(), hex);
                    writer
                        .write_event(Event::CData(BytesCData::new(replaced)))
                        .map_err(|err| err.to_string())?;
                } else {
                    writer
                        .write_event(Event::CData(c))
                        .map_err(|err| err.to_string())?;
                }
            }
            Ok(Event::DocType(_)) => {
                // Ignore DTDs without entity expansion.
            }
            Ok(Event::Eof) => break,
            Ok(ev) => {
                writer.write_event(ev).map_err(|err| err.to_string())?;
            }
            Err(err) => return Err(err.to_string()),
        }
    }

    let out = writer.into_inner().into_inner();
    String::from_utf8(out).map_err(|err| err.to_string())
}

/// How many different paints an SVG names, so a recolor flattening a multi-colored one can be reported.
pub fn paints(svg: &str) -> Result<usize, String> {
    if let Some(err) = malformed(svg) {
        return Err(err);
    }
    let mut reader = Reader::from_str(svg);
    let mut seen: HashSet<String> = HashSet::new();
    let mut style_depth = 0usize;
    let mut css = String::new();

    loop {
        let event = reader.read_event();
        if style_depth > 0 {
            match &event {
                Ok(Event::Text(t)) => {
                    css.push_str(&t.xml10_content());
                    continue;
                }
                Ok(Event::GeneralRef(r)) => {
                    css.push_str(&referenced(r)?);
                    continue;
                }
                _ => {
                    collect_css_paints(&css, &mut seen);
                    css.clear();
                }
            }
        }
        match event {
            Ok(Event::Start(e)) => {
                let local = e.local_name().as_ref().to_string();
                collect_element_paints(&e, &local, &mut seen);
                if local == "style" {
                    style_depth += 1;
                }
            }
            Ok(Event::Empty(e)) => {
                let local = e.local_name().as_ref().to_string();
                collect_element_paints(&e, &local, &mut seen);
            }
            Ok(Event::End(e)) => {
                let local = e.local_name().as_ref().to_string();
                if local == "style" && style_depth > 0 {
                    style_depth -= 1;
                }
            }
            Ok(Event::CData(c)) if style_depth > 0 => collect_css_paints(c.as_ref(), &mut seen),
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(err) => return Err(err.to_string()),
        }
    }

    Ok(seen.len())
}

/// Why the SVG can't be parsed to recolor, or None when it can.
pub fn malformed(svg: &str) -> Option<String> {
    let mut reader = Reader::from_str(svg);
    let mut depth = 0usize;
    let mut seen_root = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                if depth == 0 && seen_root {
                    return Some("multiple root elements".to_string());
                }
                for attr_res in e.attributes() {
                    let attr = match attr_res {
                        Ok(a) => a,
                        Err(err) => return Some(err.to_string()),
                    };
                    if let Err(err) = attr.normalized_value(XmlVersion::Implicit1_0) {
                        return Some(err.to_string());
                    }
                }
                seen_root = true;
                depth += 1;
            }
            Ok(Event::Empty(e)) => {
                if depth == 0 && seen_root {
                    return Some("multiple root elements".to_string());
                }
                for attr_res in e.attributes() {
                    let attr = match attr_res {
                        Ok(a) => a,
                        Err(err) => return Some(err.to_string()),
                    };
                    if let Err(err) = attr.normalized_value(XmlVersion::Implicit1_0) {
                        return Some(err.to_string());
                    }
                }
                seen_root = true;
            }
            Ok(Event::End(_)) => {
                if depth == 0 {
                    return Some("unexpected closing tag".to_string());
                }
                depth -= 1;
            }
            Ok(Event::Text(t)) => {
                if depth == 0 && !t.trim().is_empty() {
                    return Some("unexpected text outside root element".to_string());
                }
            }
            Ok(Event::GeneralRef(r)) => {
                if let Err(err) = referenced(&r) {
                    return Some(err);
                }
                if depth == 0 {
                    return Some("unexpected text outside root element".to_string());
                }
            }
            Ok(Event::Eof) => {
                if !seen_root {
                    return Some("root element is missing".to_string());
                }
                if depth != 0 {
                    return Some("unexpected end of file".to_string());
                }
                return None;
            }
            Ok(_) => {}
            Err(err) => return Some(err.to_string()),
        }
    }
}

/// The text a reference stands for, which the reader gives apart from the text around it.
fn referenced(reference: &BytesRef) -> Result<String, String> {
    if let Some(character) = reference.resolve_char_ref().map_err(|err| err.to_string())? {
        return Ok(character.to_string());
    }
    let name: &str = reference.as_ref();
    resolve_predefined_entity(name)
        .map(str::to_string)
        .ok_or_else(|| format!("undeclared entity `{name}`"))
}

fn rewrite_start<'a>(e: BytesStart<'a>, hex: &str, is_root: bool) -> BytesStart<'static> {
    let tag_name = e.name().as_ref().to_string();
    let local = e.local_name().as_ref().to_string();
    let is_animate = local.starts_with("animate");

    let mut attrs: Vec<(String, String)> = Vec::new();
    let mut has_fill_attr = false;
    let mut style_value: Option<String> = None;
    let mut has_color_attr = false;

    for attr in e.attributes().flatten() {
        let full_key = attr.key.as_ref().to_string();
        let attr_local = attr.key.local_name().as_ref().to_string();
        let mut val = attr
            .normalized_value(XmlVersion::Implicit1_0)
            .map(|v| v.into_owned())
            .unwrap_or_else(|_| attr.value.to_string());

        if attr_local == "fill" {
            has_fill_attr = true;
        }
        if attr_local == "color" {
            has_color_attr = true;
        }
        if attr_local == "style" {
            style_value = Some(val.clone());
            val = declarations(&val, hex);
        } else if KEYS.contains(&attr_local.as_str())
            && painted(&val)
            && !(is_animate && attr_local == "fill")
        {
            val = hex.to_string();
        }
        attrs.push((full_key, val));
    }

    if is_root {
        if !has_fill_attr && !declares(style_value.as_deref(), "fill") {
            attrs.push(("fill".to_string(), hex.to_string()));
        }
        if has_color_attr {
            for (k, v) in &mut attrs {
                if k == "color" {
                    *v = hex.to_string();
                }
            }
        } else {
            attrs.push(("color".to_string(), hex.to_string()));
        }
    }

    let mut out = BytesStart::new(tag_name);
    for (k, v) in attrs {
        out.push_attribute((k.as_str(), v.as_str()));
    }
    out
}

fn collect_element_paints(e: &BytesStart<'_>, element_local: &str, seen: &mut HashSet<String>) {
    let is_animate = element_local.starts_with("animate");
    for attr in e.attributes().flatten() {
        let local_name = attr.key.local_name();
        let attr_local: &str = local_name.as_ref();
        let Ok(val) = attr.normalized_value(XmlVersion::Implicit1_0) else {
            continue;
        };
        if !is_animate && PAINT_KEYS.contains(&attr_local) {
            let norm = val.trim().to_ascii_lowercase();
            if painted(&norm) && !norm.starts_with("url(") {
                seen.insert(norm);
            }
        }
        if attr_local == "style" {
            collect_css_paints(&val, seen);
        }
    }
}

fn collect_css_paints(css: &str, seen: &mut HashSet<String>) {
    for (key, value, _, _) in css_declarations(css) {
        if key != "color" {
            let norm = value.trim().to_ascii_lowercase();
            if painted(&norm) && !norm.starts_with("url(") {
                seen.insert(norm);
            }
        }
    }
}

fn painted(value: &str) -> bool {
    let lower = value.trim().to_ascii_lowercase();
    !UNPAINTED.contains(&lower.as_str())
}

fn declares(css: Option<&str>, target_key: &str) -> bool {
    let Some(css) = css else {
        return false;
    };
    css_declarations(css)
        .into_iter()
        .any(|(key, _, _, _)| key == target_key)
}

fn declarations(css: &str, hex: &str) -> String {
    let matches = css_declarations(css);
    if matches.is_empty() {
        return css.to_string();
    }
    let mut out = String::with_capacity(css.len());
    let mut last = 0usize;
    for (key, value, start, end) in matches {
        if painted(value) {
            out.push_str(&css[last..start]);
            out.push_str(key);
            out.push_str(": ");
            out.push_str(hex);
            last = end;
        }
    }
    out.push_str(&css[last..]);
    out
}

fn css_declarations(css: &str) -> Vec<(&str, &str, usize, usize)> {
    static DECL_RE: OnceLock<Regex> = OnceLock::new();
    let re = DECL_RE.get_or_init(|| {
        Regex::new(r#"(?P<key>fill|stroke|stop-color|color)\s*:\s*(?P<value>[^;}"]+)"#)
            .expect("valid regex")
    });
    let bytes = css.as_bytes();
    let mut out = Vec::new();
    for caps in re.captures_iter(css) {
        let full = caps.get(0).unwrap();
        let key_m = caps.name("key").unwrap();
        let val_m = caps.name("value").unwrap();
        // Emulate (?<![\w-]) lookbehind
        if full.start() > 0 {
            if let Some(prev) = css[..full.start()].chars().next_back() {
                if prev.is_alphanumeric() || prev == '_' || prev == '-' {
                    continue;
                }
            }
        }
        // Emulate (?=\s*(;|}|$)) lookahead
        let valid_end = match bytes.get(full.end()) {
            None | Some(b';') | Some(b'}') => true,
            _ => false,
        };
        if !valid_end {
            continue;
        }
        let trimmed_val = val_m.as_str().trim_end();
        let val_end = val_m.start() + trimmed_val.len();
        out.push((key_m.as_str(), trimmed_val, full.start(), val_end));
    }
    out
}
