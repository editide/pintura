use regex::Regex;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::sync::OnceLock;

/// A book cell a number on a slide reads, which clicking it opens in Libreta.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TracePayload {
    pub book: String,
    pub line: String,
    pub column: String,
}

/// `book::line["column"]`, Libreta's reference to one cell after the book's id, with an optional
/// `| format` from `styles.yaml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reference {
    pub book: String,
    pub line: String,
    pub column: String,
    pub format: Option<String>,
}

impl Reference {
    pub fn looks(text: &str) -> bool {
        text.contains("::")
    }

    pub fn trace(field: Option<&str>) -> Option<TracePayload> {
        let f = field?;
        if !Self::looks(f) {
            return None;
        }
        let r = Self::parse(f)?;
        Some(TracePayload {
            book: r.book,
            line: r.line,
            column: r.column,
        })
    }

    pub fn parse(text: &str) -> Option<Self> {
        static REF_RE: OnceLock<Regex> = OnceLock::new();
        let re = REF_RE.get_or_init(|| {
            Regex::new(
                r#"^\s*(?P<book>[A-Za-z][A-Za-z0-9_-]*)::(?P<line>[A-Za-z_][A-Za-z0-9_.:]*)\s*\[\s*"(?P<column>[^"]+)"\s*\]\s*(?:\|\s*(?P<format>[A-Za-z_][A-Za-z0-9_]*)\s*)?$"#,
            )
            .expect("valid regex")
        });
        let caps = re.captures(text)?;
        Some(Self {
            book: caps.name("book")?.as_str().to_string(),
            line: caps.name("line")?.as_str().to_string(),
            column: caps.name("column")?.as_str().to_string(),
            format: caps.name("format").map(|m| m.as_str().to_string()),
        })
    }
}

impl fmt::Display for Reference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.format {
            Some(fmt_name) => write!(f, "{}::{}[\"{}\"] | {}", self.book, self.line, self.column, fmt_name),
            None => write!(f, "{}::{}[\"{}\"]", self.book, self.line, self.column),
        }
    }
}
