use regex::Regex;
use std::collections::HashMap;
use std::sync::OnceLock;

use crate::colors::Color;
use crate::model::{BUILT_IN_FIELDS, Paragraph, Presentation, Run, TextProperties};
use crate::reference::Reference;
use crate::yaml::{LoadError, Node, Origin, PlainNumber};

const ESCAPABLE_CHARACTERS: &str = r"\*[]{}()$";

pub struct MarkupContext {
    pub is_style: Box<dyn Fn(&str) -> bool + Send + Sync>,
    pub field_problem: Box<dyn Fn(&str) -> Option<String> + Send + Sync>,
    pub is_named_color: Box<dyn Fn(&str) -> bool + Send + Sync>,
    pub levels: usize,
}

impl MarkupContext {
    pub fn for_presentation(presentation: &Presentation) -> Self {
        let style_names: std::collections::HashSet<String> = presentation
            .theme
            .styles
            .styles
            .keys()
            .cloned()
            .collect();
        let named_colors: std::collections::HashSet<String> =
            presentation.theme.named_colors.keys().cloned().collect();
        let levels = presentation.theme.styles.levels.len();
        let field_problem = Self::field_problem_for(presentation);

        Self {
            is_style: Box::new(move |name| style_names.contains(name)),
            field_problem,
            is_named_color: Box::new(move |name| named_colors.contains(name)),
            levels,
        }
    }

    pub fn field_problem_for(
        presentation: &Presentation,
    ) -> Box<dyn Fn(&str) -> Option<String> + Send + Sync> {
        let fields: std::collections::HashSet<String> =
            presentation.fields.keys().cloned().collect();
        let references: std::collections::HashSet<String> =
            presentation.references.keys().cloned().collect();
        Box::new(move |name| {
            if BUILT_IN_FIELDS.contains(&name)
                || fields.contains(name)
                || references.contains(name)
            {
                None
            } else if Reference::looks(name) {
                Some(format!("{name} isn't a reference the presentation resolved"))
            } else {
                Some(format!("unknown field {name}; define it in presentation.yaml fields"))
            }
        })
    }
}

pub struct Markup;

impl Markup {
    pub fn parse(node: &Node, context: &MarkupContext) -> Result<Vec<Paragraph>, LoadError> {
        let text = node.as_string()?;
        Self::parse_str(&text, |index| line_origin(node, index), context)
    }

    pub fn parse_str<F>(
        source: &str,
        line_origin: F,
        context: &MarkupContext,
    ) -> Result<Vec<Paragraph>, LoadError>
    where
        F: Fn(usize) -> Origin,
    {
        let mut text = source.replace("\r\n", "\n");
        if text.ends_with('\n') {
            text.pop();
        }
        let mut paragraphs = Vec::new();
        let mut pending_style: Option<String> = None;
        let mut pending_origin: Option<Origin> = None;
        let mut numbering: HashMap<i32, i32> = HashMap::new();

        let style_re = style_line_pattern();
        let item_re = item_pattern();

        let lines: Vec<&str> = text.split('\n').collect();
        for (index, &line) in lines.iter().enumerate() {
            let origin = line_origin(index);
            if let Some(caps) = style_re.captures(line) {
                if let Some(prev) = &pending_style {
                    return Err(error(
                        format!("{{.{prev}}} is followed by another style line rather than a paragraph"),
                        origin,
                        "text",
                    ));
                }
                let style_name = caps.name("name").unwrap().as_str().to_string();
                if !(context.is_style)(&style_name) {
                    return Err(error(format!("unknown style {style_name}"), origin, "styles"));
                }
                pending_style = Some(style_name);
                pending_origin = Some(origin);
                continue;
            }

            let mut level = 0i32;
            let mut number: Option<i32> = None;
            let mut content = line;
            let mut start = 0usize;

            if let Some(caps) = item_re.captures(line) {
                let indent_len = caps.name("indent").unwrap().as_str().len();
                if indent_len % 2 != 0 {
                    return Err(error("bullets indent two spaces per level", origin, "text"));
                }
                level = (indent_len / 2 + 1) as i32;
                if level as usize > context.levels {
                    return Err(error(
                        format!("bullet level {level} is not among the levels in styles.yaml text.levels"),
                        origin,
                        "styles",
                    ));
                }
                let content_match = caps.name("content").unwrap();
                content = content_match.as_str();
                start = content_match.start();
                if let Some(num_match) = caps.name("number") {
                    let written: i32 = num_match.as_str().parse().unwrap_or(1);
                    number = Some(match numbering.get(&level) {
                        Some(&previous) => previous + 1,
                        None => written,
                    });
                }
            }

            numbering.retain(|&k, _| k <= level);
            match number {
                None => {
                    numbering.remove(&level);
                }
                Some(n) => {
                    numbering.insert(level, n);
                }
            }

            let runs = parse_inline(content, start, &origin, context)?;
            paragraphs.push(Paragraph {
                level,
                number,
                style: pending_style.take(),
                runs,
                origin: pending_origin.take().unwrap_or(origin),
                line: index,
                start,
            });
        }

        if let Some(pending) = pending_style {
            return Err(error(
                format!("{{.{pending}}} must be followed by the paragraph it styles"),
                pending_origin.unwrap(),
                "text",
            ));
        }
        Ok(paragraphs)
    }

