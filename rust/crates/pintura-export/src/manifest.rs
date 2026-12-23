use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::node::{Object, dotnet_json};
use crate::tools::hex;

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ExportedSlide {
    pub id: String,
    pub hash: String,
    pub gaps: Vec<String>,
}

/// What an export wrote, kept beside the deck so the next export of it rewrites only what changed: the deck's own hash,
/// so an edit made since is noticed, a hash of the design, and each slide's hash and gaps in deck order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportManifest {
    deck: String,
    pub design: String,
    pub design_gaps: Vec<String>,
    pub slides: Vec<ExportedSlide>,
}

impl ExportManifest {
    /// Bumped when the exporter writes the theme or layouts differently, so a deck exported before is rebuilt. Not the
    /// build version, as rebuilding bills the master and every layout again, which an upgrade shouldn't.
    const DESIGN_MAPPING: &str = "2";

    pub fn new(design: &str, design_gaps: &[String], slides: &[ExportedSlide]) -> Self {
        Self {
            deck: String::new(),
            design: design.to_string(),
            design_gaps: design_gaps.to_vec(),
            slides: slides.to_vec(),
        }
    }

    pub fn path_for(deck: &Path) -> PathBuf {
        suffixed(deck, ".pintura.json")
    }

    /// The manifest of `deck`, or `None` when there is none, or the deck changed since.
    pub fn read(deck: &Path) -> Option<Self> {
        Self::inspect(deck).0
    }

    /// The manifest of `deck`, unless it was saved since the export its manifest describes, such as in PowerPoint, which
    /// the flag tells.
    pub fn inspect(deck: &Path) -> (Option<Self>, bool) {
        let manifest = fs::read(Self::path_for(deck)).ok().and_then(|text| serde_json::from_slice::<Self>(&text).ok());
        let Some(manifest) = manifest else {
            return (None, false);
        };
        match file_hash(deck) {
            Ok(hash) if manifest.deck == hash => (Some(manifest), false),
            Ok(_) => (None, true),
            Err(_) => (None, false),
        }
    }

    /// Writes the manifest beside `deck`, with its hash.
    pub fn write(mut self, deck: &Path) -> Result<(), String> {
        self.deck = file_hash(deck).map_err(|error| format!("{}: {error}", deck.display()))?;
        let path = Self::path_for(deck);
        let text = serde_json::to_string_pretty(&self).map_err(|error| error.to_string())?;
        fs::write(&path, text).map_err(|error| format!("{}: {error}", path.display()))
    }

    /// Everything in the model but the slides.
    pub fn design_hash(deck: &Value, root: &Path) -> String {
        hash(&without(deck, "slides"), root, Self::DESIGN_MAPPING)
    }

    /// A slide as the model has it, but for its number, which PowerPoint fills in where it lands.
    pub fn slide_hash(slide: &Value, root: &Path) -> String {
        hash(&without(slide, "number"), root, "")
    }
}

pub(crate) fn suffixed(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

fn without(node: &Value, left_out: &str) -> Value {
    let entries: Object = node
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(key, _)| *key != left_out)
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    Value::Object(entries)
}

/// Hashes the JSON with the bytes of each picture it names, since a picture can change under its name.
fn hash(node: &Value, root: &Path, salt: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(salt);
    hash.update(dotnet_json(node));
    let mut names = Vec::new();
    pictures(node, &mut names);
    let mut seen = HashSet::new();
    for picture in names.into_iter().filter(|picture| seen.insert(*picture)) {
        hash.update(picture);
        if let Ok(bytes) = fs::read(root.join(picture)) {
            hash.update(Sha256::digest(bytes));
        }
    }
    hex(&hash.finalize())
}

fn pictures<'a>(node: &'a Value, found: &mut Vec<&'a str>) {
    match node {
        Value::Object(entries) => {
            for (key, value) in entries {
                if let (true, Some(picture)) = (key == "picture", value.as_str()) {
                    found.push(picture);
                }
                pictures(value, found);
            }
        }
        Value::Array(entries) => entries.iter().for_each(|entry| pictures(entry, found)),
        _ => {}
    }
}

fn file_hash(file: &Path) -> std::io::Result<String> {
    Ok(hex(&Sha256::digest(fs::read(file)?)))
}
