use regex::Regex;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::sync::OnceLock;

use crate::model::Theme;
use crate::yaml::LoadError;

pub const THEME_COLORS: [&str; 12] = [
    "dark1",
    "light1",
    "dark2",
    "light2",
    "accent1",
    "accent2",
    "accent3",
    "accent4",
    "accent5",
    "accent6",
    "hyperlink",
    "followed_hyperlink",
];

/// A color as written: a theme color with an optional step, a named color, a hex value, or none.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Color {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub named: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hex: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lighter: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub darker: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub none: Option<bool>,
}

impl Color {
    pub fn theme(name: impl Into<String>) -> Self {
        Self {
            theme: Some(name.into()),
            ..Default::default()
        }
    }

    pub fn named(name: impl Into<String>) -> Self {
        Self {
            named: Some(name.into()),
            ..Default::default()
        }
    }

    pub fn hex(hex: impl Into<String>) -> Self {
        Self {
            hex: Some(hex.into()),
            ..Default::default()
        }
    }

    pub fn none() -> Self {
        Self {
            none: Some(true),
            ..Default::default()
        }
    }

    pub fn is_none(&self) -> bool {
        self.none == Some(true)
    }

    pub fn parse<F, E>(text: &str, is_named: F, error: E) -> Result<Self, LoadError>
    where
        F: Fn(&str) -> bool,
        E: Fn(&str) -> LoadError,
    {
        static HEX_RE: OnceLock<Regex> = OnceLock::new();
        static COLOR_RE: OnceLock<Regex> = OnceLock::new();

        let hex_re = HEX_RE.get_or_init(|| Regex::new(r"^#[0-9A-Fa-f]{6}$").expect("valid regex"));
        let color_re = COLOR_RE.get_or_init(|| {
            Regex::new(r"^(?P<name>[a-z][a-z0-9_]*)(?:\s+(?P<step>lighter|darker)\s+(?P<amount>[0-9]{1,9}))?$")
                .expect("valid regex")
        });

        let value = text.trim();
        if value == "none" {
            return Ok(Self::none());
        }
        if hex_re.is_match(value) {
            return Ok(Self::hex(value.to_ascii_uppercase()));
        }
        let Some(caps) = color_re.captures(value) else {
            return Err(error(&format!("not a color: {text}")));
        };
        let name = caps.name("name").map(|m| m.as_str()).unwrap_or("");
        let step_match = caps.name("step");
        let step = if let Some(amount) = caps.name("amount") {
            let parsed: i32 = amount.as_str().parse().unwrap_or(0);
            if !(1..=99).contains(&parsed) {
                return Err(error(&format!("color steps run from 1 to 99: {text}")));
            }
            Some(parsed)
        } else {
            None
        };
        let lighter = step_match.map(|m| m.as_str() == "lighter").unwrap_or(false);
        if THEME_COLORS.contains(&name) {
            return Ok(Self {
                theme: Some(name.to_string()),
                lighter: if lighter { step } else { None },
                darker: if lighter { None } else { step },
                ..Default::default()
            });
        }
        if is_named(name) {
            if step.is_some() {
                return Err(error(&format!(
                    "{name} is a named color, which takes no steps; step the theme color it names instead"
                )));
            }
            return Ok(Self::named(name));
        }
        Err(error(&format!("unknown color {name}")))
    }
}

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_none() {
            return write!(f, "none");
        }
        if let Some(hex) = &self.hex {
            return write!(f, "{hex}");
        }
        let name = self
            .theme
            .as_deref()
            .or(self.named.as_deref())
            .unwrap_or("");
        if let Some(lighter) = self.lighter {
            write!(f, "{name} lighter {lighter}")
        } else if let Some(darker) = self.darker {
            write!(f, "{name} darker {darker}")
        } else {
            write!(f, "{name}")
        }
    }
}

/// Resolves colors to hex with PowerPoint's arithmetic.
pub struct ColorMath;