    pub fn escape_line_start(line: &str) -> String {
        if style_line_pattern().is_match(line) {
            if let Some(brace) = line.find('{') {
                return format!("{}\\{}", &line[..brace], &line[brace..]);
            }
        }
        if let Some(caps) = item_pattern().captures(line) {
            let marker = caps.name("content").unwrap().start() - 2;
            return format!("{}\\{}", &line[..marker], &line[marker..]);
        }
        line.to_string()
    }

    pub fn parse_plain(
        node: &Node,
        field_problem: &dyn Fn(&str) -> Option<String>,
    ) -> Result<Vec<Run>, LoadError> {
        let text = node.as_string()?;
        Self::parse_plain_str(&text, &node.origin(), field_problem)
    }

    pub fn parse_plain_str(
        text: &str,
        origin: &Origin,
        field_problem: &dyn Fn(&str) -> Option<String>,
    ) -> Result<Vec<Run>, LoadError> {
        let mut runs = Vec::new();
        let mut literal = Literal::default();
        let mut position = 0usize;
        let bytes = text.as_bytes();

        while position < text.len() {
            if bytes[position] == b'\\'
                && position + 2 < text.len()
                && bytes[position + 1] == b'$'
                && bytes[position + 2] == b'{'
            {
                literal.append('$', position, position + 2);
                literal.append('{', position + 2, position + 3);
                position += 3;
                continue;
            }
            if bytes[position] == b'$'
                && position + 1 < text.len()
                && bytes[position + 1] == b'{'
            {
                let start = position;
                let (field, next_pos) = read_field(text, position, origin, field_problem)?;
                flush_plain(&mut literal, &mut runs, origin);
                runs.push(Run {
                    field: Some(field),
                    origin: origin.clone(),
                    sources: vec![(start, next_pos + 1)],
                    ..Default::default()
                });
                position = next_pos + 1;
                continue;
            }
            let ch = text[position..].chars().next().unwrap();
            let ch_len = ch.len_utf8();
            literal.append(ch, position, position + ch_len);
            position += ch_len;
        }
        flush_plain(&mut literal, &mut runs, origin);
        Ok(runs)
    }

    pub fn web_link(link: &str) -> bool {
        let lower = link.to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("http://") {
            !rest.is_empty() && !rest.starts_with('/')
        } else if let Some(rest) = lower.strip_prefix("https://") {
            !rest.is_empty() && !rest.starts_with('/')
        } else if let Some(rest) = lower.strip_prefix("mailto:") {
            !rest.is_empty()
        } else {
            false
        }
    }
}

fn flush_plain(literal: &mut Literal, runs: &mut Vec<Run>, origin: &Origin) {
    if !literal.is_empty() {
        runs.push(Run {
            text: literal.text.clone(),
            origin: origin.clone(),
            sources: literal.sources.clone(),
            ..Default::default()
        });
        literal.clear();
    }
}

#[derive(Default)]
struct Literal {
    text: String,
    sources: Vec<(usize, usize)>,
}

impl Literal {
    fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    fn append(&mut self, ch: char, start: usize, end: usize) {
        self.text.push(ch);
        self.sources.push((start, end));
    }

    fn clear(&mut self) {
        self.text.clear();
        self.sources.clear();
    }
}

