#![allow(dead_code)]

#[path = "../../../pintura-edit/tests/common/mod.rs"]
mod fixture;

use std::cell::RefCell;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;

use indexmap::IndexMap;
use pintura_export::node::Object;
use pintura_export::{ExportOptions, SvgRequest, ToolHost, ToolSession, Tools};
use serde_json::{Value, json};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

pub use fixture::*;

type Saving = Box<dyn Fn(&Path) -> Result<(), String>>;
type Calling = Box<dyn Fn(&str) -> Result<(), String>>;

/// editide's tools answering every call blandly, as a deck with Office's one layout and one slide, and saving the deck
/// each session was opened on as it came.
pub struct BlandTools {
    /// Each call and its input, in the order the calls came, a picture's as `attach`.
    pub log: RefCell<Vec<(String, Value)>>,
    /// Runs before each save writes, such as to fail it.
    pub saving: Saving,
    /// Runs on each tool call before answering, such as to fail partway through an export.
    pub calling: Calling,
    /// What `read_slide` answers; a slide holding nothing when `None`.
    pub slide_read: Option<Value>,
    pub layouts: Value,
    pub most_pictures: Option<usize>,
    /// The pictures each session attached, a list a session, in the order they were opened.
    pub attached: RefCell<Vec<Vec<String>>>,
}

impl Default for BlandTools {
    fn default() -> Self {
        Self {
            log: RefCell::default(),
            saving: Box::new(|_| Ok(())),
            calling: Box::new(|_| Ok(())),
            slide_read: None,
            layouts: json!([{ "theme_name": "Office Theme", "layouts": [{ "name": "Title Slide", "slides": [1] }] }]),
            most_pictures: Some(25),
            attached: RefCell::default(),
        }
    }
}

impl BlandTools {
    pub fn calls(&self) -> Vec<String> {
        self.log.borrow().iter().map(|(tool, _)| tool.clone()).collect()
    }

    pub fn count(&self, tool: &str) -> usize {
        self.log.borrow().iter().filter(|(called, _)| called == tool).count()
    }

    pub fn inputs(&self, tool: &str) -> Vec<Value> {
        self.log.borrow().iter().filter(|(called, _)| called == tool).map(|(_, input)| input.clone()).collect()
    }
}

impl ToolHost for BlandTools {
    fn version(&self) -> Result<String, String> {
        Ok("bland".to_string())
    }

    fn most_pictures(&self) -> Option<usize> {
        self.most_pictures
    }

    fn open<'a>(&'a self, deck: &Path) -> Result<Box<dyn ToolSession + 'a>, String> {
        self.attached.borrow_mut().push(Vec::new());
        Ok(Box::new(Session { tools: self, deck: fs::read(deck).map_err(|error| error.to_string())? }))
    }
}

struct Session<'a> {
    tools: &'a BlandTools,
    deck: Vec<u8>,
}

impl Tools for Session<'_> {
    fn call(&self, tool: &str, input: Object) -> Result<Value, String> {
        self.tools.log.borrow_mut().push((tool.to_string(), input.into()));
        (self.tools.calling)(tool)?;
        Ok(match tool {
            "list_slide_layouts" => self.tools.layouts.clone(),
            "read_slide" => self.tools.slide_read.clone().unwrap_or_else(|| json!({ "text_elements": [] })),
            _ => json!("ok"),
        })
    }
}

impl ToolSession for Session<'_> {
    fn attach(&self, picture: &Path) -> Result<String, String> {
        let name = picture.file_name().unwrap().to_string_lossy().into_owned();
        self.tools.log.borrow_mut().push(("attach".to_string(), json!(name)));
        self.tools.attached.borrow_mut().last_mut().unwrap().push(name.clone());
        Ok(name)
    }

    fn save(&self, output: &Path) -> Result<(), String> {
        (self.tools.saving)(output)?;
        fs::write(output, &self.deck).map_err(|error| error.to_string())
    }
}

fn no_browser(_: &[SvgRequest]) -> Result<Vec<Vec<u8>>, String> {
    Err("no browser in a unit test".to_string())
}

pub fn options() -> ExportOptions<'static> {
    ExportOptions { progress: None, fresh: false, only: None, rasterize: &no_browser }
}

/// A package's entries by name.
pub fn entries(package: &Path) -> IndexMap<String, Vec<u8>> {
    let mut archive = ZipArchive::new(File::open(package).unwrap()).unwrap();
    (0..archive.len())
        .map(|index| {
            let mut entry = archive.by_index(index).unwrap();
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).unwrap();
            (entry.name().unwrap().into_owned(), bytes)
        })
        .collect()
}

pub fn write_package(package: &Path, entry: &str, content: &str) {
    let mut writer = ZipWriter::new(File::create(package).unwrap());
    writer.start_file(entry, SimpleFileOptions::default()).unwrap();
    writer.write_all(content.as_bytes()).unwrap();
    writer.finish().unwrap();
}
