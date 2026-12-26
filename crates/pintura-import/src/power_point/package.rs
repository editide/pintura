//! The `.pptx` itself, for what the tools' reads leave out: element names, line breaks, pictures, and sections.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use indexmap::{IndexMap, IndexSet};
use pintura_export::Workarounds;
use pintura_export::tools::hex;
use pintura_export::vocabulary::DEFAULT_SECTION;
use pintura_model::files::decode_utf8_text;
use quick_xml::XmlVersion;
use quick_xml::events::{BytesStart, Event};
use quick_xml::name::{Namespace, ResolveResult};
use quick_xml::reader::NsReader;
use sha2::{Digest, Sha256};
use zip::ZipArchive;

use super::{Indices, Part};
use crate::json::split_name;

const P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const P14: &str = "http://schemas.microsoft.com/office/powerpoint/2010/main";
const RELS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const PRESENTATION: &str = "ppt/presentation.xml";

/// How many runs a paragraph has, and which of them follow a line break.
#[derive(Debug, Clone, Default)]
pub struct Break {
    pub runs: usize,
    pub after: Indices,
}

type Relationships = IndexMap<String, String>;

pub struct Package {
    zip: RefCell<ZipArchive<File>>,
    media: PathBuf,
    pub workarounds: Workarounds,
    /// The files written to the media folder, and each by its content's hash.
    written: IndexSet<String>,
    copied: HashMap<String, String>,
    documents: RefCell<HashMap<String, Option<Rc<Document>>>>,
    slides: Vec<String>,
    layouts: HashMap<String, String>,
    master: Option<String>,
    failure: RefCell<Option<String>>,
}

impl Package {
    pub fn open(deck: &Path, media: &Path) -> Result<Self, String> {
        let failed = |error: &dyn std::fmt::Display| format!("{}: {error}", deck.display());
        let file = File::open(deck).map_err(|error| failed(&error))?;
        let zip = ZipArchive::new(file).map_err(|error| failed(&error))?;
        fs::create_dir_all(media).map_err(|error| format!("{}: {error}", media.display()))?;
        let mut package = Self {
            zip: RefCell::new(zip),
            media: media.to_path_buf(),
            workarounds: Workarounds::default(),
            written: IndexSet::new(),
            copied: HashMap::new(),
            documents: RefCell::new(HashMap::new()),
            slides: Vec::new(),
            layouts: HashMap::new(),
            master: None,
            failure: RefCell::new(None),
        };
        package.slides = package.slide_parts();
        package.layouts = package.layout_parts();
        package.master = package.master_part();
        Ok(package)
    }

    /// The first part that couldn't be read, which the reads taken from it leave as missing.
    pub fn failure(&self) -> Option<String> {
        self.failure.borrow().clone()
    }

    fn bytes(&self, part: &str) -> Option<Vec<u8>> {
        let mut zip = self.zip.borrow_mut();
        let index = zip.index_for_name(part)?;
        let mut bytes = Vec::new();
        let read =
            zip.by_index(index).map_err(std::io::Error::from).and_then(|mut entry| entry.read_to_end(&mut bytes));
        match read {
            Ok(_) => Some(bytes),
            Err(error) => self.fail(part, &error),
        }
    }

    fn fail<T>(&self, part: &str, error: &dyn std::fmt::Display) -> Option<T> {
        self.failure.borrow_mut().get_or_insert_with(|| format!("{part}: {error}"));
        None
    }

    fn xml(&self, part: &str) -> Option<Rc<Document>> {
        if let Some(known) = self.documents.borrow().get(part) {
            return known.clone();
        }
        let document = self.bytes(part).and_then(|bytes| {
            let parsed =
                decode_utf8_text(&bytes).map_err(|error| error.to_string()).and_then(|xml| Document::parse(&xml));
            parsed.map(Rc::new).map_or_else(|error| self.fail(part, &error), Some)
        });
        self.documents.borrow_mut().insert(part.to_string(), document.clone());
        document
    }