fn line_origin(node: &Node, index: usize) -> Origin {
    let mut origin = node.origin();
    if node.is_block() {
        origin.line += 1 + index;
        origin.column = 1;
    }
    origin
}

fn error(problem: impl Into<String>, origin: Origin, topic: &str) -> LoadError {
    LoadError::new(problem, origin, topic)
}

fn escaped_marker(text: &str) -> Option<usize> {
    escaped_marker_pattern()
        .find(text)
        .map(|m| m.end() - 3)
}

fn read_field(
    text: &str,
    position: usize,
    origin: &Origin,
    field_problem: &dyn Fn(&str) -> Option<String>,
) -> Result<(String, usize), LoadError> {
    let Some(rel_close) = text[position + 2..].find('}') else {
        return Err(error(
            "a field opened with ${ is never closed; write \\${ for a literal ${",
            origin.clone(),
            "text",
        ));
    };
    let close = position + 2 + rel_close;
    let raw_name = text[position + 2..close].trim();
    let mut topic = "presentations";
    let name = if Reference::looks(raw_name) {
        topic = "books";
        Reference::parse(raw_name)
            .map(|r| r.to_string())
            .ok_or_else(|| {
                error(
                    format!(
                        "${{{raw_name}}} is not a reference; write ${{book::line[\"column\"]}}, with | and a format's name before the }} to spell it"
                    ),
                    origin.clone(),
                    "books",
                )
            })?
    } else if !field_pattern().is_match(raw_name) {
        return Err(error(
            format!("${{{raw_name}}} is not a field name"),
            origin.clone(),
            topic,
        ));
    } else {
        raw_name.to_string()
    };

    if let Some(problem) = field_problem(&name) {
        return Err(error(problem, origin.clone(), topic));
    }
    Ok((name, close))
}

#[derive(Clone, Default)]
struct InlineState {
    bold: bool,
    italic: bool,
    link: Option<String>,
    styles: Vec<String>,
    properties: Option<TextProperties>,
    prop_id: Option<u64>,
}

struct PropRun {
    run: Run,
    prop_id: Option<u64>,
}

fn parse_inline(
    text: &str,
    offset: usize,
    origin: &Origin,
    context: &MarkupContext,
) -> Result<Vec<Run>, LoadError> {
    let mut runs = Vec::new();
    let mut position = 0usize;
    let mut next_prop_id = 0u64;
    parse_span(
        text,
        offset,
        &mut position,
        None,
        &InlineState::default(),
        &mut runs,
        origin,
        context,
        &mut next_prop_id,
    )?;
    Ok(merge_runs(runs))
}

