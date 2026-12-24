use regex::Regex;
use std::path::Path;
use std::sync::OnceLock;

use crate::files::{DiskFiles, FileSystem};

pub fn content_type(path: &Path) -> Option<&'static str> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());
    match ext.as_deref() {
        Some("png") => Some("image/png"),
        Some("jpg") | Some("jpeg") => Some("image/jpeg"),
        Some("gif") => Some("image/gif"),
        Some("svg") => Some("image/svg+xml"),
        Some("webp") => Some("image/webp"),
        _ => None,
    }
}

/// The picture's own size `[width, height]`, for fitting it inside its frame as the preview does.
pub fn intrinsic(file: &Path, files: Option<&dyn FileSystem>) -> Option<[f64; 2]> {
    let disk = DiskFiles;
    let fs = files.unwrap_or(&disk);
    let bytes = fs.read_all_bytes(file).ok()?;

    if file
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.eq_ignore_ascii_case("svg"))
        .unwrap_or(false)
    {
        static VIEWBOX_RE: OnceLock<Regex> = OnceLock::new();
        static WIDTH_RE: OnceLock<Regex> = OnceLock::new();
        static HEIGHT_RE: OnceLock<Regex> = OnceLock::new();

        let viewbox_re = VIEWBOX_RE.get_or_init(|| {
            Regex::new(r#"viewBox="\s*[-\d.]+[\s,]+[-\d.]+[\s,]+([\d.]+)[\s,]+([\d.]+)"#)
                .expect("valid regex")
        });
        let width_re =
            WIDTH_RE.get_or_init(|| Regex::new(r#"\bwidth="([\d.]+)"#).expect("valid regex"));
        let height_re =
            HEIGHT_RE.get_or_init(|| Regex::new(r#"\bheight="([\d.]+)"#).expect("valid regex"));

        let text = String::from_utf8(bytes).ok()?;
        if let Some(caps) = viewbox_re.captures(&text) {
            let w = caps[1].parse::<f64>().ok()?;
            let h = caps[2].parse::<f64>().ok()?;
            return Some([w, h]);
        }
        if let (Some(w_caps), Some(h_caps)) = (width_re.captures(&text), height_re.captures(&text)) {
            let w = w_caps[1].parse::<f64>().ok()?;
            let h = h_caps[1].parse::<f64>().ok()?;
            return Some([w, h]);
        }
        return None;
    }

    if bytes.len() >= 24 && u32::from_be_bytes(bytes[0..4].try_into().unwrap()) == 0x8950_4E47 {
        let w = u32::from_be_bytes(bytes[16..20].try_into().unwrap()) as f64;
        let h = u32::from_be_bytes(bytes[20..24].try_into().unwrap()) as f64;
        return Some([w, h]);
    }

    if bytes.len() >= 10 && &bytes[0..3] == b"GIF" {
        let w = u16::from_le_bytes(bytes[6..8].try_into().unwrap()) as f64;
        let h = u16::from_le_bytes(bytes[8..10].try_into().unwrap()) as f64;
        return Some([w, h]);
    }

    if bytes.len() >= 30 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return webp_size(&bytes);
    }

    if bytes.len() >= 4 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
        return jpeg_size(&bytes);
    }

    None
}

fn webp_size(bytes: &[u8]) -> Option<[f64; 2]> {
    let chunk = &bytes[12..16];
    if chunk == b"VP8 " {
        let w = (u16::from_le_bytes(bytes[26..28].try_into().ok()?) & 0x3FFF) as f64;
        let h = (u16::from_le_bytes(bytes[28..30].try_into().ok()?) & 0x3FFF) as f64;
        return Some([w, h]);
    }
    if chunk == b"VP8L" {
        let packed = u32::from_le_bytes(bytes[21..25].try_into().ok()?);
        let w = ((packed & 0x3FFF) + 1) as f64;
        let h = (((packed >> 14) & 0x3FFF) + 1) as f64;
        return Some([w, h]);
    }
    if chunk == b"VP8X" {
        let w = (((bytes[24] as u32) | ((bytes[25] as u32) << 8) | ((bytes[26] as u32) << 16)) + 1)
            as f64;
        let h = (((bytes[27] as u32) | ((bytes[28] as u32) << 8) | ((bytes[29] as u32) << 16)) + 1)
            as f64;
        return Some([w, h]);
    }
    None
}

/// A JPEG's size, from the first start-of-frame segment; markers C4, C8, and CC share the range but aren't frames.
fn jpeg_size(bytes: &[u8]) -> Option<[f64; 2]> {
    let mut at = 2usize;
    while at + 9 <= bytes.len() && bytes[at] == 0xFF {
        let marker = bytes[at + 1];
        if (0xC0..=0xCF).contains(&marker) && marker != 0xC4 && marker != 0xC8 && marker != 0xCC {
            let h = u16::from_be_bytes(bytes[at + 5..at + 7].try_into().ok()?) as f64;
            let w = u16::from_be_bytes(bytes[at + 7..at + 9].try_into().ok()?) as f64;
            return Some([w, h]);
        }
        let seg_len = u16::from_be_bytes(bytes[at + 2..at + 4].try_into().ok()?) as usize;
        at += 2 + seg_len;
    }
    None
}
