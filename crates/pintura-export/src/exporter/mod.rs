//! Writes a `.pptx` by replaying the model's JSON, as `--export-json` writes it, as editide's write tools on a copy of a
//! blank deck Pintura carries. What has no home in PowerPoint or in editide's tools is kept as a gap.

mod chart;
mod shapes;
mod svg;
mod text;
mod write;

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use pintura_edit::ExportGaps;
use serde_json::{Value, json};

use crate::manifest::{ExportManifest, ExportedSlide};
use crate::node::{Object, items, same, truthy};
use crate::tools::{Tools, object};
use crate::vocabulary::{DEFAULT_SECTION, Workarounds, autofit_to_tool, to_theme_color_slot};
use shapes::{place, sides};
use text::{paragraph_style, solid, text_component, text_layout};

pub use shapes::{Geometry, arc, contain, line, locks_aspect};
pub use svg::{SvgRequest, picture_fill, svg_sizes};
pub use text::{bullet, color, font, master_styles, text_style};
pub use write::{ExportOptions, ExportReport};

/// What editide bills an export: each slide, layout, and master it writes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ExportBilling {
    pub slides: usize,
    pub layouts: usize,
    pub masters: usize,
}

/// Places a picture, named relative to the presentation and recolored by a fill, where the tools find it, answering the
/// uri they know it by and the file it came from.
pub type Media<'a> = Box<dyn Fn(&str, Option<&str>) -> Result<(String, PathBuf), String> + 'a>;

pub struct Exporter<'a> {
    tools: &'a dyn Tools,
    media: Media<'a>,
    /// The presentation's folder, which picture paths in the model are relative to.
    root: PathBuf,
    deck: Value,
    /// The theme's named number formats, which a chart spells as Excel codes.
    pub formats: Value,
    gaps: RefCell<BTreeSet<String>>,
    notes: RefCell<Workarounds>,
    table_fixes: Vec<(i64, Value)>,
    /// The gaps the theme and layouts raise, kept so a later export that leaves them alone reports them.
    pub design_gaps: Vec<String>,
    /// Whether the deck's theme and layouts are complete, so finished slides can be saved to resume from.
    pub design_ready: bool,
    /// Each slide now in the session, in order; a blank or half-written one has an empty hash, so the next incremental
    /// run deletes it while reusing the rest.
    pub deck_state: Vec<ExportedSlide>,
    /// Each written or reused slide's gaps, by id.
    pub slide_gaps: HashMap<String, Vec<String>>,
    /// How many slides `update` left as an earlier export wrote them.
    pub reused: usize,
    pub billed: ExportBilling,
}

/// A layout's title and placeholders as its slides find them, and whether it shows a page number.
struct Defined<'d> {
    title: &'d Value,
    placeholders: &'d [Value],
    pages: bool,
}

/// What the slides need from the theme and layouts, worked out from the model without calls, so a slide can be written
/// into a deck whose design an earlier export wrote.
struct Design<'d> {
    layouts: &'d [Value],
    defined: HashMap<&'d str, Defined<'d>>,
}

impl<'d> Design<'d> {
    fn new(deck: &'d Value) -> Self {
        let layouts = items(&deck["layouts"]);
        let defined = layouts
            .iter()
            .map(|layout| {
                let title = if truthy(&layout["titleRemoved"]) {
                    &Value::Null
                } else if truthy(&layout["title"]) {
                    &layout["title"]
                } else {
                    &deck["theme"]["title"]
                };
                let placeholders = items(&layout["placeholders"]);
                let pages = drawn_by_layout(layout).into_iter().any(is_page_number);
                (id(layout), Defined { title, placeholders, pages })
            })
            .collect();
        Self { layouts, defined }
    }
}

fn id(node: &Value) -> &str {
    node["id"].as_str().unwrap_or_default()
}

fn runs(item: &Value) -> impl Iterator<Item = &Value> {
    items(&item["paragraphs"]).iter().flat_map(|paragraph| items(&paragraph["runs"]))
}

/// The tools write a slide-number field only into placeholders, so a box holding nothing but `${slide}` becomes one.
fn is_page_number(item: &Value) -> bool {
    item["kind"] == "text" && runs(item).next().is_some() && runs(item).all(|run| run["field"] == "slide")
}

