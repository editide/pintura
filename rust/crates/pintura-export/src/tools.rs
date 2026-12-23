use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use pintura_model::Temporary;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::editide::EditideTools;
use crate::node::{Object, items};

/// editide's tools on one deck, as the exporter and the import call them.
pub trait Tools {
    fn call(&self, tool: &str, input: Object) -> Result<Value, String>;
}

/// A deck open in editide's tools.
pub trait ToolSession: Tools {
    /// Puts a picture where the deck's tools find it, answering the uri a picture element names it by.
    fn attach(&self, picture: &Path) -> Result<String, String>;

    /// Writes the deck, as the tools left it, to `output`.
    fn save(&self, output: &Path) -> Result<(), String>;
}

/// Where editide's tools run.
pub trait ToolHost {
    /// Names the tools' build, so reads cached under it go stale when it changes.
    fn version(&self) -> Result<String, String>;

    /// How many different pictures one export may attach, or `None` for any number.
    fn most_pictures(&self) -> Option<usize>;

    /// Opens a copy of `deck`, leaving the file itself alone.
    fn open<'a>(&'a self, deck: &Path) -> Result<Box<dyn ToolSession + 'a>, String>;
}

pub struct ToolHosts;

impl ToolHosts {
    pub const PRODUCTION: &str = "https://cloud.editide.com";

    /// editide's API at `EDITIDE_URL`, or at editide's own when unset.
    pub fn default_host() -> Result<Box<dyn ToolHost>, String> {
        Ok(Box::new(EditideTools::connect(&Self::url())?))
    }

    pub fn url() -> String {
        std::env::var("EDITIDE_URL").ok().filter(|url| !url.is_empty()).unwrap_or_else(|| Self::PRODUCTION.to_string())
    }
}

/// A deck as the read tools see it: the master its slides use, its layouts, and every slide, each read in full, as
/// `{ theme_name, master, layouts: [{ id, name, slides, read }], slides: [{ index, layout, read }], findings }`.
pub struct DeckReads;

static NEXT_PARTIAL: AtomicU64 = AtomicU64::new(0);

impl DeckReads {
    /// Reads `deck`, or takes the reads cached for this content and this build of the tools.
    pub fn read(deck: &Path, tools: &dyn ToolHost) -> Result<Value, String> {
        Self::read_cached(deck, tools, &Temporary::folder(&["reads"]))
    }

    pub fn read_cached(deck: &Path, tools: &dyn ToolHost, folder: &Path) -> Result<Value, String> {
        let bytes = fs::read(deck).map_err(|error| format!("{}: {error}", deck.display()))?;
        let mut key = Sha256::digest(&bytes).to_vec();
        key.extend_from_slice(tools.version()?.as_bytes());
        let key = hex(&Sha256::digest(&key));
        let cache = folder.join(format!("{}.json", &key[..16]));
        // A write cut short leaves a file that isn't JSON, which reading the deck again replaces.
        if let Some(cached) = fs::read(&cache).ok().and_then(|text| serde_json::from_slice::<Value>(&text).ok())
            && cached.is_object()
        {
            return Ok(cached);
        }
        let reads = Self::read_through_tools(deck, tools)?;
        let partial = folder.join(format!(
            "{}.json.{}-{}",
            &key[..16],
            std::process::id(),
            NEXT_PARTIAL.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(folder)
            .and_then(|()| fs::write(&partial, reads.to_string()))
            .and_then(|()| fs::rename(&partial, &cache))
            .map_err(|error| format!("{}: {error}", cache.display()))?;
        Ok(reads)
    }

    fn read_through_tools(deck: &Path, tools: &dyn ToolHost) -> Result<Value, String> {
        let session = tools.open(deck)?;
        let read = |input: Value| session.call("read_slide", object(input));
        let answer = session.call("list_slide_layouts", Object::new())?;
        let designs = items(&answer);
        let used: Vec<usize> =
            (0..designs.len()).filter(|index| designs[*index]["slides_using"].as_i64().unwrap_or(0) > 0).collect();
        if used.len() > 1 {
            // By the slides each holds, since two masters can share a name.
            let uses: Vec<String> = used.iter().map(|index| Self::uses(&designs[*index])).collect();
            return Err(format!(
                "{}'s slides use {} slide masters ({}), and the import reads one; move every slide onto one master's \
                 layouts in PowerPoint first",
                deck.display(),
                used.len(),
                uses.join("; ")
            ));
        }
        // A template without slides takes its first master.
        let chosen = used.first().copied().unwrap_or(0);
        let design = designs.get(chosen).ok_or_else(|| format!("{} has no slide master", deck.display()))?;
        let findings: Vec<String> = designs
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != chosen)
            .map(|(_, other)| format!("the slide master {} is left out, as no slide uses it", name(other)))
            .collect();
        let mut layouts = Vec::new();
        for summary in items(&design["layouts"]) {
            let mut layout = summary.clone();
            layout["read"] = read(json!({ "layout_id": summary["id"], "mode": "full" }))?;
            layouts.push(layout);
        }
        let mut slides = Vec::new();
        for index in 1..=design["slides_using"].as_i64().unwrap_or(0) {
            let layout = layouts
                .iter()
                .find(|layout| items(&layout["slides"]).iter().any(|number| number.as_i64() == Some(index)))
                .map_or(Value::Null, |layout| layout["id"].clone());
            let slide = read(json!({ "slide_index": index, "mode": "full" }))?;
            slides.push(json!({ "index": index, "layout": layout, "read": slide }));
        }
        let master = read(json!({ "theme_name": name(design), "mode": "full" }))?;
        Ok(json!({
            "theme_name": name(design),
            "master": master,
            "layouts": layouts,
            "slides": slides,
            "findings": findings,
        }))
    }

    fn uses(design: &Value) -> String {
        let mut numbers: Vec<i64> = items(&design["layouts"])
            .iter()
            .flat_map(|layout| items(&layout["slides"]))
            .filter_map(Value::as_i64)
            .collect();
        numbers.sort();
        let plural = if numbers.len() == 1 { "" } else { "s" };
        let numbers: Vec<String> = numbers.iter().map(i64::to_string).collect();
        format!("{} holds slide{plural} {}", name(design), numbers.join(", "))
    }
}

fn name(design: &Value) -> &str {
    design["theme_name"].as_str().unwrap_or_default()
}

/// The entries of a `json!` object literal.
pub fn object(value: Value) -> Object {
    match value {
        Value::Object(entries) => entries,
        other => panic!("expected an object, got {other}"),
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