#[allow(clippy::too_many_arguments)]
fn parse_span(
    text: &str,
    offset: usize,
    position: &mut usize,
    closer: Option<&str>,
    state: &InlineState,
    runs: &mut Vec<PropRun>,
    origin: &Origin,
    context: &MarkupContext,
    next_prop_id: &mut u64,
) -> Result<bool, LoadError> {
    let mut literal = Literal::default();

    let flush_literal = |literal: &mut Literal, runs: &mut Vec<PropRun>| {
        if !literal.is_empty() {
            runs.push(make_run(
                literal.text.clone(),
                state,
                origin,
                literal.sources.clone(),
                None,
            ));
            literal.clear();
        }
    };

    let escaped_marker_pos = if offset == 0 {
        escaped_marker(text)
    } else {
        None
    };

    while *position < text.len() {
        if let Some(closer_str) = closer {
            if text[*position..].starts_with(closer_str)
                && !(closer_str == "*"
                    && text[*position..].starts_with("**")
                    && !text[*position..].starts_with("***"))
            {
                flush_literal(&mut literal, runs);
                *position += closer_str.len();
                return Ok(true);
            }
        }

        let current = text[*position..].chars().next().unwrap();
        let ch_len = current.len_utf8();

        if current == '\\' && *position + 1 < text.len() {
            let next_ch = text[*position + 1..].chars().next().unwrap();
            if ESCAPABLE_CHARACTERS.contains(next_ch)
                || (offset == 0 && escaped_marker_pos == Some(*position))
            {
                let next_len = next_ch.len_utf8();
                literal.append(
                    next_ch,
                    offset + *position,
                    offset + *position + 1 + next_len,
                );
                *position += 1 + next_len;
                continue;
            }
        }

        if current == '$' && text[*position..].starts_with("${") {
            flush_literal(&mut literal, runs);
            let start = *position;
            let (field, close_pos) = read_field(text, *position, origin, &*context.field_problem)?;
            runs.push(make_run(
                String::new(),
                state,
                origin,
                vec![(offset + start, offset + close_pos + 1)],
                Some(field),
            ));
            *position = close_pos + 1;
            continue;
        }

        if current == '*' {
            let delimiter = if text[*position..].starts_with("**") {
                "**"
            } else {
                "*"
            };
            flush_literal(&mut literal, runs);
            let start_runs = runs.len();
            let mut inner = *position + delimiter.len();
            let mut nested = state.clone();
            if delimiter == "**" {
                nested.bold = true;
            } else {
                nested.italic = true;
            }
            if inner < text.len()
                && !text[inner..].starts_with(' ')
                && parse_span(
                    text,
                    offset,
                    &mut inner,
                    Some(delimiter),
                    &nested,
                    runs,
                    origin,
                    context,
                    next_prop_id,
                )?
            {
                *position = inner;
                continue;
            }
            runs.truncate(start_runs);
            for c in delimiter.chars() {
                literal.append(c, offset + *position, offset + *position + 1);
                *position += 1;
            }
            continue;
        }

        if current == '[' {
            if let Some(close) = matching_bracket(text, *position) {
                let bytes = text.as_bytes();
                if close + 1 < bytes.len() && (bytes[close + 1] == b'(' || bytes[close + 1] == b'{')
                {
                    let opener = bytes[close + 1] as char;
                    let end = if opener == '(' {
                        text[close + 2..].find(')').map(|rel| close + 2 + rel)
                    } else {
                        attributes_end(text, close + 2)
                    };
                    if let Some(end_pos) = end {
                        let inside = &text[close + 2..end_pos];
                        if opener == '(' && !Markup::web_link(inside.trim()) {
                            return Err(error(
                                format!("a link is http, https, or mailto, not {}", inside.trim()),
                                origin.clone(),
                                "text",
                            ));
                        }
                        let nested = if opener == '(' {
                            let mut next = state.clone();
                            next.link = Some(inside.trim().to_string());
                            next
                        } else {
                            attributes(inside, state, origin, context, next_prop_id)?
                        };
                        flush_literal(&mut literal, runs);
                        let content = &text[*position + 1..close];
                        let mut inner = 0usize;
                        parse_span(
                            content,
                            offset + *position + 1,
                            &mut inner,
                            None,
                            &nested,
                            runs,
                            origin,
                            context,
                            next_prop_id,
                        )?;
                        *position = end_pos + 1;
                        continue;
                    }
                }
            }
        }

        literal.append(current, offset + *position, offset + *position + ch_len);
        *position += ch_len;
    }

    flush_literal(&mut literal, runs);
    Ok(closer.is_none())
}

fn matching_bracket(text: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    let bytes = text.as_bytes();
    let mut pos = open;
    while pos < bytes.len() {
        if bytes[pos] == b'\\' {
            pos += 2;
            continue;
        }
        if bytes[pos] == b'[' {
            depth += 1;
        } else if bytes[pos] == b']' {
            depth -= 1;
            if depth == 0 {
                return Some(pos);
            }
        }
        pos += 1;
    }
    None
}

fn attributes_end(text: &str, start: usize) -> Option<usize> {
    let mut quoted = false;
    for (rel, b) in text[start..].bytes().enumerate() {
        if b == b'"' {
            quoted = !quoted;
        } else if b == b'}' && !quoted {
            return Some(start + rel);
        }
    }
    None
}