fn shows_section(item: &Value) -> bool {
    runs(item).any(|run| run["field"] == "section")
}

/// A layout's elements but those showing the section, which differs from slide to slide, so each slide draws its own.
fn drawn_by_layout(layout: &Value) -> Vec<&Value> {
    items(&layout["elements"]).iter().filter(|item| !shows_section(item)).collect()
}

fn with_section(item: &Value, slide: &Value) -> Value {
    let mut copy = item.clone();
    for paragraph in copy["paragraphs"].as_array_mut().into_iter().flatten() {
        for run in paragraph["runs"].as_array_mut().into_iter().flatten() {
            if run["field"] == "section" {
                run["text"] = json!(slide["section"].as_str().unwrap_or_default());
            }
        }
    }
    copy
}

fn autofit(properties: &Value) -> Value {
    let fit = properties["fit"].as_str().filter(|fit| !fit.is_empty()).unwrap_or("none");
    json!(autofit_to_tool(fit))
}

fn placeholder(item: &Value, role: &str, base: &Value, prompt: &str) -> Value {
    let properties = &item["properties"];
    let paragraph = &item["paragraphs"][0]["properties"];
    let mut entry = place(sides(&properties["frame"]));
    let run = if role == "slide_number" {
        json!({ "index": 0, "field": "slidenum" })
    } else {
        json!({ "index": 0, "text": prompt })
    };
    entry["role"] = json!(role);
    entry["autofit"] = autofit(properties);
    entry["inheritable_styles"] = json!([{
        "level": 1,
        "text_style": text_style(paragraph, base),
        "paragraph_style": paragraph_style(paragraph, &Value::Null, base),
        "bullet": { "type": "none" },
    }]);
    entry["prompt"] = json!({
        "text_layout": text_layout(properties),
        "paragraph_list": [{ "index": 0, "runs": [run] }],
    });
    entry
}

/// A slide's words for a placeholder the layout defines, moved where the slide puts it when that isn't the layout's
/// frame.
pub fn placeholder_fill(id: &Value, item: &Value, placeholder: &Value) -> Value {
    let base = &placeholder["paragraphs"][0]["properties"];
    let mut fill = json!({ "id": id, "text_component": text_component(item, base) });
    let frame = &item["properties"]["frame"];
    if !frame.is_null() && !same(frame, &placeholder["properties"]["frame"]) {
        let placed = place(sides(frame));
        fill["position"] = placed["position"].clone();
        fill["size"] = placed["size"].clone();
    }
    fill
}

/// Whether a box on the slide sits at `frame`, by its position and, when given, its size.
fn near(position: &Value, size: &Value, frame: &Value) -> bool {
    let close = |own: &Value, side: usize| {
        (own.as_f64().unwrap_or(0.0) - frame[side].as_f64().unwrap_or(0.0)).abs() < 0.5
    };
    close(&position["left"], 0)
        && close(&position["top"], 1)
        && (size.is_null() || items(frame).len() < 4 || close(&size["width"], 2) && close(&size["height"], 3))
}

/// Drops what the model leaves unset, as the tools read a missing key and not a null.
fn clean(node: Value, dropped: &mut bool) -> Value {
    match node {
        Value::Object(entries) => {
            let mut kept = Object::new();
            for (key, value) in entries {
                if value.is_null() {
                    *dropped = true;
                } else {
                    kept.insert(key, clean(value, dropped));
                }
            }
            kept.into()
        }
        Value::Array(entries) => entries.into_iter().map(|entry| clean(entry, dropped)).collect(),
        other => other,
    }
}

/// A slide's edit, drawn in Pintura's order.
enum Order<'o> {
    From(usize),
    Slots(&'o dyn Fn(usize) -> usize),
}

impl<'a> Exporter<'a> {
    pub fn new(tools: &'a dyn Tools, media: Media<'a>, root: &Path) -> Self {
        Self {
            tools,
            media,
            root: root.to_path_buf(),
            deck: Value::Null,
            formats: Value::Null,
            gaps: RefCell::default(),
            notes: RefCell::default(),
            table_fixes: Vec::new(),
            design_gaps: Vec::new(),
            design_ready: false,
            deck_state: Vec::new(),
            slide_gaps: HashMap::new(),
            reused: 0,
            billed: ExportBilling::default(),
        }
    }