    /// The name PowerPoint shows in its selection pane for the element with `id`.
    pub fn name(&mut self, part: &Part, id: Option<i64>) -> Option<String> {
        id?;
        let document = self.xml(self.part(part)?)?;
        let named = document.all().find(|own| document.is(*own, None, "cNvPr") && document.id(*own) == id)?;
        let name = document.attribute(named, None, "name")?.to_string();
        self.workarounds.add(
            "element names: read tools omit selection-pane names (cNvPr/@name), so they are read from the .pptx package",
        );
        Some(name)
    }

    /// For each paragraph of the element with `id`, its runs and line breaks, or none when it has no break.
    pub fn breaks(&mut self, part: &Part, id: Option<i64>) -> Vec<Break> {
        let found = self.part(part).and_then(|part| self.xml(part)).and_then(|document| {
            let named = document.all().find(|own| document.is(*own, Some(P), "cNvPr") && document.id(*own) == id)?;
            let shape = document.parent(document.parent(named)?)?;
            let body = document.child(shape, P, "txBody")?;
            document.descendants(body).any(|own| document.is(own, Some(A), "br")).then_some((document, body))
        });
        let Some((document, body)) = found.filter(|_| id.is_some()) else {
            return Vec::new();
        };
        self.workarounds
            .add("line breaks: read tools omit <a:br> line breaks, so they are read from the .pptx package");
        document
            .children(body)
            .filter(|own| document.is(*own, Some(A), "p"))
            .map(|paragraph| {
                let mut found = Break::default();
                for child in document.children(paragraph) {
                    if document.is(child, Some(A), "br") {
                        found.after.insert(found.runs);
                    } else if document.is(child, Some(A), "r") || document.is(child, Some(A), "fld") {
                        found.runs += 1;
                    }
                }
                found
            })
            .collect()
    }

    /// Each relationship of a part, by id, as a path in the package.
    fn relationships(&self, part: &str) -> Relationships {
        let (folder, name) = part.rsplit_once('/').unwrap_or(("", part));
        let Some(document) = self.xml(&format!("{folder}/_rels/{name}.rels")) else {
            return Relationships::new();
        };
        document
            .children(0)
            .filter(|own| document.is(*own, Some(RELS), "Relationship"))
            .filter(|own| document.attribute(*own, None, "TargetMode") != Some("External"))
            .filter_map(|own| {
                let target = document.attribute(own, None, "Target")?;
                Some((document.attribute(own, None, "Id")?.to_string(), resolve(folder, target)))
            })
            .collect()
    }

    fn slide_parts(&self) -> Vec<String> {
        let relationships = self.relationships(PRESENTATION);
        let Some(document) = self.xml(PRESENTATION) else {
            return Vec::new();
        };
        document
            .slide_ids()
            .into_iter()
            .map(|slide| {
                let id = document.attribute(slide, Some(R), "id").unwrap_or_default();
                relationships.get(id).cloned().unwrap_or_default()
            })
            .collect()
    }

    fn layout_parts(&self) -> HashMap<String, String> {
        let parts: Vec<String> = self
            .zip
            .borrow()
            .file_names()
            .flatten()
            .filter(|part| part.starts_with("ppt/slideLayouts/") && part.ends_with(".xml") && !part.contains("/_rels/"))
            .map(|part| part.into_owned())
            .collect();
        let mut layouts = HashMap::new();
        for part in parts {
            if let Some(document) = self.xml(&part)
                && let Some(slide) = document.child(0, P, "cSld")
                && let Some(name) = document.attribute(slide, None, "name")
            {
                layouts.entry(name.to_string()).or_insert(part);
            }
        }
        layouts
    }

    /// The master the first slide's layout belongs to, which is the one the reads come from, or without slides the
    /// first.
    fn master_part(&self) -> Option<String> {
        let under =
            |part: &str, folder: &str| self.relationships(part).into_values().find(|target| target.starts_with(folder));
        let layout = self.slides.first().and_then(|slide| under(slide, "ppt/slideLayouts/"));
        under(layout.as_deref().unwrap_or(PRESENTATION), "ppt/slideMasters/")
    }

