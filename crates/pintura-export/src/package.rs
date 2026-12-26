//! What a deck's package holds that editide's tools can't set.

use std::fs::{self, File};
use std::io::{Cursor, Read, Write};
use std::path::Path;

use chrono::Utc;
use quick_xml::events::{BytesEnd, BytesStart, BytesText, Event};
use quick_xml::name::{Namespace, ResolveResult};
use quick_xml::{NsReader, Reader, Writer};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

const CORE: &str = "http://schemas.openxmlformats.org/package/2006/metadata/core-properties";
const DC: &str = "http://purl.org/dc/elements/1.1/";
const TERMS: &str = "http://purl.org/dc/terms/";
const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";

/// Sets the deck's slide size, in points.
pub fn resize(deck: &Path, size: [f64; 2]) -> Result<(), String> {
    rewrite(deck, "ppt/presentation.xml", |xml| {
        let mut reader = Reader::from_str(xml);
        let mut writer = Writer::new(Vec::new());
        loop {
            let event = match reader.read_event().map_err(|error| error.to_string())? {
                Event::Eof => break,
                Event::Empty(tag) if tag.local_name().as_ref() == "sldSz" => Event::Empty(sized(&tag, size)?),
                Event::Start(tag) if tag.local_name().as_ref() == "sldSz" => Event::Start(sized(&tag, size)?),
                event => event.into_owned(),
            };
            writer.write_event(event).map_err(|error| error.to_string())?;
        }
        Ok(writer.into_inner())
    })
}

fn sized(tag: &BytesStart, size: [f64; 2]) -> Result<BytesStart<'static>, String> {
    let mut resized = tag.to_owned();
    resized.clear_attributes();
    for (name, side) in [("cx", size[0]), ("cy", size[1])] {
        resized.push_attribute((name, ((side * 12700.0).round_ties_even() as i64).to_string().as_str()));
    }
    for attribute in tag.attributes() {
        let attribute = attribute.map_err(|error| error.to_string())?;
        // A type names a standard size, which this one may not be.
        if !matches!(attribute.key.as_ref(), "cx" | "cy" | "type") {
            resized.push_attribute(attribute);
        }
    }
    Ok(resized)
}

/// Titles the deck as the presentation and dates it now, keeping when an earlier export created it, with no author,
/// since the deck is the customer's.
pub fn describe(deck: &Path, title: &str) -> Result<(), String> {
    rewrite(deck, "docProps/core.xml", |xml| described(xml, title))
}

fn described(xml: &str, title: &str) -> Result<Vec<u8>, String> {
    let now = Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let mut created: Option<String> = None;
    let mut reader = NsReader::from_str(xml);
    reader.config_mut().expand_empty_elements = true;
    let mut writer = Writer::new(Vec::new());
    let mut depth = 0;
    let mut dropping = false;
    let mut in_created = false;
    let mut declared: Vec<String> = Vec::new();
    loop {
        let (namespace, event) = reader.read_resolved_event().map_err(|error| error.to_string())?;
        match &event {
            Event::Eof => break,
            Event::Start(tag) => {
                depth += 1;
                if depth == 1 {
                    declared = tag.attributes().flatten().map(|attribute| attribute.key.as_ref().to_string()).collect();
                }
                if depth == 2 {
                    let within = |uri: &str| namespace == ResolveResult::Bound(Namespace(uri));
                    let name = tag.local_name();
                    in_created = within(TERMS) && name.as_ref() == "created";
                    dropping = in_created
                        || within(TERMS) && name.as_ref() == "modified"
                        || within(DC) && matches!(name.as_ref(), "title" | "creator")
                        || within(CORE) && name.as_ref() == "lastModifiedBy";
                }
            }
            Event::Text(text) if in_created => {
                created.get_or_insert_default().push_str(text);
            }
            Event::GeneralRef(reference) if in_created => {
                let character = reference.resolve_char_ref().map_err(|error| error.to_string())?;
                created.get_or_insert_default().extend(character);
            }
            Event::End(_) => {
                depth -= 1;
                if depth == 0 {
                    let created = created.as_deref().unwrap_or(&now);
                    write_property(&mut writer, &declared, "dc:title", title)?;
                    write_property(&mut writer, &declared, "dcterms:created", created)?;
                    write_property(&mut writer, &declared, "dcterms:modified", &now)?;
                } else if depth == 1 && dropping {
                    dropping = false;
                    in_created = false;
                    continue;
                }
            }
            _ => {}
        }
        if !dropping {
            writer.write_event(event).map_err(|error| error.to_string())?;
        }
    }
    Ok(writer.into_inner())
}

fn write_property(
    writer: &mut Writer<Vec<u8>>,
    declared: &[String],
    name: &str,
    value: &str,
) -> Result<(), String> {
    let mut tag = BytesStart::new(name);
    let dated = name.starts_with("dcterms:");
    let needed: &[(&str, &str)] =
        if dated { &[("xmlns:dcterms", TERMS), ("xmlns:xsi", XSI)] } else { &[("xmlns:dc", DC)] };
    for (prefix, uri) in needed {
        if !declared.iter().any(|name| name == prefix) {
            tag.push_attribute((*prefix, *uri));
        }
    }
    if dated {
        tag.push_attribute(("xsi:type", "dcterms:W3CDTF"));
    }
    for event in [Event::Start(tag), Event::Text(BytesText::new(value)), Event::End(BytesEnd::new(name))] {
        writer.write_event(event).map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// Rewrites one entry of the package, leaving the others' bytes and order alone.
fn rewrite(deck: &Path, entry: &str, change: impl Fn(&str) -> Result<Vec<u8>, String>) -> Result<(), String> {
    let failed = |error: &dyn std::fmt::Display| format!("{}: {error}", deck.display());
    let file = File::open(deck).map_err(|error| failed(&error))?;
    let mut package = ZipArchive::new(file).map_err(|error| failed(&error))?;
    let mut written = ZipWriter::new(Cursor::new(Vec::new()));
    let mut found = false;
    for index in 0..package.len() {
        let mut source = package.by_index(index).map_err(|error| failed(&error))?;
        if source.name().ok().as_deref() != Some(entry) {
            written.raw_copy_file(source).map_err(|error| failed(&error))?;
            continue;
        }
        found = true;
        let mut xml = String::new();
        source.read_to_string(&mut xml).map_err(|error| failed(&error))?;
        let changed = change(xml.trim_start_matches('\u{feff}')).map_err(|error| failed(&error))?;
        written.start_file(entry, SimpleFileOptions::default()).map_err(|error| failed(&error))?;
        written.write_all(&changed).map_err(|error| failed(&error))?;
    }
    if !found {
        return Err(failed(&format!("the deck has no {entry}")));
    }
    let bytes = written.finish().map_err(|error| failed(&error))?.into_inner();
    drop(package);
    fs::write(deck, bytes).map_err(|error| failed(&error))
}