    pub fn gaps(&self) -> Vec<String> {
        self.gaps.borrow().iter().cloned().collect()
    }

    /// How the exporter works around editide's tools where the deck still comes out right, for whoever drops each
    /// workaround once the tools no longer need it.
    pub fn workarounds(&self) -> Workarounds {
        self.notes.borrow().clone()
    }

    fn workaround(&self, note: &str) {
        self.notes.borrow_mut().add(note);
    }

    fn add_gaps(&self, gaps: impl IntoIterator<Item = String>) {
        self.gaps.borrow_mut().extend(gaps);
    }

    fn call(&self, tool: &str, input: Value) -> Result<Value, String> {
        let mut dropped = false;
        let input = clean(input, &mut dropped);
        if dropped {
            self.workaround(
                "null keys: editide's tools read a missing key rather than null, so nulls are stripped before each call",
            );
        }
        self.tools.call(tool, object(input))
    }

    fn prepare(&mut self, deck: &Value) {
        self.formats = deck["theme"]["formats"].clone();
        // The whole deck's pictures resolve their fills against its theme alone.
        self.deck = json!({ "theme": { "colors": deck["theme"]["colors"] } });
    }

    /// Elements for one edit, by the key that adds each, in the order Pintura draws them.
    fn elements(&mut self, elements: &[&Value], order: Order, on_slide: bool) -> Result<Object, String> {
        let mut edit = Object::new();
        let mut next = if let Order::From(start) = order { start } else { 0 };
        for (index, item) in elements.iter().enumerate() {
            let properties = &item["properties"];
            let kind = item["kind"].as_str().unwrap_or_default();
            let z = if let Order::Slots(slot) = order { slot(index) } else { next };
            let (key, mut element) = match kind {
                "text" | "shape" if kind == "text" || !items(&item["paragraphs"]).is_empty() => {
                    ("text_elements_to_add", self.text_element(item, on_slide))
                }
                "shape" => {
                    let mut element = self.placed(item);
                    element["shape_style"] = self.shape_style(properties).into();
                    ("shape_elements_to_add", element)
                }
                "line" => ("shape_elements_to_add", line(item)),
                "arc" => ("shape_elements_to_add", arc(item)),
                "picture" => ("picture_elements_to_add", self.picture(item)?),
                "chart" => ("chart_elements_to_add", self.chart(item)),
                "table" => {
                    let (element, fixes) = self.table(item);
                    self.table_fixes.push((z as i64, fixes));
                    ("table_elements_to_add", element)
                }
                _ => {
                    self.add_gaps([format!("{kind} elements aren't exported")]);
                    continue;
                }
            };
            element["position"]["z_index"] = json!(z);
            next = z + 1;
            match edit.entry(key).or_insert_with(|| json!([])) {
                Value::Array(list) => list.push(element),
                _ => unreachable!("every key holds a list"),
            }
        }
        Ok(edit)
    }

    fn text_element(&self, item: &Value, on_slide: bool) -> Value {
        // A text box turns but never flips, unlike a shape holding text.
        let properties = &item["properties"];
        let mut element = if item["kind"] == "shape" {
            self.placed(item)
        } else {
            let mut element = place(sides(&properties["frame"]));
            if truthy(&properties["rotate"]) {
                element["position"]["rotation"] = properties["rotate"].clone();
            }
            element
        };
        element["text_component"] = text_component(item, &Value::Null);
        let style = self.shape_style(properties);
        if !style.is_empty() {
            element["shape_style"] = style.into();
        }
        element["autofit"] = autofit(properties);
        if properties["wrap"] == false {
            element["wrap_text"] = json!(false);
        }
        self.add_gaps(ExportGaps::text_columns(properties["columns"].as_f64().unwrap_or(1.0)));
        if on_slide && !item["role"].is_string() && runs(item).any(|run| run["field"] == "slide") {
            self.add_gaps([ExportGaps::SLIDE_NUMBER_ON_SLIDE.to_string()]);
        }
        element
    }

