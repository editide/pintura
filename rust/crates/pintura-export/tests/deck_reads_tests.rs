#[path = "../../pintura-edit/tests/common/mod.rs"]
mod common;

use std::cell::Cell;
use std::fs;
use std::path::Path;

use common::DeckFixture;
use pintura_export::node::Object;
use pintura_export::{DeckReads, ToolHost, ToolSession, Tools};
use serde_json::{Value, json};

/// Tools answering `list_slide_layouts` with the masters given, and every read with an empty one.
struct Masters {
    designs: Value,
    opened: Cell<usize>,
}

impl Masters {
    fn new(designs: Value) -> Self {
        Self { designs, opened: Cell::new(0) }
    }
}

impl ToolHost for Masters {
    fn version(&self) -> Result<String, String> {
        Ok("1".to_string())
    }

    fn most_pictures(&self) -> Option<usize> {
        None
    }

    fn open<'a>(&'a self, _: &Path) -> Result<Box<dyn ToolSession + 'a>, String> {
        self.opened.set(self.opened.get() + 1);
        Ok(Box::new(Session(self)))
    }
}

struct Session<'a>(&'a Masters);

impl Tools for Session<'_> {
    fn call(&self, tool: &str, input: Object) -> Result<Value, String> {
        Ok(if tool == "list_slide_layouts" { self.0.designs.clone() } else { json!({ "read": input }) })
    }
}

impl ToolSession for Session<'_> {
    fn attach(&self, _: &Path) -> Result<String, String> {
        Err("unsupported".to_string())
    }

    fn save(&self, _: &Path) -> Result<(), String> {
        Err("unsupported".to_string())
    }
}

fn design(name: &str, slides: &[i32]) -> Value {
    json!({
        "theme_name": name,
        "slides_using": slides.len(),
        "layouts": [{ "id": name.len(), "name": format!("{name} content"), "slides": slides }],
    })
}

#[test]
fn a_master_no_slide_uses_is_left_out() {
    let folder = DeckFixture::new();
    folder.write("deck.pptx", "deck");
    let tools = Masters::new(json!([design("Unused", &[]), design("Used", &[1, 2]), design("Old", &[])]));

    let reads = DeckReads::read_cached(&folder.path_to("deck.pptx"), &tools, &folder.path_to("cache")).unwrap();

    assert_eq!(reads["theme_name"], "Used");
    assert_eq!(reads["slides"].as_array().unwrap().len(), 2);
    assert_eq!(
        reads["findings"],
        json!([
            "the slide master Unused is left out, as no slide uses it",
            "the slide master Old is left out, as no slide uses it"
        ])
    );
}

#[test]
fn a_deck_whose_slides_use_two_masters_is_refused_saying_how_many_use_each() {
    let folder = DeckFixture::new();
    folder.write("deck.pptx", "deck");
    let tools = Masters::new(json!([design("Light", &[1, 3]), design("Dark", &[2]), design("Old", &[])]));

    let error = DeckReads::read_cached(&folder.path_to("deck.pptx"), &tools, &folder.path_to("cache")).unwrap_err();

    assert!(
        error.ends_with(
            "deck.pptx's slides use 2 slide masters (Light holds slides 1, 3; Dark holds slide 2), and the import \
             reads one; move every slide onto one master's layouts in PowerPoint first"
        ),
        "{error}"
    );
}

#[test]
fn a_deck_replaced_under_the_same_time_is_read_again_and_a_broken_cache_entry_is_a_miss() {
    let folder = DeckFixture::new();
    let deck = folder.path_to("deck.pptx");
    let cache = folder.path_to("cache");
    let tools = Masters::new(json!([design("Used", &[1])]));
    folder.write("deck.pptx", "first");
    let stamp = fs::metadata(&deck).unwrap().modified().unwrap();
    DeckReads::read_cached(&deck, &tools, &cache).unwrap();
    DeckReads::read_cached(&deck, &tools, &cache).unwrap();
    assert_eq!(tools.opened.get(), 1);

    folder.write("deck.pptx", "second");
    fs::File::options().write(true).open(&deck).unwrap().set_modified(stamp).unwrap();
    DeckReads::read_cached(&deck, &tools, &cache).unwrap();
    for entry in fs::read_dir(&cache).unwrap() {
        fs::write(entry.unwrap().path(), "{ cut short").unwrap();
    }
    let reads = DeckReads::read_cached(&deck, &tools, &cache).unwrap();

    assert_eq!(tools.opened.get(), 3);
    assert_eq!(reads["theme_name"], "Used");
}
