use regex::Regex;
use saphyr_parser::{Event, Parser, ScalarStyle as SaphyrScalarStyle, Span, SpannedEventReceiver};
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fs::OpenOptions;
use std::io::Read;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use crate::files::{DiskFiles, FileSystem, full_path, relative_path};

/// Where a value was written: the file as shown to the reader, its line and column, and the key path.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Origin {
    pub file: String,
    pub line: usize,
    pub column: usize,
    pub path: String,
    /// The value exactly as written, which a mouse edit expects to find again before replacing it; None for
    /// what YAML didn't write, such as a CSV cell.
    pub source: Option<String>,
}

impl Origin {
    pub fn new(file: impl Into<String>, line: usize, column: usize) -> Self {
        Self {
            file: file.into(),
            line,
            column,
            path: String::new(),
            source: None,
        }
    }

    pub fn with_path(file: impl Into<String>, line: usize, column: usize, path: impl Into<String>) -> Self {
        Self {
            file: file.into(),
            line,
            column,
            path: path.into(),
            source: None,
        }
    }

    pub fn at(&self, path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            ..self.clone()
        }
    }
}

impl fmt::Display for Origin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.path.is_empty() {
            write!(f, "{}:{}", self.file, self.line)
        } else {
            write!(f, "{}:{} {}", self.file, self.line, self.path)
        }
    }
}

/// A problem in the source files, naming the file, the line, and the docs topic that explains the fix.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{} in {}:{}; see pintura --docs {}", .problem, .origin.file, .origin.line, .topic)]
pub struct LoadError {
    pub problem: String,
    pub origin: Origin,
    pub topic: String,
}

impl LoadError {
    pub fn new(problem: impl Into<String>, origin: Origin, topic: impl Into<String>) -> Self {
        Self {
            problem: problem.into(),
            origin,
            topic: topic.into(),
        }
    }
}

/// A number as the files write one: digits with a point and an exponent at most, and finite.
pub struct PlainNumber;

impl PlainNumber {
    pub fn try_parse(text: &str) -> Option<f64> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return None;
        }
        let value: f64 = trimmed.parse().ok()?;
        if value.is_finite() {
            Some(value)
        } else {
            None
        }
    }
}

/// A source file: its full path, and the path errors and provenance show, relative to the working folder
/// unless the full path is shorter.
#[derive(Clone)]
pub struct SourceFile {
    pub full_path: String,
    pub display: String,
    pub text: String,
    pub files: Arc<dyn FileSystem>,
}

impl fmt::Debug for SourceFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SourceFile")
            .field("full_path", &self.full_path)
            .field("display", &self.display)
            .field("text_len", &self.text.len())
            .finish()
    }
}

impl SourceFile {
    pub fn new(full_path: impl Into<String>, display: impl Into<String>) -> Self {
        Self {
            full_path: full_path.into(),
            display: display.into(),
            text: String::new(),
            files: Arc::new(DiskFiles),
        }
    }

    pub fn for_path(
        full: impl AsRef<Path>,
        display_base: impl AsRef<Path>,
        files: Option<Arc<dyn FileSystem>>,
    ) -> Self {
        let full_buf = full_path(full.as_ref());
        let base_buf = full_path(display_base.as_ref());
        let full_str = full_buf.to_string_lossy().into_owned();
        let relative = relative_path(&base_buf, &full_buf);
        let shown = if relative.len() <= full_str.len() {
            relative
        } else {
            full_str.clone()
        };
        Self {
            full_path: full_str,
            display: shown.replace('\\', "/"),
            text: String::new(),
            files: files.unwrap_or_else(|| Arc::new(DiskFiles)),
        }
    }

    pub fn with_text(&self, text: impl Into<String>) -> Self {
        Self {
            full_path: self.full_path.clone(),
            display: self.display.clone(),
            text: text.into(),
            files: Arc::clone(&self.files),
        }
    }

    pub fn load(&self, topic: &str) -> Result<Node, LoadError> {
        let text = self.read_text(topic)?;
        self.load_text(text, topic)
    }