    /// The tools build each new paragraph by cloning the one before it, runs and all, and refuse `runs_to_delete` in the
    /// same add, so the clones' leftover runs come off in a second edit. Tables are found again by their z-index, the
    /// only thing an add lets the replay choose, and take the row settings an add ignores in the same edit.
    fn fix_up(&mut self, address: &Value, edit: &Value) -> Result<(), String> {
        let depth = |element: &Value| element["position"]["z_index"].as_f64().map_or(-1, |z| z as i64);
        let mut leftovers: Vec<(i64, Value)> = Vec::new();
        for element in items(&edit["text_elements_to_add"]) {
            let mut had = 0;
            let mut deletes = Vec::new();
            for paragraph in items(&element["text_component"]["paragraph_list"]) {
                let count = items(&paragraph["runs"]).len();
                if had > count {
                    let extra: Vec<usize> = (count..had).collect();
                    deletes.push(json!({ "index": paragraph["index"], "runs_to_delete": extra }));
                }
                had = had.max(count);
            }
            if !deletes.is_empty() {
                leftovers.push((depth(element), deletes.into()));
            }
        }
        let tables = std::mem::take(&mut self.table_fixes);
        if leftovers.is_empty() && tables.is_empty() {
            return Ok(());
        }
        if !leftovers.is_empty() {
            self.workaround(
                "new paragraphs clone the previous paragraph's runs, and runs_to_delete in the same add drops the \
                 element, so leftover runs take a second edit",
            );
        }
        let read = self.call("read_slide", address.clone())?;
        let fix_of = |fixes: &[(i64, Value)], element: &Value| {
            fixes.iter().find(|(z, _)| *z == depth(element)).map(|(_, fix)| fix.clone())
        };
        let mut fixes = Object::new();
        let texts: Vec<Value> = items(&read["text_elements"])
            .iter()
            .filter(|element| !element["id"].is_null())
            .filter_map(|element| {
                let paragraphs = fix_of(&leftovers, element)?;
                Some(json!({ "id": element["id"], "text_component": { "paragraph_list": paragraphs } }))
            })
            .collect();
        let grids: Vec<Value> = items(&read["table_elements"])
            .iter()
            .filter_map(|element| {
                let rows = fix_of(&tables, element)?;
                Some(json!({ "id": element["id"], "side_effect_handling": "lazy", "rows": rows }))
            })
            .collect();
        for (key, elements) in [("text_elements", texts), ("table_elements", grids)] {
            if !elements.is_empty() {
                fixes.insert(key.into(), elements.into());
            }
        }
        if !fixes.is_empty() {
            self.edit_slide(address, fixes.into())?;
        }
        Ok(())
    }

    fn edit_slide(&self, address: &Value, slide: Value) -> Result<(), String> {
        let mut input = address.clone();
        input["slide"] = slide;
        self.call("edit_slide", input).map(drop)
    }

    /// Writes the whole deck into the blank one.
    pub fn translate(&mut self, deck: &Value) -> Result<(), String> {
        self.prepare(deck);
        let design = Design::new(deck);
        self.billed.masters = 1;
        self.billed.layouts = design.layouts.len();
        // The blank deck holds one master and the one layout its one slide uses, which go once Pintura's are made.
        let office = self.call("list_slide_layouts", json!({}))?;
        let (Some(blank_theme), [blank_layout]) =
            (office[0]["theme_name"].as_str(), items(&office[0]["layouts"]))
        else {
            return Err(format!("editide read the blank deck as {office}, not one master with one layout"));
        };
        let theme_name = self.write_master(&deck["theme"], blank_theme)?;
        for layout in design.layouts {
            self.write_layout(&deck["theme"], layout, &design.defined[id(layout)])?;
        }
        self.design_gaps = self.gaps();
        self.design_ready = true;

        self.deck_state = vec![ExportedSlide::default()];
        let mut count = 1;
        for slide in items(&deck["slides"]) {
            if self.loaded(slide) {
                count += 1;
                self.write_slide(&design, slide, count, false)?;
            }
        }
        self.call("delete_slides", json!({ "slide_indices": [1] }))?;
        self.deck_state.remove(0);
        self.call("delete_layout", json!({ "layout_name": blank_layout["name"], "theme_name": theme_name }))?;
        self.write_sections(deck, false)
    }

