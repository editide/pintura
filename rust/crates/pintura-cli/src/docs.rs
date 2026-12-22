use std::io::Write;

pub const TOPICS: [&str; 14] = [
    "presentations",
    "themes",
    "styles",
    "colors",
    "layouts",
    "slides",
    "text",
    "shapes",
    "charts",
    "tables",
    "books",
    "checks",
    "comments",
    "picks",
];

fn topic_content(name: &str) -> Option<&'static str> {
    match name {
        "index" => Some(include_str!("../../../../docs/topics/index.md")),
        "presentations" => Some(include_str!("../../../../docs/topics/presentations.md")),
        "themes" => Some(include_str!("../../../../docs/topics/themes.md")),
        "styles" => Some(include_str!("../../../../docs/topics/styles.md")),
        "colors" => Some(include_str!("../../../../docs/topics/colors.md")),
        "layouts" => Some(include_str!("../../../../docs/topics/layouts.md")),
        "slides" => Some(include_str!("../../../../docs/topics/slides.md")),
        "text" => Some(include_str!("../../../../docs/topics/text.md")),
        "shapes" => Some(include_str!("../../../../docs/topics/shapes.md")),
        "charts" => Some(include_str!("../../../../docs/topics/charts.md")),
        "tables" => Some(include_str!("../../../../docs/topics/tables.md")),
        "books" => Some(include_str!("../../../../docs/topics/books.md")),
        "checks" => Some(include_str!("../../../../docs/topics/checks.md")),
        "comments" => Some(include_str!("../../../../docs/topics/comments.md")),
        "picks" => Some(include_str!("../../../../docs/topics/picks.md")),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentationError(pub String);

impl std::fmt::Display for DocumentationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for DocumentationError {}

pub struct Documentation;

impl Documentation {
    pub fn write(
        topic: &str,
        writer: &mut dyn Write,
        section: Option<&str>,
    ) -> Result<(), DocumentationError> {
        let name = if topic.is_empty() { "index" } else { topic };
        let raw = topic_content(name).ok_or_else(|| {
            DocumentationError(format!("Packaged documentation '{name}' is missing."))
        })?;
        let content = raw.trim_end();
        let Some(section) = section else {
            writeln!(writer, "{content}")
                .map_err(|err| DocumentationError(err.to_string()))?;
            return Ok(());
        };

        let sections = parse_sections(content);
        let query = slug(section);
        if !query.is_empty() {
            let exact: Vec<&Section> = sections
                .iter()
                .filter(|candidate| candidate.slug == query)
                .collect();
            if exact.len() == 1 {
                writeln!(writer, "{}", exact[0].body)
                    .map_err(|err| DocumentationError(err.to_string()))?;
                return Ok(());
            }
            let matches: Vec<&Section> = sections
                .iter()
                .filter(|candidate| candidate.slug.contains(&query))
                .collect();
            if matches.len() == 1 {
                writeln!(writer, "{}", matches[0].body)
                    .map_err(|err| DocumentationError(err.to_string()))?;
                return Ok(());
            }
            if matches.len() > 1 {
                let slugs: Vec<&str> = matches.iter().map(|c| c.slug.as_str()).collect();
                return Err(DocumentationError(format!(
                    "Section '{section}' in '{name}' matches multiple sections: {}.",
                    slugs.join(", ")
                )));
            }
        }
        let available: Vec<&str> = sections.iter().map(|c| c.slug.as_str()).collect();
        Err(DocumentationError(format!(
            "Unknown section '{section}' in '{name}'. Available: {}.",
            available.join(", ")
        )))
    }
}

struct Section {
    slug: String,
    body: String,
}

fn parse_sections(content: &str) -> Vec<Section> {
    let normalized = content.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    let mut sections = Vec::new();
    let mut in_fence = false;
    let mut heading: Option<&str> = None;
    let mut start = 0usize;

    for (index, line) in lines.iter().enumerate() {
        if line.starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if !in_fence && let Some(rest) = line.strip_prefix("## ") {
            if let Some(prev) = heading {
                sections.push(Section {
                    slug: slug(prev),
                    body: lines[start..index].join("\n").trim_end().to_string(),
                });
            }
            heading = Some(rest.trim());
            start = index;
        }
    }
    if let Some(prev) = heading {
        sections.push(Section {
            slug: slug(prev),
            body: lines[start..].join("\n").trim_end().to_string(),
        });
    }
    sections
}

fn slug(text: &str) -> String {
    let mut builder = String::with_capacity(text.len());
    let mut dash = false;
    for ch in text.chars() {
        if ch.is_alphanumeric() {
            if dash && !builder.is_empty() {
                builder.push('-');
            }
            for lower in ch.to_lowercase() {
                builder.push(lower);
            }
            dash = false;
        } else {
            dash = true;
        }
    }
    builder
}