    fn part(&self, part: &Part) -> Option<&str> {
        match part {
            Part::Master => self.master.as_deref(),
            Part::Slide(number) => self.slides.get(number.checked_sub(1)?).map(String::as_str),
            Part::Layout(name) => self.layouts.get(name).map(String::as_str),
        }
    }

    /// Copies the image of the picture with `id` into the media folder, the SVG where there is one, returning its file
    /// name there, named `stem` when given. An image several pictures show is copied once.
    pub fn picture(&mut self, part: &Part, id: Option<i64>, stem: Option<&str>) -> Option<String> {
        id?;
        let part = self.part(part)?.to_string();
        let document = self.xml(&part)?;
        let picture = document.all().find(|own| {
            let named = || document.child(document.child(*own, P, "nvPicPr")?, P, "cNvPr");
            document.is(*own, Some(P), "pic") && named().is_some_and(|named| document.id(named) == id)
        })?;
        let blip = document.descendants(picture).find(|own| document.is(*own, Some(A), "blip"))?;
        let svg = document.descendants(blip).find(|own| document.is(*own, None, "svgBlip"));
        let embed = svg
            .and_then(|svg| document.attribute(svg, Some(R), "embed"))
            .or_else(|| document.attribute(blip, Some(R), "embed"))?;
        let image = self.relationships(&part).get(embed)?.clone();
        let bytes = self.bytes(&image)?;
        self.workarounds.add(
            "pictures: read tools omit picture bytes and SVG blips, so images are extracted from the .pptx package",
        );
        let hash = hex(&Sha256::digest(&bytes));
        if let Some(known) = self.copied.get(&hash) {
            return Some(known.clone());
        }
        let (name, extension) = split_name(&image);
        let name = stem.unwrap_or(name);
        let mut file = format!("{name}{extension}");
        let mut suffix = 2;
        while !self.written.insert(file.clone()) {
            file = format!("{name}-{suffix}{extension}");
            suffix += 1;
        }
        if let Err(error) = fs::write(self.media.join(&file), bytes) {
            return self.fail(&image, &error);
        }
        self.copied.insert(hash, file.clone());
        Some(file)
    }

    /// Each slide's section, by slide number, from PowerPoint's section list, leaving out the slides of a first section
    /// PowerPoint named by default, as those come before a presentation's first.
    pub fn sections(&mut self) -> HashMap<usize, String> {
        let mut sections = HashMap::new();
        let Some(document) = self.xml(PRESENTATION) else {
            return sections;
        };
        let id = |slide: usize| document.attribute(slide, None, "id");
        let ids: Vec<Option<&str>> = document.slide_ids().into_iter().map(id).collect();
        let listed = document.all().filter(|own| document.is(*own, Some(P14), "section"));
        for (order, section) in listed.enumerate() {
            let name = document.attribute(section, None, "name").unwrap_or_default();
            if order == 0 && name == DEFAULT_SECTION {
                continue;
            }
            for slide in document.descendants(section).filter(|own| document.is(*own, Some(P14), "sldId")) {
                if let Some(index) = ids.iter().position(|other| *other == id(slide)) {
                    sections.insert(index + 1, name.to_string());
                }
            }
        }
        if !sections.is_empty() {
            self.workarounds.add(
                "sections: read tools omit presentation sections (p14:sectionLst), so they are read from the .pptx \
                 package",
            );
        }
        sections
    }
}

fn resolve(folder: &str, target: &str) -> String {
    if let Some(absolute) = target.strip_prefix('/') {
        return absolute.to_string();
    }
    let mut parts: Vec<&str> = folder.split('/').filter(|part| !part.is_empty()).collect();
    for piece in target.split('/') {
        match piece {
            ".." => {
                parts.pop();
            }
            "." => {}
            _ => parts.push(piece),
        }
    }
    parts.join("/")
}