    /// Makes the blank deck's master the theme's, answering the name it goes by from then on.
    fn write_master(&self, theme: &Value, blank_name: &str) -> Result<String, String> {
        let colors: Object = theme["colors"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(name, hex)| (to_theme_color_slot(name).to_string(), hex.clone()))
            .collect();
        self.call(
            "edit_theme",
            json!({
                "theme_name": blank_name,
                "colors": colors,
                "major_font": theme["fonts"]["heading"],
                "minor_font": theme["fonts"]["body"],
            }),
        )?;
        let master = self.call("read_slide", json!({ "theme_name": blank_name, "target": "master" }))?;
        let name = theme["name"].as_str().filter(|name| !name.is_empty()).unwrap_or(blank_name);
        let mut edit = json!({
            "name": name,
            "background": { "color": solid(&theme["background"]) },
            "master_text_styles": master_styles(theme),
        });
        let title = items(&master["text_elements"]).iter().find(|element| element["placeholder"]["role"] == "title");
        if let (Some(title), false) = (title, theme["title"].is_null()) {
            let properties = &theme["title"]["properties"];
            let mut placed = place(sides(&properties["frame"]));
            placed["id"] = title["id"].clone();
            placed["prompt"] = json!({ "text_layout": text_layout(properties) });
            edit["placeholders"] = json!([placed]);
        }
        self.edit_slide(&json!({ "theme_name": blank_name, "target": "master" }), edit)?;
        Ok(name.to_string())
    }

    fn write_layout(&mut self, theme: &Value, layout: &Value, defined: &Defined) -> Result<(), String> {
        let name = &layout["name"];
        self.call("create_layout", json!({ "new_layout_name": name }))?;
        let mut edit = json!({});
        if truthy(&layout["background"]) {
            edit["background"] = json!({ "color": solid(&layout["background"]) });
        }
        let mut adds = Vec::new();
        if !defined.title.is_null() {
            let base = &theme["title"]["paragraphs"][0]["properties"];
            adds.push(placeholder(defined.title, "title", base, "Title"));
        }
        for item in defined.placeholders {
            adds.push(placeholder(item, "body", &theme["text"], id(item)));
        }
        let (pages, drawn): (Vec<&Value>, Vec<&Value>) =
            drawn_by_layout(layout).into_iter().partition(|item| is_page_number(item));
        for item in &pages {
            adds.push(placeholder(item, "slide_number", &Value::Null, ""));
        }
        let start = adds.len();
        if !adds.is_empty() {
            edit["placeholders_to_add"] = adds.into();
        }
        if !pages.is_empty() {
            self.workaround(
                "slide number: editide's tools write a slide-number field only into placeholders, so a ${slide}-only box \
                 becomes a slide_number placeholder",
            );
            edit["header_footer"] = json!({ "slide_number": true });
        }
        for (key, elements) in self.elements(&drawn, Order::From(start), false)? {
            edit[key] = elements;
        }
        let address = json!({ "layout_name": name, "target": "layout" });
        self.edit_slide(&address, edit.clone())?;
        self.fix_up(&address, &edit)
    }

    /// Brings a deck an earlier export wrote, with the same design, up to `deck`: slides whose hash is unchanged stay
    /// and move into place, the rest are written afresh where they go, and what's left over is deleted. `previous` lists
    /// the deck's slides in order, with their hashes and gaps, and `hashes` holds each slide's own, for one to leave as
    /// it was, its earlier one.
    pub fn update(
        &mut self,
        deck: &Value,
        previous: &[ExportedSlide],
        design_gaps: &[String],
        hashes: &HashMap<String, String>,
    ) -> Result<(), String> {
        self.prepare(deck);
        let design = Design::new(deck);
        self.add_gaps(design_gaps.iter().cloned());
        self.design_gaps = self.gaps();
        self.design_ready = true;
        self.deck_state = previous.to_vec();
        let slides: Vec<&Value> = items(&deck["slides"]).iter().filter(|slide| self.loaded(slide)).collect();
        // The deck's slides as they stand, by id, with a `None` for one that changed or went.
        let mut current: Vec<Option<&str>> = previous
            .iter()
            .map(|slide| (hashes.get(&slide.id) == Some(&slide.hash)).then_some(slide.id.as_str()))
            .collect();
        // Stale slides go first, unless every one is, since a deck needs a slide; then they go last, from the end.
        if current.contains(&None) && current.iter().any(Option::is_some) {
            let stale: Vec<usize> = (0..current.len()).filter(|index| current[*index].is_none()).collect();
            let indices: Vec<usize> = stale.iter().map(|index| index + 1).collect();
            self.call("delete_slides", json!({ "slide_indices": indices }))?;
            for index in stale.into_iter().rev() {
                current.remove(index);
                self.deck_state.remove(index);
            }
        }
        for (position, slide) in slides.iter().enumerate() {
            let id = id(slide);
            let Some(at) = current.iter().position(|own| *own == Some(id)) else {
                current.insert(position, Some(id));
                self.write_slide(&design, slide, position + 1, position + 1 < current.len())?;
                continue;
            };
            self.reused += 1;
            if let Some(earlier) = previous.iter().find(|slide| slide.id == id) {
                self.slide_gaps.insert(id.to_string(), earlier.gaps.clone());
                self.add_gaps(earlier.gaps.iter().cloned());
            }
            if at != position {
                self.call("move_slide", json!({ "from_index": at + 1, "to_index": position + 1 }))?;
                let own = current.remove(at);
                current.insert(position, own);
                let moved = self.deck_state.remove(at);
                self.deck_state.insert(position, moved);
            }
        }
        if current.len() > slides.len() {
            let left_over: Vec<usize> = (slides.len() + 1..=current.len()).collect();
            self.call("delete_slides", json!({ "slide_indices": left_over }))?;
            self.deck_state.truncate(slides.len());
        }
        if previous.iter().any(|slide| slide.id.is_empty()) {
            self.delete_blank_layouts(&design)?;
        }
        self.write_sections(deck, true)
    }

