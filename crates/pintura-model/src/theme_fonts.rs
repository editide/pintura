use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Mutex, OnceLock};

use crate::files::{DiskFiles, FileSystem};

/// A font file a theme ships, as a family the page can ask for at a weight and slant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontFace {
    pub family: String,
    pub weight: i32,
    pub italic: bool,
    pub path: String,
}

#[derive(Debug, Clone)]
struct ParsedFontNames {
    family: String,
    typographic: Option<String>,
    weight: i32,
    bold: bool,
    italic: bool,
}

static CACHE: OnceLock<Mutex<HashMap<(String, String), Option<ParsedFontNames>>>> = OnceLock::new();

pub fn content_type(path: &Path) -> Option<&'static str> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());
    match ext.as_deref() {
        Some("ttf") => Some("font/ttf"),
        Some("otf") => Some("font/otf"),
        _ => None,
    }
}

/// Each file answers to its family at its weight, and, for a weight beyond regular and bold, to the
/// Windows family that names the weight, such as "IBM Plex Sans Medm", which a slide may write instead.
pub fn read(folder: &Path, files: Option<&dyn FileSystem>) -> Vec<FontFace> {
    let disk = DiskFiles;
    let fs = files.unwrap_or(&disk);
    let mut paths: Vec<String> = fs
        .files(folder, "*")
        .into_iter()
        .filter(|p| content_type(Path::new(p)).is_some())
        .collect();
    paths.sort();

    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut faces = Vec::new();

    for path in paths {
        let stamp = fs.stamp(Path::new(&path));
        let key = (path.clone(), stamp);
        let parsed = {
            let guard = cache.lock().unwrap();
            guard.get(&key).cloned()
        };
        let parsed = match parsed {
            Some(cached) => cached,
            None => {
                let computed = fs
                    .read_all_bytes(Path::new(&path))
                    .ok()
                    .and_then(|bytes| names(&bytes));
                cache.lock().unwrap().insert(key, computed.clone());
                computed
            }
        };
        let Some(info) = parsed else {
            continue;
        };
        let primary_family = info
            .typographic
            .as_deref()
            .unwrap_or(&info.family)
            .to_string();
        faces.push(FontFace {
            family: primary_family,
            weight: info.weight,
            italic: info.italic,
            path: path.clone(),
        });
        if let Some(typographic) = &info.typographic {
            if typographic != &info.family {
                faces.push(FontFace {
                    family: info.family,
                    weight: if info.bold { 700 } else { 400 },
                    italic: info.italic,
                    path,
                });
            }
        }
    }

    let mut seen: HashSet<(String, i32, bool)> = HashSet::new();
    faces.retain(|face| seen.insert((face.family.clone(), face.weight, face.italic)));
    faces
}

fn names(bytes: &[u8]) -> Option<ParsedFontNames> {
    let version = read_u32_be(bytes, 0)?;
    if version != 0x0001_0000 && version != 0x4F54_544F && version != 0x7472_7565 {
        return None;
    }
    let tables = read_u16_be(bytes, 4)? as usize;
    let mut name_table: Option<&[u8]> = None;
    let mut os2_table: Option<&[u8]> = None;

    for index in 0..tables {
        let rec_off = 12 + 16 * index;
        let record = bytes.get(rec_off..rec_off + 16)?;
        let offset = read_u32_be(record, 8)? as usize;
        let length = read_u32_be(record, 12)? as usize;
        let slice = bytes.get(offset..offset.checked_add(length)?)?;
        match &record[0..4] {
            b"name" => name_table = Some(slice),
            b"OS/2" => os2_table = Some(slice),
            _ => {}
        }
    }

    let name_slice = name_table?;
    let family = find_name(name_slice, 1)?;
    let typographic = find_name(name_slice, 16);
    let os2 = os2_table.unwrap_or(&[]);
    let raw_weight = if os2.len() >= 6 {
        read_u16_be(os2, 4)? as i32
    } else {
        400
    };
    let selection = if os2.len() >= 64 {
        read_u16_be(os2, 62)?
    } else {
        0
    };
    Some(ParsedFontNames {
        family,
        typographic,
        weight: if raw_weight == 0 { 400 } else { raw_weight },
        bold: (selection & (1 << 5)) != 0,
        italic: (selection & (1 | (1 << 9))) != 0,
    })
}

fn find_name(table: &[u8], target_id: u16) -> Option<String> {
    if table.len() < 6 {
        return None;
    }
    let count = read_u16_be(table, 2)? as usize;
    let strings_offset = read_u16_be(table, 4)? as usize;
    let mut fallback: Option<String> = None;

    for index in 0..count {
        let rec_off = 6 + 12 * index;
        let record = table.get(rec_off..rec_off + 12)?;
        let platform = read_u16_be(record, 0)?;
        let encoding = read_u16_be(record, 2)?;
        let language = read_u16_be(record, 4)?;
        let id = read_u16_be(record, 6)?;
        if id != target_id || platform != 3 || (encoding != 1 && encoding != 10) {
            continue;
        }
        let len = read_u16_be(record, 8)? as usize;
        let off = read_u16_be(record, 10)? as usize;
        let start = strings_offset.checked_add(off)?;
        let end = start.checked_add(len)?;
        let text_bytes = table.get(start..end)?;
        let value = decode_utf16_be(text_bytes)?;
        if language == 0x409 {
            return Some(value);
        }
        if fallback.is_none() {
            fallback = Some(value);
        }
    }
    fallback
}

fn decode_utf16_be(bytes: &[u8]) -> Option<String> {
    if bytes.len() % 2 != 0 {
        return None;
    }
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|chunk| u16::from_be_bytes([chunk[0], chunk[1]]))
        .collect();
    String::from_utf16(&units).ok()
}

fn read_u16_be(bytes: &[u8], offset: usize) -> Option<u16> {
    let slice = bytes.get(offset..offset + 2)?;
    Some(u16::from_be_bytes([slice[0], slice[1]]))
}

fn read_u32_be(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset + 4)?;
    Some(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]))
}