    pub fn load_text(&self, text: impl Into<String>, topic: &str) -> Result<Node, LoadError> {
        let text = text.into();
        let root = parse_yaml_document(&text).map_err(|err| {
            let line = err.line;
            let hint = if flow_value_near(&text, line) {
                "; quote text starting with [ or {, or write it as a block scalar (|)"
            } else {
                ""
            };
            LoadError::new(
                format!("invalid YAML ({}){}", err.problem.trim_end_matches('.'), hint),
                Origin::new(&self.display, line, err.column),
                topic,
            )
        })?;
        let file = self.with_text(text);
        Ok(Node::new(root, file, "", topic))
    }

    pub fn read_text(&self, topic: &str) -> Result<String, LoadError> {
        if !self.files.is_disk() {
            return if self.files.exists(Path::new(&self.full_path)) {
                self.files
                    .read_all_text(Path::new(&self.full_path))
                    .map_err(|err| {
                        LoadError::new(
                            format!("can't read the file ({})", err.to_string().trim_end_matches('.')),
                            Origin::new(&self.display, 1, 1),
                            topic,
                        )
                    })
            } else {
                Err(LoadError::new(
                    "file not found",
                    Origin::new(&self.display, 1, 1),
                    topic,
                ))
            };
        }

        match OpenOptions::new().read(true).open(&self.full_path) {
            Ok(mut file) => {
                let mut bytes = Vec::new();
                if let Err(err) = file.read_to_end(&mut bytes) {
                    return Err(map_io_error(err, &self.display, topic));
                }
                let stripped = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
                String::from_utf8(stripped.to_vec()).map_err(|err| {
                    LoadError::new(
                        format!("can't read the file ({err})"),
                        Origin::new(&self.display, 1, 1),
                        topic,
                    )
                })
            }
            Err(err) => Err(map_io_error(err, &self.display, topic)),
        }
    }
}

fn map_io_error(err: std::io::Error, display: &str, topic: &str) -> LoadError {
    let origin = Origin::new(display, 1, 1);
    match err.kind() {
        std::io::ErrorKind::NotFound => LoadError::new("file not found", origin, topic),
        std::io::ErrorKind::PermissionDenied => {
            LoadError::new("can't read the file: permission denied", origin, topic)
        }
        _ => LoadError::new(
            format!("can't read the file ({})", err.to_string().trim_end_matches('.')),
            origin,
            topic,
        ),
    }
}