    /// Drops the blank deck's own layout, which a first export that stopped partway leaves while its slide is there.
    fn delete_blank_layouts(&self, design: &Design) -> Result<(), String> {
        let designs = self.call("list_slide_layouts", json!({}))?;
        for layout in items(&designs[0]["layouts"]) {
            if layout["name"].is_string() && !design.layouts.iter().any(|own| own["name"] == layout["name"]) {
                self.call(
                    "delete_layout",
                    json!({ "layout_name": layout["name"], "theme_name": designs[0]["theme_name"] }),
                )?;
            }
        }
        Ok(())
    }

    /// Gives the deck the presentation's sections, naming the slides before the first one as PowerPoint does, or with
    /// `clear`, removes any an earlier export wrote from a presentation that has none.
    fn write_sections(&self, deck: &Value, clear: bool) -> Result<(), String> {
        let names: Vec<Option<&str>> = items(&deck["slides"])
            .iter()
            .filter(|slide| !slide["error"].is_string())
            .map(|slide| slide["section"].as_str())
            .collect();
        let named = names.iter().any(Option::is_some);
        if !named && !clear {
            return Ok(());
        }
        let sections: Vec<Value> = (0..names.len())
            .filter(|index| named && (*index == 0 || names[*index] != names[index - 1]))
            .map(|index| json!({ "name": names[index].unwrap_or(DEFAULT_SECTION), "first_slide": index + 1 }))
            .collect();
        self.call("edit_sections", json!({ "sections": sections })).map(drop)
    }

    /// Whether a slide loaded, keeping why not as a gap when it didn't.
    fn loaded(&self, slide: &Value) -> bool {
        let error = slide["error"].as_str();
        self.add_gaps(error.map(|error| format!("slide {} failed to load: {error}", id(slide))));
        error.is_none()
    }

    /// Adds `slide` at `index`, inserting it before the slide there when `insert`, and fills it, keeping the gaps it
    /// raises as its own.
    fn write_slide(&mut self, design: &Design, slide: &Value, index: usize, insert: bool) -> Result<(), String> {
        self.billed.slides += 1;
        let deck_gaps = self.gaps.take();
        let written = self.fill_slide(design, slide, index, insert);
        self.gaps.borrow_mut().extend(deck_gaps);
        written
    }

