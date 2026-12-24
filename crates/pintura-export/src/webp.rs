use std::io::Cursor;

use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader};
use moxcms::{ColorProfile, DataColorSpace, ToneReprCurve};
use webp::{Encoder, WebPConfig};

/// This file, whose hash names the cached encodings, so changing how pictures are encoded encodes them afresh.
pub(crate) const SOURCE: &[u8] = include_bytes!("webp.rs");

/// Lossless when that costs at most twice the lossy size, as flat colors and hard edges such as a chart's do; lossy
/// otherwise, as for a photograph or a page of small text. Lossless runs at libwebp's fastest method, which a detailed
/// picture outgrows. `None` for a picture WebP can't carry as browsers draw it.
pub fn encode(picture: &[u8]) -> Option<Vec<u8>> {
    let reader = ImageReader::new(Cursor::new(picture)).with_guessed_format().ok()?;
    let format = reader.format()?;
    let mut decoder = reader.into_decoder().ok()?;
    // Browsers turn a photo by its EXIF orientation and draw a wide-gamut one in its own colors, and WebP would keep
    // neither.
    if decoder.orientation().ok()? != Orientation::NoTransforms {
        return None;
    }
    let profile = decoder.icc_profile().ok()?;
    if profile.as_deref().is_some_and(|icc| !is_srgb(icc))
        || format == ImageFormat::Png && profile.is_none() && png_sets_own_colors(picture)
    {
        return None;
    }
    let image = DynamicImage::from_decoder(decoder).ok()?;
    let (width, height) = (image.width(), image.height());
    let (rgb, rgba);
    let encoder = if image.color().has_alpha() {
        rgba = image.into_rgba8();
        Encoder::from_rgba(&rgba, width, height)
    } else {
        rgb = image.into_rgb8();
        Encoder::from_rgb(&rgb, width, height)
    };
    let run = |lossless: bool, method: i32, quality: f32| -> Option<Vec<u8>> {
        let mut config = WebPConfig::new().ok()?;
        config.lossless = i32::from(lossless);
        config.method = method;
        config.quality = quality;
        encoder.encode_advanced(&config).ok().map(|encoded| encoded.to_vec())
    };
    match (run(true, 0, 25.0), run(false, 3, 80.0)) {
        (Some(lossless), Some(lossy)) => {
            Some(if lossless.len() <= 2 * lossy.len() { lossless } else { lossy })
        }
        (lossless, lossy) => lossless.or(lossy),
    }
}

/// Whether a PNG without a profile gives its own gamma or primaries, which an `sRGB` chunk overrides.
fn png_sets_own_colors(png: &[u8]) -> bool {
    let mut own = false;
    let mut at = 8;
    while let Some(header) = png.get(at..at + 8) {
        match &header[4..] {
            b"sRGB" => return false,
            b"gAMA" | b"cHRM" | b"cICP" => own = true,
            b"IDAT" => break,
            _ => {}
        }
        let length = u32::from_be_bytes([header[0], header[1], header[2], header[3]]) as usize;
        at = at.saturating_add(length).saturating_add(12);
    }
    own
}

/// Whether a profile draws as sRGB does. One that can't be read counts, since browsers ignore it.
fn is_srgb(icc: &[u8]) -> bool {
    let Ok(profile) = ColorProfile::new_from_slice(icc) else {
        return true;
    };
    if profile.color_space != DataColorSpace::Rgb {
        return false;
    }
    let srgb = ColorProfile::new_srgb();
    let near = |a: f64, b: f64| (a - b).abs() < 0.01;
    let primaries = [
        (profile.red_colorant, srgb.red_colorant),
        (profile.green_colorant, srgb.green_colorant),
        (profile.blue_colorant, srgb.blue_colorant),
    ]
    .iter()
    .all(|(own, standard)| near(own.x, standard.x) && near(own.y, standard.y) && near(own.z, standard.z));
    let standard = srgb.red_trc.as_ref();
    primaries
        && [&profile.red_trc, &profile.green_trc, &profile.blue_trc].iter().all(|curve| {
            let (Some(own), Some(standard)) = (curve.as_ref(), standard) else {
                return false;
            };
            // A plain 2.2 gamma strays from sRGB's curve by 0.0036 at the middle.
            (0..=32).all(|step| {
                let x = f64::from(step) / 32.0;
                (linear(own, x) - linear(standard, x)).abs() < 0.002
            })
        })
}

/// A curve's value at `x`, by the parameters the ICC specification lists for each length.
fn linear(curve: &ToneReprCurve, x: f64) -> f64 {
    match curve {
        ToneReprCurve::Lut(table) => match table.as_slice() {
            [] => x,
            [gamma] => x.powf(f64::from(*gamma) / 256.0),
            _ => {
                let position = x * (table.len() - 1) as f64;
                let low = position.floor() as usize;
                let high = (low + 1).min(table.len() - 1);
                let share = position - low as f64;
                (f64::from(table[low]) * (1.0 - share) + f64::from(table[high]) * share) / 65535.0
            }
        },
        ToneReprCurve::Parametric(parameters) => {
            let p = |index: usize| parameters.get(index).copied().map_or(0.0, f64::from);
            let g = p(0);
            let power = |offset: f64| (p(1) * x + p(2)).max(0.0).powf(g) + offset;
            match parameters.len() {
                1 => x.powf(g),
                3 => power(0.0),
                4 => power(p(3)),
                5 if x < p(4) => p(3) * x,
                5 => power(0.0),
                7 if x < p(4) => p(3) * x + p(6),
                7 => power(p(5)),
                _ => f64::NAN,
            }
        }
    }
}