fn flow_value_near(text: &str, line: usize) -> bool {
    static FLOW_VALUE_RE: OnceLock<Regex> = OnceLock::new();
    let re = FLOW_VALUE_RE.get_or_init(|| {
        Regex::new(r"^\s*(-\s+)?[A-Za-z_][\w-]*:\s+[\[{].*[\]}]\S").expect("valid regex")
    });
    let lines: Vec<&str> = text.split('\n').collect();
    for (idx, line_str) in lines.iter().enumerate() {
        if idx + 2 == line || idx + 1 == line {
            if re.is_match(line_str) {
                return true;
            }
        }
    }
    false
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScalarStyle {
    Plain,
    SingleQuoted,
    DoubleQuoted,
    Literal,
    Folded,
}

impl From<SaphyrScalarStyle> for ScalarStyle {
    fn from(value: SaphyrScalarStyle) -> Self {
        match value {
            SaphyrScalarStyle::Plain => Self::Plain,
            SaphyrScalarStyle::SingleQuoted => Self::SingleQuoted,
            SaphyrScalarStyle::DoubleQuoted => Self::DoubleQuoted,
            SaphyrScalarStyle::Literal => Self::Literal,
            SaphyrScalarStyle::Folded => Self::Folded,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum YamlNode {
    Scalar {
        value: String,
        style: ScalarStyle,
        line: usize,
        column: usize,
        start_byte: usize,
        end_byte: usize,
    },
    Sequence {
        children: Vec<YamlNode>,
        flow: bool,
        line: usize,
        column: usize,
        start_byte: usize,
        end_byte: usize,
    },
    Mapping {
        children: Vec<(YamlNode, YamlNode)>,
        flow: bool,
        line: usize,
        column: usize,
        start_byte: usize,
        end_byte: usize,
    },
}

impl YamlNode {
    pub fn empty_mapping() -> Self {
        Self::Mapping {
            children: Vec::new(),
            flow: false,
            line: 1,
            column: 1,
            start_byte: 0,
            end_byte: 0,
        }
    }

    pub fn line(&self) -> usize {
        match self {
            Self::Scalar { line, .. }
            | Self::Sequence { line, .. }
            | Self::Mapping { line, .. } => *line,
        }
    }

    pub fn column(&self) -> usize {
        match self {
            Self::Scalar { column, .. }
            | Self::Sequence { column, .. }
            | Self::Mapping { column, .. } => *column,
        }
    }

    pub fn start_byte(&self) -> usize {
        match self {
            Self::Scalar { start_byte, .. }
            | Self::Sequence { start_byte, .. }
            | Self::Mapping { start_byte, .. } => *start_byte,
        }
    }

    pub fn end_byte(&self) -> usize {
        match self {
            Self::Scalar { end_byte, .. }
            | Self::Sequence { end_byte, .. }
            | Self::Mapping { end_byte, .. } => *end_byte,
        }
    }

    pub fn extent(&self) -> (usize, usize) {
        (self.start_byte(), self.end_byte())
    }

    pub fn span<'a>(&self, text: &'a str) -> &'a str {
        let (start, end) = self.extent();
        if start < end && end <= text.len() {
            &text[start..end]
        } else {
            ""
        }
    }

    fn display_key(&self) -> String {
        match self {
            Self::Scalar { value, .. } => value.clone(),
            Self::Sequence { children, .. } => {
                let items: Vec<String> = children.iter().map(|c| c.display_key()).collect();
                format!("[{}]", items.join(", "))
            }
            Self::Mapping { children, .. } => {
                let items: Vec<String> = children
                    .iter()
                    .map(|(k, v)| format!("{}: {}", k.display_key(), v.display_key()))
                    .collect();
                format!("{{{}}}", items.join(", "))
            }
        }
    }
}

struct ParseErr {
    problem: String,
    line: usize,
    column: usize,
}

enum Frame {
    Sequence {
        children: Vec<YamlNode>,
        flow: bool,
        anchor: usize,
        line: usize,
        column: usize,
        start_byte: usize,
    },
    Mapping {
        children: Vec<(YamlNode, YamlNode)>,
        seen_keys: HashSet<String>,
        pending_key: Option<YamlNode>,
        flow: bool,
        anchor: usize,
        line: usize,
        column: usize,
        start_byte: usize,
    },
}

struct TreeBuilder<'a> {
    text: &'a str,
    char_to_byte: Vec<usize>,
    stack: Vec<Frame>,
    anchors: HashMap<usize, YamlNode>,
    documents: Vec<(YamlNode, bool)>,
    in_document: bool,
    error: Option<ParseErr>,
}

impl<'a> TreeBuilder<'a> {
    fn new(text: &'a str) -> Self {
        let mut char_to_byte = Vec::with_capacity(text.len() + 1);
        for (byte_idx, _) in text.char_indices() {
            char_to_byte.push(byte_idx);
        }
        char_to_byte.push(text.len());
        Self {
            text,
            char_to_byte,
            stack: Vec::new(),
            anchors: HashMap::new(),
            documents: Vec::new(),
            in_document: false,
            error: None,
        }
    }

    fn byte_at(&self, char_idx: usize) -> usize {
        self.char_to_byte
            .get(char_idx)
            .copied()
            .unwrap_or(self.text.len())
    }

    fn push_node(&mut self, node: YamlNode, anchor: usize) {
        if anchor > 0 {
            self.anchors.insert(anchor, node.clone());
        }
        match self.stack.last_mut() {
            Some(Frame::Sequence { children, .. }) => children.push(node),
            Some(Frame::Mapping {
                children,
                seen_keys,
                pending_key,
                ..
            }) => {
                if let Some(key) = pending_key.take() {
                    children.push((key, node));
                } else {
                    let key_str = node.display_key();
                    if !seen_keys.insert(key_str.clone()) && self.error.is_none() {
                        self.error = Some(ParseErr {
                            problem: format!("Duplicate key {key_str}"),
                            line: node.line(),
                            column: node.column(),
                        });
                    }
                    *pending_key = Some(node);
                }
            }
            None => {
                self.documents.push((node, false));
            }
        }
    }

    fn find_close(&self, after: usize, close_byte: u8) -> usize {
        let from = after.min(self.text.len());
        match self.text.as_bytes()[from..]
            .iter()
            .position(|&b| b == close_byte)
        {
            Some(offset) => from + offset + 1,
            None => after,
        }
    }
}

impl<'input, 'a> SpannedEventReceiver<'input> for TreeBuilder<'a> {
    fn on_event(&mut self, ev: Event<'input>, span: Span) {
        if !self.in_document {
            if let Event::DocumentStart(_) = ev {
                self.in_document = true;
            }
            return;
        }
        if !self.documents.is_empty() && self.stack.is_empty() {
            return;
        }
        match ev {
            Event::DocumentEnd | Event::StreamEnd => {
                self.in_document = false;
            }
            Event::Alias(id) => {
                if let Some(node) = self.anchors.get(&id).cloned() {
                    self.push_node(node, 0);
                }
            }
            Event::Scalar(val, style, anchor, _tag) => {
                let mut start_byte = self.byte_at(span.start.index());
                let mut end_byte = self.byte_at(span.end.index());
                let mut line = span.start.line();
                let mut column = span.start.col() + 1;
                let style = ScalarStyle::from(style);

                if matches!(style, ScalarStyle::Literal | ScalarStyle::Folded) {
                    (start_byte, end_byte, line, column) =
                        adjust_block_scalar_span(self.text, start_byte, end_byte);
                }

                // saphyr-parser 0.0.6 emits Event::Scalar("~", Plain) for omitted/empty values.
                // Preserve an explicit "~" in the source, and turn synthetic empty scalars into "".
                let synthetic_empty = style == ScalarStyle::Plain
                    && val.as_ref() == "~"
                    && self.text.get(start_byte..end_byte) != Some("~");

                if synthetic_empty && self.stack.is_empty() {
                    let node = YamlNode::empty_mapping();
                    self.documents.push((node, true));
                    return;
                }

                let (value, start_byte, end_byte) = if synthetic_empty {
                    let pos = if let Some(Frame::Mapping {
                        pending_key: Some(key),
                        ..
                    }) = self.stack.last()
                    {
                        let after_key = key.end_byte().min(self.text.len());
                        self.text[after_key..]
                            .find(':')
                            .map(|off| after_key + off + 1)
                            .unwrap_or(start_byte)
                    } else {
                        start_byte
                    };
                    (String::new(), pos, pos)
                } else {
                    (val.into_owned(), start_byte, end_byte)
                };

                let node = YamlNode::Scalar {
                    value,
                    style,
                    line,
                    column,
                    start_byte,
                    end_byte,
                };
                self.push_node(node, anchor);
            }
            Event::SequenceStart(anchor, _tag) => {
                let start_byte = self.byte_at(span.start.index());
                let flow = self.text.as_bytes().get(start_byte) == Some(&b'[');
                self.stack.push(Frame::Sequence {
                    children: Vec::new(),
                    flow,
                    anchor,
                    line: span.start.line(),
                    column: span.start.col() + 1,
                    start_byte,
                });
            }
            Event::SequenceEnd => {
                if let Some(Frame::Sequence {
                    children,
                    flow,
                    anchor,
                    line,
                    column,
                    start_byte,
                }) = self.stack.pop()
                {
                    let after = children
                        .last()
                        .map(YamlNode::end_byte)
                        .unwrap_or(start_byte + 1);
                    let end_byte = if flow {
                        self.find_close(after, b']')
                    } else {
                        after
                    };
                    let node = YamlNode::Sequence {
                        children,
                        flow,
                        line,
                        column,
                        start_byte,
                        end_byte,
                    };
                    self.push_node(node, anchor);
                }
            }
            Event::MappingStart(anchor, _tag) => {
                let start_byte = self.byte_at(span.start.index());
                let flow = self.text.as_bytes().get(start_byte) == Some(&b'{');
                self.stack.push(Frame::Mapping {
                    children: Vec::new(),
                    seen_keys: HashSet::new(),
                    pending_key: None,
                    flow,
                    anchor,
                    line: span.start.line(),
                    column: span.start.col() + 1,
                    start_byte,
                });
            }
            Event::MappingEnd => {
                if let Some(Frame::Mapping {
                    children,
                    seen_keys: _,
                    pending_key: _,
                    flow,
                    anchor,
                    line,
                    column,
                    start_byte,
                }) = self.stack.pop()
                {
                    let after = children
                        .last()
                        .map(|(_, v)| v.end_byte())
                        .unwrap_or(start_byte + 1);
                    let end_byte = if flow {
                        self.find_close(after, b'}')
                    } else {
                        after
                    };
                    let node = YamlNode::Mapping {
                        children,
                        flow,
                        line,
                        column,
                        start_byte,
                        end_byte,
                    };
                    self.push_node(node, anchor);
                }
            }
            _ => {}
        }
    }
}

pub fn parse_raw_yaml(text: &str) -> Result<YamlNode, String> {
    parse_yaml_document(text).map_err(|err| err.problem)
}

fn parse_yaml_document(text: &str) -> Result<YamlNode, ParseErr> {
    let mut parser = Parser::new_from_str(text);
    let mut builder = TreeBuilder::new(text);
    if let Err(err) = parser.load(&mut builder, false) {
        if let Some(dup) = builder.error {
            return Err(dup);
        }
        return Err(ParseErr {
            problem: err.info().to_string(),
            line: err.marker().line(),
            column: err.marker().col() + 1,
        });
    }
    if let Some(err) = builder.error {
        return Err(err);
    }
    Ok(builder
        .documents
        .into_iter()
        .next()
        .map(|(node, _)| node)
        .unwrap_or_else(YamlNode::empty_mapping))
}

/// A YAML node with its file, key path, and the docs topic an error about it should point to.
#[derive(Debug, Clone)]
pub struct Node {
    pub yaml: YamlNode,
    pub file: SourceFile,
    pub path: String,
    pub topic: String,
}

impl Node {
    pub fn new(
        yaml: YamlNode,
        file: SourceFile,
        path: impl Into<String>,
        topic: impl Into<String>,
    ) -> Self {
        Self {
            yaml,
            file,
            path: path.into(),
            topic: topic.into(),
        }
    }

    pub fn origin(&self) -> Origin {
        Origin {
            file: self.file.display.clone(),
            line: self.yaml.line(),
            column: self.yaml.column(),
            path: self.path.clone(),
            source: Some(self.span().to_string()),
        }
    }

    pub fn span(&self) -> &str {
        self.yaml.span(&self.file.text)
    }

    pub fn extent(&self) -> (usize, usize) {
        self.yaml.extent()
    }

    pub fn is_scalar(&self) -> bool {
        matches!(self.yaml, YamlNode::Scalar { .. })
    }

    pub fn is_map(&self) -> bool {
        matches!(self.yaml, YamlNode::Mapping { .. })
    }

    pub fn is_list(&self) -> bool {
        matches!(self.yaml, YamlNode::Sequence { .. })
    }

    pub fn is_none(&self) -> bool {
        matches!(
            &self.yaml,
            YamlNode::Scalar {
                value,
                style: ScalarStyle::Plain,
                ..
            } if value == "none"
        )
    }

    /// A literal or folded block scalar, whose text starts on the line after its key.
    pub fn is_block(&self) -> bool {
        matches!(
            self.yaml,
            YamlNode::Scalar {
                style: ScalarStyle::Literal | ScalarStyle::Folded,
                ..
            }
        )
    }

    pub fn with_topic(&self, topic: impl Into<String>) -> Self {
        Self {
            yaml: self.yaml.clone(),
            file: self.file.clone(),
            path: self.path.clone(),
            topic: topic.into(),
        }
    }

    pub fn with_path(&self, path: impl Into<String>) -> Self {
        Self {
            yaml: self.yaml.clone(),
            file: self.file.clone(),
            path: path.into(),
            topic: self.topic.clone(),
        }
    }

    pub fn error(&self, problem: impl Into<String>, topic: Option<&str>) -> LoadError {
        LoadError::new(
            problem,
            self.origin(),
            topic.unwrap_or(&self.topic),
        )
    }

    pub fn name(&self) -> String {
        if self.path.is_empty() {
            Path::new(&self.file.full_path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        } else {
            self.path.clone()
        }
    }

    pub fn as_map(&self) -> Result<MapNode, LoadError> {
        match &self.yaml {
            YamlNode::Mapping { children, .. } => Ok(MapNode::new(self.clone(), children.clone())),
            YamlNode::Scalar {
                value,
                style: ScalarStyle::Plain,
                ..
            } if value.is_empty() => Ok(MapNode::new(self.clone(), Vec::new())),
            _ => Err(self.error(format!("{} must be a map of keys", self.name()), None)),
        }
    }

    pub fn as_string(&self) -> Result<String, LoadError> {
        match &self.yaml {
            YamlNode::Scalar { value, .. } => Ok(value.clone()),
            YamlNode::Sequence { .. } => Err(self.error(
                format!(
                    "{} must be text; YAML read it as a list, so quote text starting with [ or {{, or write it as a block scalar (|)",
                    self.name()
                ),
                None,
            )),
            YamlNode::Mapping { .. } => Err(self.error(
                format!(
                    "{} must be text; YAML read it as a map, so quote text starting with [ or {{, or write it as a block scalar (|)",
                    self.name()
                ),
                None,
            )),
        }
    }

    pub fn as_number(&self) -> Result<f64, LoadError> {
        if let YamlNode::Scalar {
            value,
            style: ScalarStyle::Plain,
            ..
        } = &self.yaml
        {
            if let Some(number) = PlainNumber::try_parse(value) {
                return Ok(number);
            }
        }
        Err(self.error(
            format!("{} must be a number, in points where it is a length", self.name()),
            None,
        ))
    }

    pub fn as_integer(&self, min: i32, max: i32) -> Result<i32, LoadError> {
        let value = self.as_number()?;
        if value != value.floor() || value < (min as f64) || value > (max as f64) {
            let msg = if min == i32::MIN {
                format!("{} must be a whole number", self.name())
            } else {
                format!("{} must be a whole number from {min} to {max}", self.name())
            };
            return Err(self.error(msg, None));
        }
        Ok(value as i32)
    }

    pub fn as_whole_integer(&self) -> Result<i32, LoadError> {
        self.as_integer(i32::MIN, i32::MAX)
    }

    pub fn as_boolean(&self) -> Result<bool, LoadError> {
        match &self.yaml {
            YamlNode::Scalar {
                value,
                style: ScalarStyle::Plain,
                ..
            } if value == "true" => Ok(true),
            YamlNode::Scalar {
                value,
                style: ScalarStyle::Plain,
                ..
            } if value == "false" => Ok(false),
            _ => Err(self.error(format!("{} must be true or false", self.name()), None)),
        }
    }

    pub fn as_list(&self) -> Result<Vec<Node>, LoadError> {
        let YamlNode::Sequence { children, .. } = &self.yaml else {
            return Err(self.error(format!("{} must be a list", self.name()), None));
        };
        Ok(children
            .iter()
            .enumerate()
            .map(|(idx, child)| {
                Node::new(
                    child.clone(),
                    self.file.clone(),
                    format!("{}[{}]", self.path, idx + 1),
                    self.topic.clone(),
                )
            })
            .collect())
    }

    pub fn as_numbers(&self, count: usize, shape: &str) -> Result<Vec<f64>, LoadError> {
        let YamlNode::Sequence { children, .. } = &self.yaml else {
            return Err(self.error(format!("{} must be {shape}", self.name()), None));
        };
        if children.len() != count {
            return Err(self.error(format!("{} must be {shape}", self.name()), None));
        }
        self.as_list()?
            .into_iter()
            .map(|child| child.as_number())
            .collect()
    }

    pub fn as_choice(&self, choices: &[&str]) -> Result<String, LoadError> {
        let value = if self.is_scalar() {
            self.as_string()?
        } else {
            String::new()
        };
        if !choices.iter().any(|&c| c == value) {
            return Err(self.error(
                format!("{} must be one of {}", self.name(), choices.join(", ")),
                None,
            ));
        }
        Ok(value)
    }
}

/// A YAML map read key by key. Keys never taken are unknown, and `done()` rejects the first.
#[derive(Debug, Clone)]
pub struct MapNode {
    node: Node,
    entries: Vec<(String, YamlNode, YamlNode)>,
    taken: HashSet<String>,
}

impl MapNode {
    pub fn new(node: Node, children: Vec<(YamlNode, YamlNode)>) -> Self {
        let entries = children
            .into_iter()
            .map(|(k, v)| (k.display_key(), k, v))
            .collect();
        Self {
            node,
            entries,
            taken: HashSet::new(),
        }
    }

    pub fn node(&self) -> &Node {
        &self.node
    }

    pub fn origin(&self) -> Origin {
        self.node.origin()
    }

    pub fn has(&self, key: &str) -> bool {
        self.entries.iter().any(|(k, _, _)| k == key)
    }

    pub fn take(&mut self, key: &str) -> Option<Node> {
        for (k, _, v) in &self.entries {
            if k == key {
                self.taken.insert(key.to_string());
                return Some(self.child(key, v.clone()));
            }
        }
        None
    }

    pub fn require(&mut self, key: &str) -> Result<Node, LoadError> {
        self.take(key)
            .ok_or_else(|| self.node.error(format!("{} needs {key}", self.node.name()), None))
    }

    /// Every entry, for maps whose keys are names the author chooses, such as areas or styles.
    pub fn entries(&mut self) -> Vec<(String, Node)> {
        let mut out = Vec::with_capacity(self.entries.len());
        for (k, _, v) in &self.entries {
            self.taken.insert(k.clone());
            out.push((k.clone(), self.child(k, v.clone())));
        }
        out
    }

    pub fn raw_entries(&self) -> &[(String, YamlNode, YamlNode)] {
        &self.entries
    }

    pub fn done(&self) -> Result<(), LoadError> {
        for (k, key_node, _) in &self.entries {
            if !self.taken.contains(k) {
                let origin = Origin::new(&self.node.file.display, key_node.line(), key_node.column());
                return Err(LoadError::new(
                    format!("unknown key {k}"),
                    origin,
                    &self.node.topic,
                ));
            }
        }
        Ok(())
    }

    fn child(&self, key: &str, value: YamlNode) -> Node {
        let path = if self.node.path.is_empty() {
            key.to_string()
        } else {
            format!("{}.{key}", self.node.path)
        };
        Node::new(value, self.node.file.clone(), path, self.node.topic.clone())
    }
}

/// Start byte index of the line containing `byte_idx` (or the line ending before `byte_idx`).
pub fn line_start(text: &str, byte_idx: usize) -> usize {
    if byte_idx == 0 {
        return 0;
    }
    let search_end = byte_idx.min(text.len());
    match text[..search_end].rfind('\n') {
        Some(pos) => pos + 1,
        None => 0,
    }
}

fn adjust_block_scalar_span(
    text: &str,
    orig_start: usize,
    orig_end: usize,
) -> (usize, usize, usize, usize) {
    let start_byte = if matches!(text.as_bytes().get(orig_start), Some(b'|' | b'>')) {
        orig_start
    } else {
        let mut cursor = line_start(text, orig_start);
        let mut found = None;
        while cursor > 0 {
            let prev_nl = cursor - 1;
            let prev_start = line_start(text, prev_nl);
            let line_slice = text[prev_start..prev_nl].trim_end_matches('\r');
            if !line_slice.trim().is_empty() {
                if let Some(rel) = find_block_indicator_on_line(line_slice) {
                    found = Some(prev_start + rel);
                }
                break;
            }
            cursor = prev_start;
        }
        found.unwrap_or(orig_start)
    };

    let mut end_byte = orig_end.max(start_byte);
    if end_byte > start_byte {
        if let Some(rel_nl) = text[start_byte..end_byte].rfind('\n') {
            let after_nl = start_byte + rel_nl + 1;
            if !text[after_nl..end_byte].is_empty()
                && text[after_nl..end_byte].bytes().all(|b| b == b' ')
            {
                end_byte = after_nl;
            }
        }
    }

    let line = text[..start_byte].bytes().filter(|&b| b == b'\n').count() + 1;
    let ls = line_start(text, start_byte);
    let column = text[ls..start_byte].chars().count() + 1;
    (start_byte, end_byte, line, column)
}

fn find_block_indicator_on_line(line: &str) -> Option<usize> {
    let bytes = line.as_bytes();
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let mut code_end = line.len();

    for (idx, &b) in bytes.iter().enumerate() {
        if in_double {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_double = false;
            }
        } else if in_single {
            if b == b'\'' {
                in_single = false;
            }
        } else {
            match b {
                b'"' => in_double = true,
                b'\'' => in_single = true,
                b'#' if idx == 0 || bytes[idx - 1] == b' ' || bytes[idx - 1] == b'\t' => {
                    code_end = idx;
                    break;
                }
                _ => {}
            }
        }
    }

    let mut pos = code_end;
    while pos > 0 && matches!(bytes[pos - 1], b' ' | b'\t') {
        pos -= 1;
    }
    for _ in 0..2 {
        if pos > 0 && matches!(bytes[pos - 1], b'+' | b'-' | b'1'..=b'9') {
            pos -= 1;
        } else {
            break;
        }
    }
    if pos > 0 && matches!(bytes[pos - 1], b'|' | b'>') {
        Some(pos - 1)
    } else {
        None
    }
}