    fn fill_slide(&mut self, design: &Design, slide: &Value, index: usize, insert: bool) -> Result<(), String> {
        let slide_id = id(slide);
        let layout = design
            .layouts
            .iter()
            .find(|layout| layout["id"] == slide["layout"])
            .ok_or_else(|| format!("slide {slide_id} uses a layout the model lacks"))?;
        let defined = &design.defined[id(layout)];
        let mut add = json!({ "layout_name": layout["name"] });
        if insert {
            add["slide_index"] = json!(index);
        }
        self.call("add_slide", add)?;
        let slot = (index - 1).min(self.deck_state.len());
        self.deck_state.insert(slot, ExportedSlide::default());
        let read = self.call("read_slide", json!({ "slide_index": index }))?;
        let holders: Vec<&Value> =
            items(&read["text_elements"]).iter().filter(|element| truthy(&element["is_placeholder"])).collect();

        let mut edit = json!({});
        if truthy(&slide["background"]) {
            edit["background"] = json!({ "color": solid(&slide["background"]) });
        }
        let mut fills: Vec<Value> = Vec::new();
        let mut used: HashSet<String> = HashSet::new();
        let mut own: Vec<&Value> = Vec::new();
        // The fills drawn over some of the slide's elements, with how many, which the edit moves up among them.
        let mut raised: Vec<(usize, usize)> = Vec::new();
        for item in items(&slide["items"]) {
            let role = item["role"].as_str().unwrap_or_default();
            if role.is_empty() {
                own.push(item);
                continue;
            }
            let is_title = role == "title";
            let placeholder = if is_title {
                defined.title
            } else {
                defined.placeholders.iter().find(|own| own["id"] == item["id"]).unwrap_or(&Value::Null)
            };
            let frame = &placeholder["properties"]["frame"];
            let find = |matches: &dyn Fn(&Value) -> bool| {
                holders.iter().find(|holder| !used.contains(&holder["id"].to_string()) && matches(holder)).copied()
            };
            let target = if is_title {
                find(&|holder| holder["placeholder"]["role"] == "title")
            } else {
                find(&|holder| near(&holder["position"], &holder["size"], frame))
                    .or_else(|| find(&|holder| near(&holder["position"], &Value::Null, frame)))
            };
            let Some(target) = target else {
                self.add_gaps([format!("slide {slide_id}: no placeholder on the slide for {}", id(item))]);
                continue;
            };
            used.insert(target["id"].to_string());
            if !own.is_empty() {
                raised.push((fills.len(), own.len()));
            }
            fills.push(placeholder_fill(&target["id"], item, placeholder));
        }

        let hidden: Vec<&str> = items(&slide["hide"]).iter().filter_map(Value::as_str).collect();
        let is_hidden = |item: &Value| hidden.contains(&id(item));
        let drawn = drawn_by_layout(layout);
        if defined.pages {
            let page_hidden = drawn.iter().any(|item| is_page_number(item) && is_hidden(item));
            edit["header_footer"] = json!({ "slide_number": !page_hidden });
        }
        for hidden in &hidden {
            if drawn.iter().any(|item| id(item) == *hidden && !is_page_number(item)) {
                self.add_gaps([ExportGaps::hidden_layout_element(slide_id, hidden)]);
            }
        }
        let unused: Vec<&Value> = holders
            .iter()
            .filter(|holder| {
                !used.contains(&holder["id"].to_string()) && holder["placeholder"]["role"] != "slide_number"
            })
            .map(|holder| &holder["id"])
            .collect();
        if !unused.is_empty() {
            edit["elements_to_delete"] = json!(unused);
        }

        let sections: Vec<Value> = items(&layout["elements"])
            .iter()
            .filter(|item| shows_section(item) && !is_hidden(item))
            .map(|item| with_section(item, slide))
            .collect();
        let settled = used.len() - raised.len();
        let start = settled + sections.len();
        for (at, (fill, over)) in raised.iter().enumerate() {
            fills[*fill]["position"]["z_index"] = json!(start + over + at);
        }
        if !fills.is_empty() {
            edit["text_elements"] = fills.into();
        }
        let slots = |index: usize| match index.checked_sub(sections.len()) {
            None => settled + index,
            Some(element) => start + element + raised.iter().filter(|(_, over)| *over <= element).count(),
        };
        let drawn: Vec<&Value> = sections.iter().chain(own).collect();
        for (key, elements) in self.elements(&drawn, Order::Slots(&slots), true)? {
            edit[key] = elements;
        }
        let address = json!({ "slide_index": index });
        self.edit_slide(&address, edit.clone())?;
        self.fix_up(&address, &edit)?;
        let gaps = self.gaps();
        self.slide_gaps.insert(slide_id.to_string(), gaps.clone());
        let hash = ExportManifest::slide_hash(slide, &self.root);
        self.deck_state[slot] = ExportedSlide { id: slide_id.to_string(), hash, gaps };
        Ok(())
    }
}
