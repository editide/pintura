use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use indexmap::IndexMap;
use pintura_model::{ColorMath, Temporary, full_path, is_svg, pictures, svg_paint};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::shapes::sides;
use crate::node::truthy;
use crate::tools::hex;

const PIXELS_A_POINT: f64 = 4.0;
const MOST_PIXELS: f64 = 4096.0;

/// An SVG and the size to draw it at, in pixels.
pub type SvgRequest = (Vec<u8>, u32, u32);

/// Draws each SVG as a PNG.
pub type Rasterize<'a> = &'a dyn Fn(&[SvgRequest]) -> Result<Vec<Vec<u8>>, String>;

/// A picture file in one fill, as SVGs in different fills are different drawings.
pub type Drawing = (PathBuf, Option<String>);

/// The properties of every picture anywhere under `node`.
pub(super) fn picture_properties(node: &Value) -> Vec<&Value> {
    match node {
        Value::Array(entries) => entries.iter().flat_map(picture_properties).collect(),
        Value::Object(_) if node["kind"] == "picture" && node["properties"]["picture"].is_string() => {
            vec![&node["properties"]]
        }
        Value::Object(entries) => entries.values().flat_map(picture_properties).collect(),
        _ => Vec::new(),
    }
}

pub(super) fn picture_file(properties: &Value, root: &Path) -> PathBuf {
    full_path(&root.join(properties["picture"].as_str().unwrap_or_default()))
}

pub(super) fn drawing(properties: &Value, root: &Path, deck: &Value) -> Drawing {
    (picture_file(properties, root), picture_fill(properties, deck))
}

/// The hex a picture's fill resolves to against the deck's theme colors, or `None` for no fill.
pub fn picture_fill(properties: &Value, deck: &Value) -> Option<String> {
    let fill = &properties["fill"];
    if fill.is_null() || truthy(&fill["none"]) {
        return None;
    }
    if let Some(hex) = fill["hex"].as_str() {
        return Some(hex.to_string());
    }
    let themed = deck["theme"]["colors"][fill["theme"].as_str()?].as_str()?;
    Some(if let Some(lighter) = fill["lighter"].as_f64() {
        ColorMath::luminance(themed, (100.0 - lighter) / 100.0, lighter / 100.0)
    } else if let Some(darker) = fill["darker"].as_f64() {
        ColorMath::luminance(themed, (100.0 - darker) / 100.0, 0.0)
    } else {
        themed.to_string()
    })
}

/// Each SVG picture's full path, with the size to draw it at, in pixels: its own proportions, covering its largest frame
/// at four pixels a point, sharp in print, and at most 4096 pixels a side.
pub fn svg_sizes(deck: &Value, root: &Path) -> IndexMap<PathBuf, (u32, u32)> {
    let mut sizes: IndexMap<PathBuf, (u32, u32)> = IndexMap::new();
    for properties in picture_properties(deck) {
        let file = picture_file(properties, root);
        if !is_svg(&file.to_string_lossy()) || !file.is_file() {
            continue;
        }
        let [_, _, width, height] = sides(&properties["frame"]);
        let own = pictures::intrinsic(&file, None).unwrap_or([width, height]);
        let scale = (PIXELS_A_POINT * (width / own[0]).max(height / own[1])).min(MOST_PIXELS / own[0].max(own[1]));
        let size = own.map(|side| (side * scale).round_ties_even() as u32);
        let drawn = sizes.entry(file).or_insert((size[0], size[1]));
        if size[0] > drawn.0 {
            *drawn = (size[0], size[1]);
        }
    }
    sizes
}

/// Each SVG picture in each of its fills with a PNG of it, since an SVG can carry script and the tools take none. PNGs
/// are kept under the temp folder by the SVG's hash, fill, and size, so only a new or changed SVG is drawn.
pub(super) fn draw_svgs(
    deck: &Value,
    root: &Path,
    rasterize: Rasterize,
) -> Result<HashMap<Drawing, PathBuf>, String> {
    let cache = Temporary::folder(&["pictures"]);
    let failed = |path: &Path, error: std::io::Error| format!("{}: {error}", path.display());
    let sizes = svg_sizes(deck, root);
    let mut drawn = HashMap::new();
    let mut missing: Vec<PathBuf> = Vec::new();
    let mut requests: Vec<SvgRequest> = Vec::new();
    let mut queued = HashSet::new();
    for properties in picture_properties(deck) {
        let (file, fill) = drawing(properties, root, deck);
        let Some(&(width, height)) = sizes.get(&file) else {
            continue;
        };
        if drawn.contains_key(&(file.clone(), fill.clone())) {
            continue;
        }
        let svg = match &fill {
            None => fs::read(&file).map_err(|error| failed(&file, error))?,
            Some(fill) => {
                let text = fs::read_to_string(&file).map_err(|error| failed(&file, error))?;
                svg_paint::recolor(&text, fill)?.into_bytes()
            }
        };
        let mut hash = Sha256::new();
        hash.update(&svg);
        hash.update(format!("|{width}x{height}"));
        let png = cache.join(format!("{}.png", &hex(&hash.finalize())[..16]));
        drawn.insert((file, fill), png.clone());
        if !png.is_file() && queued.insert(png.clone()) {
            missing.push(png);
            requests.push((svg, width, height));
        }
    }
    if !missing.is_empty() {
        let pngs = rasterize(&requests)?;
        fs::create_dir_all(&cache).map_err(|error| failed(&cache, error))?;
        for (png, bytes) in missing.iter().zip(pngs) {
            fs::write(png, bytes).map_err(|error| failed(png, error))?;
        }
    }
    Ok(drawn)
}