fn attributes(
    attrs_str: &str,
    state: &InlineState,
    origin: &Origin,
    context: &MarkupContext,
    next_prop_id: &mut u64,
) -> Result<InlineState, LoadError> {
    let mut styles = state.styles.clone();
    let mut properties = state.properties.clone().unwrap_or_default();
    let re = attribute_pattern();

    for caps in re.captures_iter(attrs_str) {
        if let Some(style_m) = caps.name("style") {
            let style = style_m.as_str();
            if !(context.is_style)(style) {
                return Err(error(format!("unknown style {style}"), origin.clone(), "styles"));
            }
            styles.push(style.to_string());
            continue;
        }
        let key = caps.name("key").unwrap().as_str();
        let value = caps
            .name("quoted")
            .or_else(|| caps.name("value"))
            .map(|m| m.as_str())
            .unwrap_or("");
        match key {
            "font" => properties.font = Some(value.to_string()),
            "size" => {
                let size = PlainNumber::try_parse(value)
                    .filter(|&s| s > 0.0)
                    .ok_or_else(|| {
                        error(
                            format!("span size must be a number of points: {value}"),
                            origin.clone(),
                            "text",
                        )
                    })?;
                properties.size = Some(size);
            }
            "color" => {
                let color = Color::parse(
                    value,
                    |n| (context.is_named_color)(n),
                    |problem| error(problem, origin.clone(), "colors"),
                )?;
                properties.color = Some(color);
            }
            "underline" => {
                let flag = match value {
                    "true" => true,
                    "false" => false,
                    _ => {
                        return Err(error(
                            "span underline must be true or false",
                            origin.clone(),
                            "text",
                        ));
                    }
                };
                properties.underline = Some(flag);
            }
            "bold" | "italic" => {
                return Err(error(
                    format!("{key} is not a span attribute; write **bold** or *italic* around the span"),
                    origin.clone(),
                    "text",
                ));
            }
            _ => {
                return Err(error(
                    format!("unknown span attribute {key}; spans take font, size, color, and underline"),
                    origin.clone(),
                    "text",
                ));
            }
        }
        properties.origins.insert(key.to_string(), origin.clone());
    }

    let rest = re.replace_all(attrs_str, "");
    if !rest.trim().is_empty() {
        return Err(error(
            format!("cannot read span attributes {{{attrs_str}}}"),
            origin.clone(),
            "text",
        ));
    }

    let (properties, prop_id) = if properties.is_empty() {
        (None, None)
    } else {
        *next_prop_id += 1;
        (Some(properties), Some(*next_prop_id))
    };

    Ok(InlineState {
        bold: state.bold,
        italic: state.italic,
        link: state.link.clone(),
        styles,
        properties,
        prop_id,
    })
}

fn make_run(
    text: String,
    state: &InlineState,
    origin: &Origin,
    sources: Vec<(usize, usize)>,
    field: Option<String>,
) -> PropRun {
    PropRun {
        run: Run {
            text,
            field,
            sources,
            bold: if state.bold { Some(true) } else { None },
            italic: if state.italic { Some(true) } else { None },
            link: state.link.clone(),
            styles: if state.styles.is_empty() {
                None
            } else {
                Some(state.styles.clone())
            },
            properties: state.properties.clone(),
            origin: origin.clone(),
        },
        prop_id: state.prop_id,
    }
}

fn merge_runs(runs: Vec<PropRun>) -> Vec<Run> {
    let mut merged: Vec<PropRun> = Vec::new();
    for item in runs {
        if let Some(prev) = merged.last_mut() {
            if item.run.field.is_none()
                && prev.run.field.is_none()
                && same_formatting(prev, &item)
            {
                prev.run.text.push_str(&item.run.text);
                prev.run.sources.extend(item.run.sources);
                continue;
            }
        }
        merged.push(item);
    }
    merged.into_iter().map(|item| item.run).collect()
}

fn same_formatting(left: &PropRun, right: &PropRun) -> bool {
    left.run.bold == right.run.bold
        && left.run.italic == right.run.italic
        && left.run.link == right.run.link
        && left.prop_id == right.prop_id
        && left.run.styles == right.run.styles
}

fn style_line_pattern() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^\s*\{\.(?P<name>[A-Za-z][A-Za-z0-9_-]*)\}\s*$").expect("valid regex")
    })
}

fn item_pattern() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^(?P<indent> *)(?:- |(?P<number>[0-9]{1,9})\. )(?P<content>.*)$")
            .expect("valid regex")
    })
}

fn escaped_marker_pattern() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^ *(?:\\-|[0-9]{1,9}\\\.) ").expect("valid regex"))
}

fn field_pattern() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[A-Za-z_][A-Za-z0-9_]*$").expect("valid regex"))
}

fn attribute_pattern() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r#"\.(?P<style>[A-Za-z][A-Za-z0-9_-]*)|(?P<key>[a-z_]+)=(?:"(?P<quoted>[^"]*)"|(?P<value>[^\s"]+))"#,
        )
        .expect("valid regex")
    })
}