impl ColorMath {
    pub fn resolve(color: &Color, theme: &Theme) -> String {
        if let Some(hex) = &color.hex {
            return hex.clone();
        }
        if let Some(named) = &color.named {
            return Self::resolve(&theme.named_colors[named], theme);
        }
        let hex = &theme.colors[color.theme.as_deref().unwrap_or("")];
        if let Some(lighter) = color.lighter {
            return Self::luminance(hex, (100 - lighter) as f64 / 100.0, lighter as f64 / 100.0);
        }
        if let Some(darker) = color.darker {
            return Self::luminance(hex, (100 - darker) as f64 / 100.0, 0.0);
        }
        hex.clone()
    }

    pub fn luminance(hex: &str, modulation: f64, offset: f64) -> String {
        let (hue, saturation, luminance) = Self::to_hsl(hex);
        Self::from_hsl(hue, saturation, (luminance * modulation + offset).clamp(0.0, 1.0))
    }

    /// WCAG's contrast ratio between two colors, from 1 for the same luminance to 21 for black on white.
    pub fn contrast(first: &str, second: &str) -> f64 {
        fn linear(hex: &str, start: usize) -> f64 {
            let channel = u8::from_str_radix(&hex[start..start + 2], 16).unwrap_or(0) as f64 / 255.0;
            if channel <= 0.04045 {
                channel / 12.92
            } else {
                ((channel + 0.055) / 1.055).powf(2.4)
            }
        }
        fn relative(hex: &str) -> f64 {
            0.2126 * linear(hex, 1) + 0.7152 * linear(hex, 3) + 0.0722 * linear(hex, 5)
        }
        let r1 = relative(first);
        let r2 = relative(second);
        let lighter = r1.max(r2);
        let darker = r1.min(r2);
        (lighter + 0.05) / (darker + 0.05)
    }

    pub fn to_hsl(hex: &str) -> (f64, f64, f64) {
        let red = u8::from_str_radix(&hex[1..3], 16).unwrap_or(0) as f64 / 255.0;
        let green = u8::from_str_radix(&hex[3..5], 16).unwrap_or(0) as f64 / 255.0;
        let blue = u8::from_str_radix(&hex[5..7], 16).unwrap_or(0) as f64 / 255.0;
        let max = red.max(green).max(blue);
        let min = red.min(green).min(blue);
        let luminance = (max + min) / 2.0;
        if max == min {
            return (0.0, 0.0, luminance);
        }
        let delta = max - min;
        let saturation = if luminance > 0.5 {
            delta / (2.0 - max - min)
        } else {
            delta / (max + min)
        };
        let hue = if max == red {
            (green - blue) / delta + if green < blue { 6.0 } else { 0.0 }
        } else if max == green {
            (blue - red) / delta + 2.0
        } else {
            (red - green) / delta + 4.0
        };
        (hue / 6.0, saturation, luminance)
    }

    pub fn from_hsl(hue: f64, saturation: f64, luminance: f64) -> String {
        if saturation == 0.0 {
            return Self::hex(luminance, luminance, luminance);
        }
        let q = if luminance < 0.5 {
            luminance * (1.0 + saturation)
        } else {
            luminance + saturation - luminance * saturation
        };
        let p = 2.0 * luminance - q;
        Self::hex(
            Self::channel(p, q, hue + 1.0 / 3.0),
            Self::channel(p, q, hue),
            Self::channel(p, q, hue - 1.0 / 3.0),
        )
    }

    fn channel(p: f64, q: f64, mut t: f64) -> f64 {
        if t < 0.0 {
            t += 1.0;
        } else if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    }

    fn hex(red: f64, green: f64, blue: f64) -> String {
        format!("#{:02X}{:02X}{:02X}", Self::byte(red), Self::byte(green), Self::byte(blue))
    }

    pub fn byte(channel: f64) -> u8 {
        (channel.clamp(0.0, 1.0) * 255.0).round() as u8
    }
}