/// An XML document's elements in document order, the root first, each named by its index.
struct Document {
    elements: Vec<Element>,
}

struct Element {
    parent: Option<usize>,
    /// One past the last of its descendants, which follow it.
    end: usize,
    namespace: Option<String>,
    name: String,
    attributes: Vec<(Option<String>, String, String)>,
}

impl Document {
    fn parse(xml: &str) -> Result<Self, String> {
        let mut reader = NsReader::from_str(xml);
        let mut elements: Vec<Element> = Vec::new();
        let mut open: Vec<usize> = Vec::new();
        loop {
            match reader.read_event().map_err(|error| error.to_string())? {
                Event::Start(start) => {
                    elements.push(Element::read(&reader, &start, open.last().copied())?);
                    open.push(elements.len() - 1);
                }
                Event::Empty(start) => {
                    let mut element = Element::read(&reader, &start, open.last().copied())?;
                    element.end = elements.len() + 1;
                    elements.push(element);
                }
                Event::End(_) => {
                    if let Some(index) = open.pop() {
                        elements[index].end = elements.len();
                    }
                }
                Event::Eof if elements.is_empty() || !open.is_empty() => {
                    return Err("the XML ends before its root element does".to_string());
                }
                Event::Eof => return Ok(Self { elements }),
                _ => {}
            }
        }
    }

    fn all(&self) -> std::ops::Range<usize> {
        0..self.elements.len()
    }

    fn descendants(&self, element: usize) -> std::ops::Range<usize> {
        element + 1..self.elements[element].end
    }

    fn children(&self, element: usize) -> impl Iterator<Item = usize> {
        self.descendants(element).filter(move |own| self.elements[*own].parent == Some(element))
    }

    fn child(&self, element: usize, namespace: &str, name: &str) -> Option<usize> {
        self.children(element).find(|own| self.is(*own, Some(namespace), name))
    }

    fn parent(&self, element: usize) -> Option<usize> {
        self.elements[element].parent
    }

    /// Whether an element has this name, in any namespace when none is given.
    fn is(&self, element: usize, namespace: Option<&str>, name: &str) -> bool {
        let own = &self.elements[element];
        own.name == name && (namespace.is_none() || own.namespace.as_deref() == namespace)
    }

    fn attribute(&self, element: usize, namespace: Option<&str>, name: &str) -> Option<&str> {
        let attributes = &self.elements[element].attributes;
        let found = attributes.iter().find(|(space, own, _)| own == name && space.as_deref() == namespace);
        found.map(|(_, _, value)| value.as_str())
    }

    fn id(&self, element: usize) -> Option<i64> {
        self.attribute(element, None, "id")?.trim().parse().ok()
    }

    /// A presentation's `sldId`s, in the order it shows them.
    fn slide_ids(&self) -> Vec<usize> {
        let list = self.child(0, P, "sldIdLst");
        list.into_iter().flat_map(|list| self.children(list)).filter(|own| self.is(*own, Some(P), "sldId")).collect()
    }
}

impl Element {
    fn read(reader: &NsReader<&[u8]>, start: &BytesStart, parent: Option<usize>) -> Result<Self, String> {
        let (namespace, name) = reader.resolver().resolve_element(start.name());
        let mut attributes = Vec::new();
        for attribute in start.attributes() {
            let attribute = attribute.map_err(|error| error.to_string())?;
            let (space, key) = reader.resolver().resolve_attribute(attribute.key);
            let value = attribute.normalized_value(XmlVersion::Implicit1_0).map_err(|error| error.to_string())?;
            attributes.push((bound(space), key.as_ref().to_string(), value.into_owned()));
        }
        Ok(Self { parent, end: 0, namespace: bound(namespace), name: name.as_ref().to_string(), attributes })
    }
}

fn bound(namespace: ResolveResult) -> Option<String> {
    match namespace {
        ResolveResult::Bound(Namespace(name)) => Some(name.to_string()),
        _ => None,
    }
}
