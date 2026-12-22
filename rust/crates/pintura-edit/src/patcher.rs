use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fmt;
use std::path::Path;
use std::sync::OnceLock;

use pintura_model::{
    Comment, Markup, MarkupContext, Origin, Paragraph, ScalarStyle, YamlNode, YamlWriter,
    parse_raw_yaml,
};

use crate::transaction::{FileTransaction, files_gate};

/// A mouse edit the patcher refused. A conflict means the file no longer holds what the page drew,
/// so the page redraws from it; otherwise the edit is one for an agent or a text editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchError {
    pub message: String,
    pub conflict: bool,
}

impl PatchError {
    pub fn new(message: impl Into<String>, conflict: bool) -> Self {
        Self {
            message: message.into(),
            conflict,
        }
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self::new(message, true)
    }

    pub fn refused(message: impl Into<String>) -> Self {
        Self::new(message, false)
    }
}

impl fmt::Display for PatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for PatchError {}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValueEdit {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub numbers: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paragraphs: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restore: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub delete: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formats: Option<Vec<TextFormat>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fields: Option<Vec<String>>,
}

fn is_false(v: &bool) -> bool {
    !*v
}

impl ValueEdit {
    pub fn new(path: impl Into<String>, source: Option<String>) -> Self {
        Self {
            path: path.into(),
            source,
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextFormat {
    pub mark: String,
    pub on: bool,
    pub ranges: Vec<FormatRange>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FormatRange {
    pub paragraph: i32,
    pub start: i32,
    pub end: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Patched {
    pub text: String,
    pub undo: Vec<ValueEdit>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slide: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pick: Option<String>,
}

impl ListEntry {
    pub fn slide(stem: impl Into<String>) -> Self {
        Self {
            slide: Some(stem.into()),
            section: None,
            pick: None,
        }
    }

    pub fn section(name: impl Into<String>) -> Self {
        Self {
            slide: None,
            section: Some(name.into()),
            pick: None,
        }
    }

    pub fn pick(id: impl Into<String>) -> Self {
        Self {
            slide: None,
            section: None,
            pick: Some(id.into()),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlideMove {
    pub slide: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<ListEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<ListEntry>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub delete: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restore: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comments: Option<Vec<Comment>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pick: Option<String>,
}

/// Writes `patched` with CRLF wherever `original` used only CRLF, as a Windows checkout does,
/// since the edits insert plain line feeds.
pub fn keep_line_endings(original: &str, patched: &str) -> String {
    if original.contains("\r\n") && !has_lone_lf(original) {
        replace_lone_lf(patched)
    } else {
        patched.to_string()
    }
}

fn has_lone_lf(s: &str) -> bool {
    let bytes = s.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'\n' && (i == 0 || bytes[i - 1] != b'\r') {
            return true;
        }
    }
    false
}

fn replace_lone_lf(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len() + 16);
    let mut last = 0usize;
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'\n' && (i == 0 || bytes[i - 1] != b'\r') {
            out.push_str(&s[last..i]);
            out.push_str("\r\n");
            last = i + 1;
        }
    }
    out.push_str(&s[last..]);
    out
}

const KEY_ORDER: &[&str] = &[
    "id",
    "shape",
    "line",
    "arc",
    "direction",
    "adjust",
    "frame",
    "style",
    "fill",
    "stroke",
    "shadow",
    "align",
    "valign",
];

pub struct Patcher;

impl Patcher {
    /// Stands for a field in a paragraph's text, which an edit keeps as written unless it types over it.
    pub const FIELD_MARK: char = '\u{FFFC}';

    pub fn apply_to_file(
        path: &Path,
        edits: &[ValueEdit],
        context: &MarkupContext,
        transaction: Option<&mut FileTransaction>,
    ) -> Result<Vec<ValueEdit>, PatchError> {
        Self::rewrite(path, transaction, |text| {
            let patched = Self::apply(text, edits, context)?;
            Ok((patched.text, patched.undo))
        })
    }

    pub fn move_in_file(
        path: &Path,
        slide_move: &SlideMove,
        transaction: Option<&mut FileTransaction>,
    ) -> Result<Option<SlideMove>, PatchError> {
        Self::rewrite(path, transaction, |text| Self::move_slide(text, slide_move))
    }

    fn rewrite<T, F>(
        path: &Path,
        transaction: Option<&mut FileTransaction>,
        patch: F,
    ) -> Result<T, PatchError>
    where
        F: FnOnce(&str) -> Result<(String, T), PatchError>,
    {
        let _guard = transaction
            .is_none()
            .then(|| files_gate().lock().unwrap_or_else(|e| e.into_inner()));
        let mut owned_tx = FileTransaction::new();
        let files = match transaction {
            Some(tx) => tx,
            None => &mut owned_tx,
        };
        let text = files
            .read(path)
            .map_err(|err| PatchError::refused(err.to_string()))?
            .ok_or_else(|| {
                PatchError::refused(format!("Could not find file '{}'.", path.display()))
            })?;
        let (patched, undo) = patch(&text)?;
        files.write(path, Some(&patched), "the edit")?;
        Ok(undo)
    }

    /// Each edit's undo restores the smallest node it changed: the value itself, or the map or
    /// shorthand title a new key went into, so undoing leaves the file as it was around whatever
    /// an agent changed elsewhere.
    pub fn apply(
        text: &str,
        edits: &[ValueEdit],
        context: &MarkupContext,
    ) -> Result<Patched, PatchError> {
        let mut text = text.to_string();
        let mut undo: Vec<ValueEdit> = Vec::new();
        for edit in edits {
            if edit.path.is_empty() {
                if edit.source.as_deref() != Some(text.as_str()) || edit.restore.is_none() {
                    return Err(conflict(edit));
                }
                let restored = edit.restore.clone().unwrap();
                undo.insert(
                    0,
                    ValueEdit {
                        path: String::new(),
                        source: Some(restored.clone()),
                        restore: Some(text),
                        ..Default::default()
                    },
                );
                text = restored;
                continue;
            }
            if edit.delete {
                let (next_text, restore) = Self::delete(&text, edit)?;
                text = next_text;
                undo.insert(0, restore);
                continue;
            }
            if edit.restore.is_some()
                && edit.source.is_none()
                && edit.path.starts_with("elements.")
            {
                text = Self::insert(&text, edit)?;
                let src = Self::source_at(&text, &edit.path)?;
                undo.insert(
                    0,
                    ValueEdit {
                        path: edit.path.clone(),
                        source: src,
                        delete: true,
                        ..Default::default()
                    },
                );
                continue;
            }
            let anchor = existing(&parse_yaml(&text)?, &edit.path);
            let before = Self::source_at(&text, &anchor)?;
            text = if edit.numbers.is_some() {
                Self::numbers(&text, edit)?
            } else if edit.paragraphs.is_some() {
                Self::text(&text, edit, context)?
            } else if edit.value.is_some() {
                Self::scalar(&text, edit)?
            } else if edit.restore.is_some() {
                Self::restore(&text, edit)?
            } else {
                return Err(PatchError::refused(format!(
                    "the edit to {} carries no value",
                    edit.path
                )));
            };
            let after = Self::source_at(&text, &anchor)?;
            if let (Some(b), Some(a)) = (before, after) {
                if b != a {
                    undo.insert(
                        0,
                        ValueEdit {
                            path: anchor,
                            source: Some(a),
                            restore: Some(b),
                            ..Default::default()
                        },
                    );
                }
            }
        }
        Ok(Patched { text, undo })
    }

    /// The edits that write the node at `path`, or the whole file without one, as `original` has it.
    pub fn revert(
        text: &str,
        original: &str,
        path: Option<&str>,
    ) -> Result<Vec<ValueEdit>, PatchError> {
        let Some(path) = path else {
            return if text == original {
                Ok(Vec::new())
            } else {
                Ok(vec![ValueEdit {
                    path: String::new(),
                    source: Some(text.to_string()),
                    restore: Some(original.to_string()),
                    ..Default::default()
                }])
            };
        };
        let root = parse_yaml(text)?;
        let earlier = parse_yaml(original)?;
        let now = locate(&root, path).node;
        let was = locate(&earlier, path).node;
        let source = now.map(|n| n.span(text).to_string());
        if let (Some(was_node), Some(_)) = (was, now) {
            let restore = was_node.span(original).to_string();
            return if Some(restore.as_str()) == source.as_deref() {
                Ok(Vec::new())
            } else {
                Ok(vec![ValueEdit {
                    path: path.to_string(),
                    source,
                    restore: Some(restore),
                    ..Default::default()
                }])
            };
        }
        if was.is_none() && now.is_none() {
            return Ok(Vec::new());
        }
        let target = was.or(now).unwrap();
        let is_element =
            path.starts_with("elements.") && matches!(target, YamlNode::Mapping { .. });
        if !is_element {
            return Err(PatchError::refused(format!(
                "{path} was {} since, so this can't be undone here",
                if was.is_none() { "added" } else { "removed" }
            )));
        }
        if now.is_some() {
            return Ok(vec![ValueEdit {
                path: path.to_string(),
                source,
                delete: true,
                ..Default::default()
            }]);
        }
        let was_node = was.unwrap();
        let (start, end) = entry_lines(original, was_node)?;
        let lines = original[start..end].to_string();
        if let YamlNode::Mapping { children, .. } = &root {
            if let Some(YamlNode::Sequence { children: list, .. }) =
                map_value(children, "elements")
            {
                if list.is_empty() {
                    return Ok(vec![ValueEdit {
                        path: path.to_string(),
                        source: None,
                        restore: Some(format!("\n{}", lines.trim_end_matches(['\r', '\n']))),
                        ..Default::default()
                    }]);
                }
            }
        }
        let kept: HashSet<Option<String>> = ids(&root).into_iter().collect();
        let before = ids(&earlier);
        let was_id = node_id(was_node);
        let pos = before.iter().position(|id| *id == was_id).unwrap_or(0);
        let after = before[..pos]
            .iter()
            .rev()
            .find(|id| kept.contains(*id))
            .cloned()
            .flatten();
        Ok(vec![ValueEdit {
            path: path.to_string(),
            source: None,
            restore: Some(lines),
            after,
            ..Default::default()
        }])
    }

    /// The source at `path`, or `None` where the file has no such key.
    pub fn source_at(text: &str, path: &str) -> Result<Option<String>, PatchError> {
        let root = parse_yaml(text)?;
        Ok(locate(&root, path).node.map(|n| n.span(text).to_string()))
    }

    fn numbers(text: &str, edit: &ValueEdit) -> Result<String, PatchError> {
        let nums: Vec<f64> = edit
            .numbers
            .as_ref()
            .unwrap()
            .iter()
            .copied()
            .map(round_2)
            .collect();
        let rendered_nums: Vec<String> = nums.iter().map(|&n| format_number(n)).collect();
        let value = format!("[{}]", rendered_nums.join(", "));
        let root = parse_yaml(text)?;
        let located = locate(&root, &edit.path);

        let written = |candidate: &str| -> Result<bool, PatchError> {
            let parsed = parse_yaml(candidate)?;
            let found = locate(&parsed, &edit.path).node;
            Ok(match found {
                Some(YamlNode::Sequence { children, .. }) => {
                    children.len() == rendered_nums.len()
                        && children.iter().zip(&rendered_nums).all(|(child, expected)| {
                            matches!(child, YamlNode::Scalar { value: v, .. } if v == expected)
                        })
                }
                _ => false,
            })
        };

        if let Some(node) = located.node {
            expect(text, node, edit)?;
            if matches!(node, YamlNode::Sequence { flow: false, .. }) {
                return Err(PatchError::refused(format!(
                    "{} is a block list; write it as {value} to move it with the mouse",
                    edit.path
                )));
            }
            return first(edit, written, &[splice_node(text, node, &value)]);
        }
        add_missing(text, &root, edit, &[value], written)
    }

    fn scalar(text: &str, edit: &ValueEdit) -> Result<String, PatchError> {
        let root = parse_yaml(text)?;
        let value = edit.value.as_ref().unwrap();

        let written = |candidate: &str| -> Result<bool, PatchError> {
            let parsed = parse_yaml(candidate)?;
            Ok(matches!(
                locate(&parsed, &edit.path).node,
                Some(YamlNode::Scalar { value: w, .. }) if w == value
            ))
        };

        if let Some(node) = locate(&root, &edit.path).node {
            expect(text, node, edit)?;
            if !one_line(text, node) {
                return Err(PatchError::refused(format!(
                    "{} is written across lines, so it can't be changed here",
                    edit.path
                )));
            }
            return first(
                edit,
                written,
                &[
                    splice_node(text, node, value),
                    splice_node(text, node, &double_quoted(value)),
                ],
            );
        }
        add_missing(text, &root, edit, &[value.clone(), double_quoted(value)], written)
    }

    fn restore(text: &str, edit: &ValueEdit) -> Result<String, PatchError> {
        let root = parse_yaml(text)?;
        let Some(node) = locate(&root, &edit.path).node else {
            return Err(conflict(edit));
        };
        expect(text, node, edit)?;
        let (start, mut end) = node.extent();
        let restore_str = edit.restore.as_ref().unwrap();
        let was_block = matches!(
            node,
            YamlNode::Scalar {
                style: ScalarStyle::Literal | ScalarStyle::Folded,
                ..
            }
        );
        let becomes_block = restore_str.starts_with('|') || restore_str.starts_with('>');
        let check = |candidate: &str| -> Result<bool, PatchError> {
            Ok(Self::source_at(candidate, &edit.path)?.as_deref() == Some(restore_str.as_str()))
        };
        if was_block && !becomes_block {
            while end > start && matches!(text.as_bytes()[end - 1], b'\n' | b'\r') {
                end -= 1;
            }
            return first(edit, check, &[splice(text, start, end, restore_str)]);
        }
        let replacement = if becomes_block && !was_block {
            restore_str.trim_end_matches(['\n', '\r'])
        } else {
            restore_str.as_str()
        };
        first(edit, check, &[splice_node(text, node, replacement)])
    }

    fn delete(text: &str, edit: &ValueEdit) -> Result<(String, ValueEdit), PatchError> {
        let root = parse_yaml(text)?;
        let (list_children, list_flow, key_node) = elements(&root, edit)?;
        let Some(node) = locate(&root, &edit.path).node else {
            return Err(conflict(edit));
        };
        expect(text, node, edit)?;
        let Some(index) = list_children
            .iter()
            .position(|c| c.extent() == node.extent() && c == node)
        else {
            return Err(PatchError::refused(format!(
                "only a whole element can be deleted, not {}",
                edit.path
            )));
        };
        if list_flow {
            return Err(PatchError::refused(
                "elements is written as a flow list, so an element can't be deleted here",
            ));
        }
        let mut expected_ids = ids(&root);
        expected_ids.remove(index);

        let deleted = |candidate: &str| -> Result<bool, PatchError> {
            let written = parse_yaml(candidate)?;
            Ok(locate(&written, &edit.path).node.is_none() && ids(&written) == expected_ids)
        };

        let (mut start, mut end) = entry_lines(text, node)?;
        if list_children.len() == 1 {
            let colon = text[key_node.end_byte()..]
                .find(':')
                .map(|off| key_node.end_byte() + off + 1)
                .ok_or_else(|| conflict(edit))?;
            let mut stop = end;
            while stop > start && matches!(text.as_bytes()[stop - 1], b'\n' | b'\r') {
                stop -= 1;
            }
            let removed = text[colon..stop].to_string();
            let written = first(edit, deleted, &[splice(text, colon, stop, " []")])?;
            return Ok((
                written,
                ValueEdit {
                    path: edit.path.clone(),
                    source: None,
                    restore: Some(removed),
                    ..Default::default()
                },
            ));
        }
        if index == 0 {
            while end < text.len() {
                if let Some(next) = blank_line(text, end) {
                    end = next;
                } else {
                    break;
                }
            }
        } else {
            while start >= 2 {
                let previous = line_start_at(text, start - 2);
                if blank_line(text, previous) == Some(start) {
                    start = previous;
                } else {
                    break;
                }
            }
        }
        let after = if index == 0 {
            None
        } else {
            node_id(&list_children[index - 1])
        };
        let removed = text[start..end].to_string();
        let written = first(edit, deleted, &[splice(text, start, end, "")])?;
        Ok((
            written,
            ValueEdit {
                path: edit.path.clone(),
                source: None,
                restore: Some(removed),
                after,
                ..Default::default()
            },
        ))
    }

    fn insert(text: &str, edit: &ValueEdit) -> Result<String, PatchError> {
        let root = parse_yaml(text)?;
        let (list_children, _list_flow, key_node) = elements(&root, edit)?;
        if locate(&root, &edit.path).node.is_some() {
            return Err(conflict(edit));
        }
        let mut expected_ids = ids(&root);
        let index = match &edit.after {
            None => 0,
            Some(after_id) => match expected_ids
                .iter()
                .position(|id| id.as_deref() == Some(after_id.as_str()))
            {
                Some(pos) => pos + 1,
                None => return Err(conflict(edit)),
            },
        };
        let element_id = edit.path["elements.".len()..].to_string();
        expected_ids.insert(index, Some(element_id));

        let inserted = |candidate: &str| -> Result<bool, PatchError> {
            let written = parse_yaml(candidate)?;
            Ok(matches!(
                locate(&written, &edit.path).node,
                Some(YamlNode::Mapping { .. })
            ) && ids(&written) == expected_ids)
        };

        let restore_str = edit.restore.as_deref().unwrap_or("");
        if list_children.is_empty() {
            let list_node = locate(&root, "elements").node.unwrap();
            let colon = text[key_node.end_byte()..]
                .find(':')
                .map(|off| key_node.end_byte() + off + 1)
                .ok_or_else(|| conflict(edit))?;
            return first(
                edit,
                inserted,
                &[splice(text, colon, list_node.end_byte(), restore_str)],
            );
        }
        let at = if index == 0 {
            entry_lines(text, &list_children[0])?.0
        } else {
            entry_lines(text, &list_children[index - 1])?.1
        };
        first(edit, inserted, &[splice(text, at, at, restore_str)])
    }

    /// Moves a slide's line, with any comment on it, to after the entry it is dropped after.
    pub fn move_slide(
        text: &str,
        slide_move: &SlideMove,
    ) -> Result<(String, Option<SlideMove>), PatchError> {
        if slide_move.delete {
            return Self::remove_slide(text, slide_move);
        }
        if slide_move.restore.is_some() {
            return Self::insert_slide(text, slide_move);
        }
        let root = parse_yaml(text)?;
        let (list_children, list_flow) = slide_list(&root, slide_move)?;
        let entries: Vec<Option<ListEntry>> = list_children.iter().map(list_entry).collect();
        let slide = match &slide_move.pick {
            None => ListEntry::slide(&slide_move.slide),
            Some(pick_id) => ListEntry::pick(pick_id),
        };
        let index = entries
            .iter()
            .position(|e| e.as_ref() == Some(&slide))
            .ok_or_else(|| move_conflict(slide_move))?;
        let actual_from = if index == 0 {
            None
        } else {
            entries[index - 1].as_ref()
        };
        if actual_from != slide_move.from.as_ref() {
            return Err(move_conflict(slide_move));
        }
        if slide_move.to == slide_move.from || slide_move.to.as_ref() == Some(&slide) {
            return Ok((text.to_string(), None));
        }
        if list_flow {
            return Err(PatchError::refused(
                "slides is written as a flow list, so slides can't be reordered here",
            ));
        }
        let mut anchor: Option<usize> = None;
        if let Some(to) = &slide_move.to {
            let pos = entries
                .iter()
                .position(|e| e.as_ref() == Some(to))
                .ok_or_else(|| move_conflict(slide_move))?;
            let last_pos = entries
                .iter()
                .rposition(|e| e.as_ref() == Some(to))
                .unwrap();
            if last_pos != pos {
                return Err(PatchError::refused(format!(
                    "two sections are named {}, so {} can't be moved into one here",
                    to.section.as_deref().unwrap_or(""),
                    slide_move.slide
                )));
            }
            anchor = Some(pos);
        }
        let mut order = entries.clone();
        order.remove(index);
        let insert_at = match anchor {
            None => 0,
            Some(a) if a < index => a + 1,
            Some(a) => a,
        };
        order.insert(insert_at, Some(slide));

        let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
        let unbroken = !text.ends_with('\n');
        let broken = if unbroken {
            format!("{text}{newline}")
        } else {
            text.to_string()
        };
        let (start, end) = entry_lines(&broken, &list_children[index])?;
        let at = match anchor {
            None => entry_lines(&broken, &list_children[0])?.0,
            Some(a) => entry_lines(&broken, &list_children[a])?.1,
        };
        let line = &broken[start..end];
        let mut moved = if at < start {
            format!("{}{}{}{}", &broken[..at], line, &broken[at..start], &broken[end..])
        } else {
            format!("{}{}{}{}", &broken[..start], &broken[end..at], line, &broken[at..])
        };
        if unbroken {
            moved.truncate(moved.len() - newline.len());
        }
        let dummy_edit = ValueEdit::new(format!("slides.{}", slide_move.slide), None);
        let written = first(
            &dummy_edit,
            |candidate| {
                let parsed = parse_yaml(candidate)?;
                let (after_list, _) = slide_list(&parsed, slide_move)?;
                let after_entries: Vec<Option<ListEntry>> =
                    after_list.iter().map(list_entry).collect();
                Ok(after_entries == order)
            },
            &[moved],
        )?;
        Ok((
            written,
            Some(SlideMove {
                slide: slide_move.slide.clone(),
                from: slide_move.to.clone(),
                to: slide_move.from.clone(),
                pick: slide_move.pick.clone(),
                ..Default::default()
            }),
        ))
    }

    fn remove_slide(
        text: &str,
        slide_move: &SlideMove,
    ) -> Result<(String, Option<SlideMove>), PatchError> {
        let root = parse_yaml(text)?;
        let (list_children, list_flow) = slide_list(&root, slide_move)?;
        let entries: Vec<Option<ListEntry>> = list_children.iter().map(list_entry).collect();
        let slide = ListEntry::slide(&slide_move.slide);
        let index = entries
            .iter()
            .position(|e| e.as_ref() == Some(&slide))
            .ok_or_else(|| move_conflict(slide_move))?;
        let actual_from = if index == 0 {
            None
        } else {
            entries[index - 1].as_ref()
        };
        if actual_from != slide_move.from.as_ref() {
            return Err(move_conflict(slide_move));
        }
        let slide_count = entries
            .iter()
            .filter(|e| e.as_ref().is_some_and(|le| le.slide.is_some()))
            .count();
        if slide_count == 1 {
            return Err(PatchError::refused(format!(
                "{} is the only slide, and a presentation needs one",
                slide_move.slide
            )));
        }
        if list_flow {
            return Err(PatchError::refused(
                "slides is written as a flow list, so a slide can't be deleted here",
            ));
        }
        let (start, end) = entry_lines(text, &list_children[index])?;
        let mut removed = format!("{}{}", &text[..start], &text[end..]);
        if end == text.len() && !text.ends_with('\n') {
            while removed.ends_with(['\r', '\n']) {
                removed.pop();
            }
        }
        Ok((
            removed,
            Some(SlideMove {
                slide: slide_move.slide.clone(),
                from: None,
                to: slide_move.from.clone(),
                restore: Some(String::new()),
                ..Default::default()
            }),
        ))
    }

    fn insert_slide(
        text: &str,
        slide_move: &SlideMove,
    ) -> Result<(String, Option<SlideMove>), PatchError> {
        let root = parse_yaml(text)?;
        let (list_children, list_flow) = slide_list(&root, slide_move)?;
        let entries: Vec<Option<ListEntry>> = list_children.iter().map(list_entry).collect();
        let slide = ListEntry::slide(&slide_move.slide);
        if entries.iter().any(|e| e.as_ref() == Some(&slide)) {
            return Err(move_conflict(slide_move));
        }
        if list_flow || list_children.is_empty() {
            return Err(PatchError::refused(format!(
                "slides is written as a flow list, so {} can't be added back here",
                slide_move.slide
            )));
        }
        let anchor = match &slide_move.to {
            None => None,
            Some(to) => Some(
                entries
                    .iter()
                    .position(|e| e.as_ref() == Some(to))
                    .ok_or_else(|| move_conflict(slide_move))?,
            ),
        };
        let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
        let (first_start, _) = entry_lines(text, &list_children[0])?;
        let dash = text[first_start..]
            .find('-')
            .map(|off| first_start + off)
            .unwrap_or(first_start);
        let indent = &text[first_start..dash];
        let line = format!("{indent}- {}", YamlWriter::text(&slide_move.slide));
        let written = match anchor {
            None => format!("{}{line}{newline}{}", &text[..first_start], &text[first_start..]),
            Some(a) => {
                let (_, end) = entry_lines(text, &list_children[a])?;
                if end == text.len() && !text.ends_with('\n') {
                    format!("{text}{newline}{line}")
                } else {
                    format!("{}{line}{newline}{}", &text[..end], &text[end..])
                }
            }
        };
        Ok((
            written,
            Some(SlideMove {
                slide: slide_move.slide.clone(),
                from: slide_move.to.clone(),
                to: None,
                delete: true,
                ..Default::default()
            }),
        ))
    }

    /// Writes the slide kept from a pick in place of the pick's entry in `slides`.
    pub fn settle(text: &str, pick: &str, slide: &str) -> Result<String, PatchError> {
        replace_slide_entry(
            text,
            &ListEntry::pick(pick),
            &YamlWriter::text(slide),
            &ListEntry::slide(slide),
        )
    }

    /// Writes a pick's entry back in place of the slide kept from it.
    pub fn unsettle(text: &str, slide: &str, pick: &str) -> Result<String, PatchError> {
        replace_slide_entry(
            text,
            &ListEntry::slide(slide),
            &format!("pick: {}", YamlWriter::text(pick)),
            &ListEntry::pick(pick),
        )
    }

    fn text(text: &str, edit: &ValueEdit, context: &MarkupContext) -> Result<String, PatchError> {
        let root = parse_yaml(text)?;
        let located = locate(&root, &edit.path);
        let Some(node) = located.node else {
            return Err(conflict(edit));
        };
        expect(text, node, edit)?;
        let YamlNode::Scalar {
            value,
            style,
            ..
        } = node
        else {
            return Err(PatchError::refused(format!("{} isn't text", edit.path)));
        };

        let plain = edit.path == "title"
            || edit.path.starts_with("title.")
            || edit.path.starts_with("placeholders.");
        let mut paragraphs = match edit.paragraphs.as_ref() {
            Some(p) if !p.is_empty() => p.clone(),
            _ => vec![String::new()],
        };
        while paragraphs.len() > 1 && paragraphs.last().is_some_and(String::is_empty) {
            paragraphs.pop();
        }
        let mut updated = reword(value, &paragraphs, edit.fields.as_deref(), plain, context)?;
        if let Some(formats) = &edit.formats {
            if !formats.is_empty() {
                if plain {
                    return Err(PatchError::refused(
                        "the title and placeholders take plain text, and the layout decides their look",
                    ));
                }
                for fmt in formats {
                    updated = format_text(&updated, fmt, context)?;
                }
            }
        }
        if updated == *value {
            return Ok(text.to_string());
        }

        let written = |candidate: &str| -> Result<bool, PatchError> {
            Ok(text_at(candidate, &edit.path)?.as_deref() == Some(updated.as_str()))
        };

        match style {
            ScalarStyle::Literal => first(
                edit,
                written,
                &[
                    patch_lines(text, node, value, &updated),
                    block_scalar(text, node, located.key_node, &updated),
                ],
            ),
            ScalarStyle::Folded => first(
                edit,
                written,
                &[
                    patch_folded(text, node, value, &updated),
                    block_scalar(text, node, located.key_node, &updated),
                ],
            ),
            _ if !one_line(text, node) => Err(PatchError::refused(format!(
                "{} is written across lines; write it as a block (|) to edit it here",
                edit.path
            ))),
            _ if !plain && updated.contains('\n') => first(
                edit,
                written,
                &[
                    block_scalar(text, node, located.key_node, &updated),
                    splice_node(text, node, &double_quoted(&updated)),
                ],
            ),
            ScalarStyle::SingleQuoted | ScalarStyle::DoubleQuoted if value.is_empty() => first(
                edit,
                written,
                &[
                    splice_node(text, node, &updated),
                    splice_node(text, node, &double_quoted(&updated)),
                ],
            ),
            ScalarStyle::SingleQuoted => first(
                edit,
                written,
                &[
                    splice_node(text, node, &format!("'{}'", updated.replace('\'', "''"))),
                    splice_node(text, node, &double_quoted(&updated)),
                ],
            ),
            ScalarStyle::DoubleQuoted => first(
                edit,
                written,
                &[splice_node(text, node, &double_quoted(&updated))],
            ),
            ScalarStyle::Plain => first(
                edit,
                written,
                &[
                    splice_node(text, node, &updated),
                    splice_node(text, node, &double_quoted(&updated)),
                ],
            ),
        }
    }

    pub fn hunks(before: &str, after: &str) -> Vec<(usize, usize, String)> {
        compute_hunks(before, after, None, None)
    }
}

fn replace_slide_entry(
    text: &str,
    entry: &ListEntry,
    line: &str,
    expected: &ListEntry,
) -> Result<String, PatchError> {
    let root = parse_yaml(text)?;
    let (list_children, list_flow) = match &root {
        YamlNode::Mapping { children, .. } => match map_value(children, "slides") {
            Some(YamlNode::Sequence { children: list, flow, .. }) => (list, *flow),
            _ => return Err(PatchError::conflict("presentation.yaml has no slides")),
        },
        _ => return Err(PatchError::conflict("presentation.yaml has no slides")),
    };
    let index = list_children
        .iter()
        .position(|c| list_entry(c).as_ref() == Some(entry));
    let named = match &entry.pick {
        None => entry.slide.clone().unwrap_or_default(),
        Some(p) => format!("pick {p}"),
    };
    let Some(index) = index else {
        return Err(PatchError::conflict(format!("{named} isn't in slides any more")));
    };
    if list_flow {
        return Err(PatchError::refused(format!(
            "slides is written as a flow list, so {named} can't be changed here"
        )));
    }
    let (start, end) = entry_lines(text, &list_children[index])?;
    let dash = text[start..].find('-').map(|off| start + off).unwrap_or(start);
    let indent = &text[start..dash];
    let slice = &text[start..end];
    let newline = if slice.ends_with("\r\n") {
        "\r\n"
    } else if slice.ends_with('\n') {
        "\n"
    } else {
        ""
    };
    let written = format!("{}{indent}- {line}{newline}{}", &text[..start], &text[end..]);
    let ok = match parse_yaml(&written) {
        Ok(YamlNode::Mapping { children, .. }) => match map_value(&children, "slides") {
            Some(YamlNode::Sequence { children: after_list, .. }) => {
                after_list.len() == list_children.len()
                    && list_entry(&after_list[index]).as_ref() == Some(expected)
            }
            _ => false,
        },
        _ => false,
    };
    if !ok {
        return Err(PatchError::refused(format!(
            "couldn't rewrite {named} cleanly, so it wasn't changed"
        )));
    }
    Ok(written)
}

fn round_2(value: f64) -> f64 {
    let rounded = (value * 100.0).round() / 100.0;
    if rounded == 0.0 { 0.0 } else { rounded }
}

fn format_number(value: f64) -> String {
    if value == 0.0 {
        return "0".to_string();
    }
    let s = format!("{value}");
    if s == "-0" { "0".to_string() } else { s }
}

fn indent_of(node: &YamlNode) -> String {
    " ".repeat(node.column().saturating_sub(1))
}

fn add_missing<F>(
    text: &str,
    root: &YamlNode,
    edit: &ValueEdit,
    rendered: &[String],
    written: F,
) -> Result<String, PatchError>
where
    F: Fn(&str) -> Result<bool, PatchError>,
{
    if edit.source.is_some() {
        return Err(conflict(edit));
    }
    let holder = existing(root, &edit.path);
    let parent = locate(root, &holder)
        .node
        .ok_or_else(|| conflict(edit))?;
    let missing: Vec<&str> = edit.path[holder.len() + 1..].split('.').collect();

    let make_entry = |value: &str| -> String {
        let mut nested = value.to_string();
        for &part in missing[1..].iter().rev() {
            nested = format!("{{ {part}: {nested} }}");
        }
        format!("{}: {nested}", missing[0])
    };

    let candidates = |place: &dyn Fn(&str) -> String| -> Vec<String> {
        rendered.iter().map(|v| place(&make_entry(v))).collect()
    };

    let words = holder == "title"
        || (holder.starts_with("placeholders.") && holder.matches('.').count() == 1);

    match parent {
        YamlNode::Scalar { value: scalar_val, .. } if words && one_line(text, parent) => {
            let source = parent.span(text);
            let mut all = candidates(&|entry| {
                splice_node(text, parent, &format!("{{ text: {source}, {entry} }}"))
            });
            let quoted_val = double_quoted(scalar_val);
            all.extend(candidates(&|entry| {
                splice_node(text, parent, &format!("{{ text: {quoted_val}, {entry} }}"))
            }));
            let text_path = format!("{holder}.text");
            first(
                edit,
                |cand| {
                    Ok(written(cand)?
                        && text_at(cand, &text_path)?.as_deref() == Some(scalar_val.as_str()))
                },
                &all,
            )
        }
        YamlNode::Scalar { .. } if words => Err(PatchError::refused(format!(
            "{holder} is written across lines, so it can't take a {} here",
            missing[0]
        ))),
        YamlNode::Scalar { value, .. } if value == "none" && one_line(text, parent) => {
            let all = candidates(&|entry| splice_node(text, parent, &format!("{{ {entry} }}")));
            first(edit, written, &all)
        }
        YamlNode::Mapping {
            children,
            flow: true,
            ..
        } => {
            let (map_start, map_end) = parent.extent();
            let mut at = map_end.saturating_sub(1);
            while at > 0 && text.as_bytes()[at - 1] == b' ' {
                at -= 1;
            }
            let all = candidates(&|entry| {
                if children.is_empty() {
                    splice(text, map_start, map_end, &format!("{{ {entry} }}"))
                } else {
                    splice(text, at, at, &format!(", {entry}"))
                }
            });
            first(edit, written, &all)
        }
        YamlNode::Mapping { children, .. } => {
            if let Some((key_node, end)) = key_before(text, children, missing[0]) {
                let pad = indent_of(key_node);
                let all = candidates(&|entry| splice(text, end, end, &format!("\n{pad}{entry}")));
                return first(edit, written, &all);
            }
            if let Some((first_key, _)) = children.first() {
                let start = first_key.start_byte();
                let pad = indent_of(first_key);
                let all =
                    candidates(&|entry| splice(text, start, start, &format!("{entry}\n{pad}")));
                return first(edit, written, &all);
            }
            Err(PatchError::refused(format!(
                "there's no line to write {} after, so it can't be added here",
                missing[0]
            )))
        }
        _ => Err(PatchError::refused(format!(
            "{holder} isn't a map, so it can't take a {} here",
            missing[0]
        ))),
    }
}

fn key_before<'a>(
    text: &str,
    children: &'a [(YamlNode, YamlNode)],
    key: &str,
) -> Option<(&'a YamlNode, usize)> {
    let rank = KEY_ORDER.iter().position(|&k| k == key);
    let entries: Vec<&(YamlNode, YamlNode)> = children
        .iter()
        .filter(|(k, v)| one_line(text, v) && k.line() == v.line())
        .collect();
    let after = entries
        .iter()
        .rev()
        .find(|(k, _)| {
            if let YamlNode::Scalar { value: name, .. } = k {
                if let Some(at) = KEY_ORDER.iter().position(|&item| item == name) {
                    return rank.is_none() || at < rank.unwrap();
                }
            }
            false
        })
        .or_else(|| entries.first())?;
    let mut end = after.1.end_byte();
    let bytes = text.as_bytes();
    while end < bytes.len() && !matches!(bytes[end], b'\n' | b'\r') {
        end += 1;
    }
    Some((&after.0, end))
}

fn elements<'a>(
    root: &'a YamlNode,
    edit: &ValueEdit,
) -> Result<(&'a [YamlNode], bool, &'a YamlNode), PatchError> {
    if let YamlNode::Mapping { children, .. } = root {
        for (k, v) in children {
            if matches!(k, YamlNode::Scalar { value, .. } if value == "elements") {
                if let YamlNode::Sequence {
                    children: list,
                    flow,
                    ..
                } = v
                {
                    return Ok((list.as_slice(), *flow, k));
                }
            }
        }
    }
    Err(conflict(edit))
}

fn ids(root: &YamlNode) -> Vec<Option<String>> {
    if let YamlNode::Mapping { children, .. } = root {
        if let Some(YamlNode::Sequence { children: list, .. }) = map_value(children, "elements") {
            return list.iter().map(node_id).collect();
        }
    }
    Vec::new()
}

fn node_id(entry: &YamlNode) -> Option<String> {
    match entry {
        YamlNode::Scalar { value, .. } => Some(value.clone()),
        YamlNode::Mapping { children, .. } => match map_value(children, "id") {
            Some(YamlNode::Scalar { value, .. }) => Some(value.clone()),
            _ => None,
        },
        _ => None,
    }
}

fn entry_lines(text: &str, entry: &YamlNode) -> Result<(usize, usize), PatchError> {
    let bytes = text.as_bytes();
    let mut dash_opt: Option<usize> = None;
    for (idx, ch) in text[..entry.start_byte().min(text.len())].char_indices().rev() {
        if !ch.is_whitespace() {
            dash_opt = Some(idx);
            break;
        }
    }
    let Some(dash) = dash_opt else {
        return Err(PatchError::refused(
            "the entry doesn't start its own line, so it can't be changed here",
        ));
    };
    let start = line_start_at(text, dash);
    if bytes[dash] != b'-' || !text[start..dash].trim().is_empty() {
        return Err(PatchError::refused(
            "the entry doesn't start its own line, so it can't be changed here",
        ));
    }
    let mut end = entry.end_byte().min(text.len());
    while end > start && matches!(bytes[end - 1], b' ' | b'\t') {
        end -= 1;
    }
    if end == 0 || bytes[end - 1] != b'\n' {
        end = match text[end..].find('\n') {
            Some(off) => end + off + 1,
            None => text.len(),
        };
    }
    Ok((start, end))
}

fn line_start_at(text: &str, idx: usize) -> usize {
    let end = (idx + 1).min(text.len());
    match text[..end].rfind('\n') {
        Some(pos) => pos + 1,
        None => 0,
    }
}

fn blank_line(text: &str, start: usize) -> Option<usize> {
    let rel = text[start..].find('\n')?;
    let nl = start + rel;
    if text[start..nl].trim().is_empty() {
        Some(nl + 1)
    } else {
        None
    }
}

fn slide_list<'a>(
    root: &'a YamlNode,
    slide_move: &SlideMove,
) -> Result<(&'a [YamlNode], bool), PatchError> {
    if let YamlNode::Mapping { children, .. } = root {
        if let Some(YamlNode::Sequence {
            children: list,
            flow,
            ..
        }) = map_value(children, "slides")
        {
            return Ok((list.as_slice(), *flow));
        }
    }
    Err(move_conflict(slide_move))
}

fn list_entry(entry: &YamlNode) -> Option<ListEntry> {
    match entry {
        YamlNode::Scalar { value, .. } => Some(ListEntry::slide(value)),
        YamlNode::Mapping { children, .. } => {
            if let Some(YamlNode::Scalar { value, .. }) = map_value(children, "section") {
                return Some(ListEntry::section(value));
            }
            if let Some(YamlNode::Scalar { value, .. }) = map_value(children, "pick") {
                return Some(ListEntry::pick(value));
            }
            None
        }
        _ => None,
    }
}

fn move_conflict(slide_move: &SlideMove) -> PatchError {
    PatchError::conflict(format!(
        "slides changed since the sidebar was drawn, so moving {} was dropped",
        slide_move.slide
    ))
}

// ---- Markup text patching ----

#[derive(Debug, Clone)]
struct SourceChar {
    ch: char,
    start: usize,
    end: usize,
    field: Option<String>,
}

#[derive(Debug, Clone)]
struct Wrapper {
    content_start: usize,
    content_end: usize,
    open: String,
    close: String,
}

fn reword(
    value: &str,
    paragraphs: &[String],
    fields: Option<&[String]>,
    plain: bool,
    context: &MarkupContext,
) -> Result<String, PatchError> {
    let trailing = !plain && value.ends_with('\n');
    let body = if trailing {
        &value[..value.len() - 1]
    } else {
        value
    };
    let mut lines: Vec<String> = if plain {
        vec![body.to_string()]
    } else {
        body.split('\n').map(str::to_string).collect()
    };
    let parsed = parse_markup(body, plain, context)?;
    if !plain && paragraphs.iter().all(String::is_empty) {
        return Ok(String::new());
    }
    if parsed.len() != paragraphs.len() {
        let mut regrouped = regroup(body, &parsed, paragraphs, fields, context)?;
        if trailing {
            regrouped.push('\n');
        }
        return Ok(regrouped);
    }
    let mut named = 0usize;
    for (index, paragraph) in parsed.iter().enumerate() {
        let old = characters(paragraph);
        let before: String = old.iter().map(|c| c.ch).collect();
        let after = &paragraphs[index];
        let drawn: Option<Vec<String>> = fields.map(|f| {
            let count = after.chars().filter(|&c| c == Patcher::FIELD_MARK).count();
            let slice: Vec<String> = f.iter().skip(named).take(count).cloned().collect();
            named += slice.len();
            slice
        });
        let old_fields: Vec<&str> = old.iter().filter_map(|c| c.field.as_deref()).collect();
        let same_fields = match &drawn {
            None => true,
            Some(d) => d.len() == old_fields.len() && d.iter().zip(&old_fields).all(|(a, b)| a == b),
        };
        if before == *after && same_fields {
            continue;
        }
        let wrappers = if plain {
            Vec::new()
        } else {
            wrappers(&lines[paragraph.line], paragraph.start)
        };
        let mut line = Tagged::new(&lines[paragraph.line], &wrappers);
        let before_fields: Vec<Option<String>> = old.iter().map(|c| c.field.clone()).collect();
        let hunks = compute_hunks(
            &before,
            after,
            Some(&before_fields),
            drawn.as_deref(),
        );
        for (start, end, typed) in hunks.into_iter().rev() {
            let removed = &old[start..end];
            if typed.contains(Patcher::FIELD_MARK) {
                return Err(PatchError::refused(
                    "a field can't be added or split on the slide",
                ));
            }
            let (from, to, kept) = if !removed.is_empty() {
                cut(removed, &wrappers, !typed.is_empty())
            } else {
                let pos = if start > 0 {
                    old[start - 1].end
                } else if !old.is_empty() {
                    old[0].start
                } else {
                    paragraph.start
                };
                (pos, pos, Vec::new())
            };
            line.replace(from, to, &escape(&typed, plain), &kept, None);
        }
        let written = line.tidy(&wrappers);
        lines[paragraph.line] = if plain || paragraph.level > 0 {
            written
        } else {
            Markup::escape_line_start(&written)
        };
    }
    let mut updated = lines.join("\n");
    if trailing {
        updated.push('\n');
    }
    let reread_src = if plain {
        updated.as_str()
    } else {
        updated.trim_end_matches('\n')
    };
    let reread = parse_markup(reread_src, plain, context)?;
    let same = reread.len() == parsed.len()
        && reread.iter().enumerate().all(|(i, p)| {
            plain_text(p) == paragraphs[i]
                && p.level == parsed[i].level
                && p.style == parsed[i].style
        });
    if same {
        Ok(updated)
    } else {
        Err(PatchError::refused(
            "that text would read as formatting, so it wasn't saved",
        ))
    }
}

fn regroup(
    body: &str,
    parsed: &[Paragraph],
    paragraphs: &[String],
    fields: Option<&[String]>,
    context: &MarkupContext,
) -> Result<String, PatchError> {
    let lines: Vec<&str> = body.split('\n').collect();
    let mut starts = vec![0usize; lines.len()];
    for i in 1..lines.len() {
        starts[i] = starts[i - 1] + lines[i - 1].len() + 1;
    }
    let para_end = |p: &Paragraph| starts[p.line] + lines[p.line].len();
    let para_content = |p: &Paragraph| starts[p.line] + p.start;

    let mut old: Vec<SourceChar> = Vec::new();
    for (index, paragraph) in parsed.iter().enumerate() {
        if index > 0 {
            old.push(SourceChar {
                ch: '\n',
                start: para_end(&parsed[index - 1]),
                end: para_content(paragraph),
                field: None,
            });
        }
        let line_off = starts[paragraph.line];
        for c in characters(paragraph) {
            old.push(SourceChar {
                ch: c.ch,
                start: line_off + c.start,
                end: line_off + c.end,
                field: c.field,
            });
        }
    }
    let mut all_wrappers: Vec<Wrapper> = Vec::new();
    for paragraph in parsed {
        let line_off = starts[paragraph.line];
        for mut w in wrappers(lines[paragraph.line], paragraph.start) {
            w.content_start += line_off;
            w.content_end += line_off;
            all_wrappers.push(w);
        }
    }
    let before: String = old.iter().map(|c| c.ch).collect();
    let after_joined = paragraphs.join("\n");
    let before_fields: Vec<Option<String>> = old.iter().map(|c| c.field.clone()).collect();
    let mut text = Tagged::new(body, &all_wrappers);

    for (start, end, typed) in
        compute_hunks(&before, &after_joined, Some(&before_fields), fields)
            .into_iter()
            .rev()
    {
        let removed = &old[start..end];
        if typed.contains(Patcher::FIELD_MARK) {
            return Err(PatchError::refused(
                "a field can't be added or split on the slide",
            ));
        }
        let (mut from, mut to, kept) = if !removed.is_empty() {
            cut(removed, &all_wrappers, !typed.is_empty())
        } else if start > 0
            && typed.starts_with('\n')
            && (start == old.len() || old[start].ch == '\n')
        {
            let pos = if old[start - 1].ch == '\n' {
                old[start - 1].end
            } else {
                let owner = parsed
                    .iter()
                    .rev()
                    .find(|p| para_content(p) <= old[start - 1].start)
                    .unwrap();
                para_end(owner)
            };
            (pos, pos, Vec::new())
        } else {
            let pos = if start > 0 {
                old[start - 1].end
            } else if !old.is_empty() {
                old[0].start
            } else {
                0
            };
            (pos, pos, Vec::new())
        };

        let home = parsed
            .iter()
            .rev()
            .find(|p| para_content(p) <= from)
            .unwrap_or(&parsed[0]);
        let opening = format!(
            "{}{}",
            match &home.style {
                Some(s) => format!("{{.{s}}}\n"),
                None => String::new(),
            },
            &lines[home.line][..home.start]
        );
        let origin = starts[home.line];
        let next_pos = (if removed.is_empty() && start < old.len() && old[start].ch != '\n' {
            old[start].start
        } else {
            to
        })
        .saturating_sub(origin);
        let around_list = if typed.contains('\n') && to <= para_end(home) {
            around(lines[home.line], home.start, from.saturating_sub(origin))
        } else {
            Vec::new()
        };
        let ending: Vec<&Wrapper> = around_list
            .iter()
            .filter(|w| w.content_end < next_pos)
            .collect();
        if removed.is_empty() && !ending.is_empty() {
            let max_end = ending
                .iter()
                .map(|w| w.content_end + w.close.len())
                .max()
                .unwrap();
            from = origin + max_end;
            to = from;
        }
        let inside: Vec<&Wrapper> = around_list
            .iter()
            .filter(|w| w.content_end >= next_pos)
            .collect();
        let closing: String = inside.iter().rev().map(|w| w.close.as_str()).collect();
        let reopening: String = inside.iter().map(|w| w.open.as_str()).collect();
        let escaped = escape(&typed, false);
        let pieces: Vec<&str> = escaped.split('\n').collect();
        let mut inserted = pieces[0].to_string();
        let mut origins: Vec<isize> = vec![-1; inserted.len()];
        let styled = if home.style.is_some() {
            lines[home.line - 1].len() + 1
        } else {
            0
        };
        let open_origin_start = (starts[home.line] - styled) as isize;
        for &piece in &pieces[1..] {
            inserted.push_str(&closing);
            inserted.push('\n');
            inserted.push_str(&opening);
            inserted.push_str(&reopening);
            inserted.push_str(piece);
            origins.extend(std::iter::repeat_n(-1isize, closing.len() + 1));
            origins.extend(open_origin_start..(open_origin_start + opening.len() as isize));
            origins.extend(std::iter::repeat_n(-1isize, reopening.len() + piece.len()));
        }
        text.replace(from, to, &inserted, &kept, Some(&origins));
    }
    text.tidy(&all_wrappers);
    let start_set: HashSet<usize> = starts.into_iter().collect();
    let updated = text.escape_line_starts(&start_set);

    let reread = parse_markup(&updated, false, context)?;
    let same = reread.len() == paragraphs.len()
        && reread
            .iter()
            .enumerate()
            .all(|(i, p)| plain_text(p) == paragraphs[i]);
    if same {
        Ok(updated)
    } else {
        Err(PatchError::refused(
            "that text would read as formatting, so it wasn't saved",
        ))
    }
}

fn cut(removed: &[SourceChar], wrappers: &[Wrapper], typing: bool) -> (usize, usize, Vec<usize>) {
    let first = removed[0].start;
    let last_end = removed.last().unwrap().end;
    let mut dropped: Vec<(usize, usize)> = removed.iter().map(|c| (c.start, c.end)).collect();
    let mut from = first;
    let mut to = last_end;
    for w in wrappers {
        if w.content_start < w.content_end
            && first <= w.content_start
            && w.content_end <= last_end
            && !(typing && w.content_start <= first && first < w.content_end)
        {
            let open_start = w.content_start - w.open.len();
            let close_end = w.content_end + w.close.len();
            dropped.push((open_start, w.content_start));
            dropped.push((w.content_end, close_end));
            from = from.min(open_start);
            to = to.max(close_end);
        }
    }
    let kept: Vec<usize> = (from..to)
        .filter(|&pos| !dropped.iter().any(|&(s, e)| s <= pos && pos < e))
        .collect();
    (from, to, kept)
}

struct Tagged {
    text: Vec<u8>,
    tags: Vec<i32>,
    origins: Vec<isize>,
}

impl Tagged {
    fn new(source: &str, wrappers: &[Wrapper]) -> Self {
        let bytes = source.as_bytes().to_vec();
        let len = bytes.len();
        let mut tags = vec![0i32; len];
        let origins: Vec<isize> = (0..len as isize).collect();
        for (index, w) in wrappers.iter().enumerate() {
            let tag = (index + 1) as i32;
            for pos in (w.content_start - w.open.len())..w.content_start {
                tags[pos] = tag;
            }
            for pos in w.content_end..(w.content_end + w.close.len()) {
                tags[pos] = -tag;
            }
        }
        Self {
            text: bytes,
            tags,
            origins,
        }
    }

    fn replace(
        &mut self,
        from: usize,
        to: usize,
        typed: &str,
        kept: &[usize],
        typed_origins: Option<&[isize]>,
    ) {
        let kept_text: Vec<u8> = kept.iter().map(|&p| self.text[p]).collect();
        let kept_tags: Vec<i32> = kept.iter().map(|&p| self.tags[p]).collect();
        let kept_origins: Vec<isize> = kept.iter().map(|&p| self.origins[p]).collect();
        self.remove(from, to);

        let typed_bytes = typed.as_bytes();
        let mut combined_text = Vec::with_capacity(typed_bytes.len() + kept_text.len());
        combined_text.extend_from_slice(typed_bytes);
        combined_text.extend_from_slice(&kept_text);

        let mut combined_tags = Vec::with_capacity(typed_bytes.len() + kept_tags.len());
        combined_tags.extend(std::iter::repeat_n(0i32, typed_bytes.len()));
        combined_tags.extend_from_slice(&kept_tags);

        let mut combined_origins = Vec::with_capacity(typed_bytes.len() + kept_origins.len());
        if let Some(orig) = typed_origins {
            combined_origins.extend_from_slice(orig);
        } else {
            combined_origins.extend(std::iter::repeat_n(-1isize, typed_bytes.len()));
        }
        combined_origins.extend_from_slice(&kept_origins);

        self.text.splice(from..from, combined_text);
        self.tags.splice(from..from, combined_tags);
        self.origins.splice(from..from, combined_origins);
    }

    fn escape_line_starts(&self, line_starts: &HashSet<usize>) -> String {
        let written = String::from_utf8(self.text.clone()).expect("valid utf-8");
        let mut lines = Vec::new();
        let mut start = 0usize;
        for line in written.split('\n') {
            let escaped = Markup::escape_line_start(line);
            if escaped == line || self.kept(start, line, &escaped, line_starts) {
                lines.push(line.to_string());
            } else {
                lines.push(escaped);
            }
            start += line.len() + 1;
        }
        lines.join("\n")
    }

    fn tidy(&mut self, wrappers: &[Wrapper]) -> String {
        let emphasis = |tag: i32| -> bool {
            let w = &wrappers[(tag.unsigned_abs() as usize) - 1];
            w.open == "*" || w.open == "**"
        };
        let mut position = 0isize;
        while (position as usize) < self.text.len() {
            let pos = position as usize;
            let tag = self.tags[pos];
            if tag == 0 || !emphasis(tag) || (pos > 0 && self.tags[pos - 1] == tag) {
                position += 1;
                continue;
            }
            let mut end = pos;
            while end < self.text.len() && self.tags[end] == tag {
                end += 1;
            }
            let next = if end < self.text.len() {
                self.tags[end]
            } else {
                0
            };
            let emptied = tag > 0 && next == -tag;
            let joined = tag < 0
                && next > 0
                && emphasis(next)
                && wrappers[((-tag) as usize) - 1].open == wrappers[(next as usize) - 1].open;
            if emptied || joined {
                let mut after = end;
                while after < self.text.len() && self.tags[after] == next {
                    after += 1;
                }
                self.remove(pos, after);
                position = (pos as isize - 2).max(-1) + 1;
                continue;
            }
            let mut spaces = end;
            while tag > 0
                && spaces < self.text.len()
                && self.text[spaces] == b' '
                && self.tags[spaces] == 0
            {
                spaces += 1;
            }
            if spaces > end {
                let marker: Vec<u8> = self.text[pos..end].to_vec();
                let marker_origins: Vec<isize> = self.origins[pos..end].to_vec();
                let marker_len = marker.len();
                self.remove(pos, end);
                let at = pos + spaces - end;
                self.text.splice(at..at, marker);
                self.tags
                    .splice(at..at, std::iter::repeat_n(tag, marker_len));
                self.origins.splice(at..at, marker_origins);
                position = (pos as isize - 2).max(-1) + 1;
                continue;
            }
            position += 1;
        }
        if self.text.len() >= 2 {
            for pos in (0..=self.text.len() - 2).rev() {
                let mut escapes = 0usize;
                while pos > escapes && self.text[pos - escapes - 1] == b'\\' {
                    escapes += 1;
                }
                if self.text[pos] == b'$'
                    && self.text[pos + 1] == b'{'
                    && escapes % 2 == 0
                    && !(self.origins[pos] >= 0
                        && self.origins[pos + 1] == self.origins[pos] + 1)
                {
                    self.text.insert(pos, b'\\');
                    self.tags.insert(pos, 0);
                    self.origins.insert(pos, -1);
                }
            }
        }
        String::from_utf8(self.text.clone()).expect("valid utf-8")
    }

    fn kept(
        &self,
        start: usize,
        line: &str,
        escaped: &str,
        line_starts: &HashSet<usize>,
    ) -> bool {
        let lb = line.as_bytes();
        let eb = escaped.as_bytes();
        let first_diff = (0..lb.len()).find(|&i| eb.get(i) != Some(&lb[i])).unwrap_or(0);
        let marker = (first_diff + 2).min(lb.len());
        let orig0 = self.origins[start];
        orig0 >= 0
            && line_starts.contains(&(orig0 as usize))
            && (1..marker).all(|i| self.origins[start + i] == orig0 + i as isize)
    }

    fn remove(&mut self, from: usize, to: usize) {
        self.text.drain(from..to);
        self.tags.drain(from..to);
        self.origins.drain(from..to);
    }
}

fn around(line: &str, start: usize, position: usize) -> Vec<Wrapper> {
    wrappers(line, start)
        .into_iter()
        .filter(|w| w.content_start <= position && position <= w.content_end)
        .collect()
}

fn wrappers(line: &str, start: usize) -> Vec<Wrapper> {
    let mut wrapping = Vec::new();
    let mut open: Vec<(usize, String, usize, String)> = Vec::new();
    let bytes = line.as_bytes();
    let mut at = start;
    while at < bytes.len() {
        if let Some(pos) = open.iter().rposition(|m| m.1 == "[") {
            if at == open[pos].2 {
                while open.last().is_some_and(|m| m.1 != "[") {
                    open.pop();
                }
                let span = open.pop().unwrap();
                let closer_len = span.3.len();
                wrapping.push(Wrapper {
                    content_start: span.0,
                    content_end: span.2,
                    open: "[".to_string(),
                    close: span.3,
                });
                at = span.2 + closer_len;
                continue;
            }
        }
        let current = bytes[at];
        if current == b'\\' {
            at += 1;
            if at < bytes.len() {
                let ch_len = line[at..].chars().next().map(char::len_utf8).unwrap_or(1);
                at += ch_len;
            }
            continue;
        }
        if current == b'$' && at + 1 < bytes.len() && bytes[at + 1] == b'{' {
            at = match line[at..].find('}') {
                Some(off) => at + off + 1,
                None => bytes.len(),
            };
            continue;
        }
        if current == b'*' {
            let rest = &line[at..];
            let closes_italic = open.last().is_some_and(|m| m.1 == "*")
                && (!rest.starts_with("**") || rest.starts_with("***"));
            let delimiter = if !closes_italic && rest.starts_with("**") {
                "**"
            } else {
                "*"
            };
            if open.last().is_some_and(|m| m.1 == delimiter) {
                let opened = open.pop().unwrap();
                wrapping.push(Wrapper {
                    content_start: opened.0,
                    content_end: at,
                    open: delimiter.to_string(),
                    close: delimiter.to_string(),
                });
            } else if at + delimiter.len() < bytes.len() && bytes[at + delimiter.len()] != b' ' {
                open.push((at + delimiter.len(), delimiter.to_string(), usize::MAX, String::new()));
            }
            at += delimiter.len();
            continue;
        }
        if current == b'[' {
            if let Some((close, closer)) = bracketed(line, at) {
                open.push((at + 1, "[".to_string(), close, closer));
            }
            at += 1;
            continue;
        }
        let ch_len = line[at..].chars().next().map(char::len_utf8).unwrap_or(1);
        at += ch_len;
    }
    wrapping.sort_by_key(|w| w.content_start);
    wrapping
}

fn bracketed(line: &str, open: usize) -> Option<(usize, String)> {
    let bytes = line.as_bytes();
    let mut depth = 0i32;
    let mut pos = open;
    while pos < bytes.len() {
        if bytes[pos] == b'\\' {
            pos += 1;
            if pos < bytes.len() {
                let ch_len = line[pos..].chars().next().map(char::len_utf8).unwrap_or(1);
                pos += ch_len;
            }
            continue;
        }
        if bytes[pos] == b'[' {
            depth += 1;
            pos += 1;
            continue;
        }
        if bytes[pos] == b']' {
            depth -= 1;
            if depth == 0 {
                if pos + 1 >= bytes.len() || !matches!(bytes[pos + 1], b'(' | b'{') {
                    return None;
                }
                let close_ch = if bytes[pos + 1] == b'(' { ')' } else { '}' };
                let rel = line[pos + 2..].find(close_ch)?;
                let end = pos + 2 + rel;
                return Some((pos, line[pos..=end].to_string()));
            }
            pos += 1;
            continue;
        }
        let ch_len = line[pos..].chars().next().map(char::len_utf8).unwrap_or(1);
        pos += ch_len;
    }
    None
}

// ---- Inline formatting toggles ----

#[derive(Debug, Clone, PartialEq)]
struct CharacterFormat {
    ch: char,
    bold: bool,
    italic: bool,
    underline: Option<bool>,
    link: Option<String>,
    styles: String,
    font: Option<String>,
    size: Option<f64>,
    color: Option<String>,
}

fn char_formats(paragraph: &Paragraph) -> Vec<CharacterFormat> {
    let mut out = Vec::new();
    for run in &paragraph.runs {
        let styles = run
            .styles
            .as_ref()
            .map(|s| s.join(" "))
            .unwrap_or_default();
        let props = run.properties.as_ref();
        let template = CharacterFormat {
            ch: '\0',
            bold: run.bold == Some(true),
            italic: run.italic == Some(true),
            underline: props.and_then(|p| p.underline),
            link: run.link.clone(),
            styles,
            font: props.and_then(|p| p.font.clone()),
            size: props.and_then(|p| p.size),
            color: props.and_then(|p| p.color.as_ref().map(|c| c.to_string())),
        };
        if run.field.is_some() {
            let mut item = template;
            item.ch = Patcher::FIELD_MARK;
            out.push(item);
        } else {
            for ch in run.text.chars() {
                let mut item = template.clone();
                item.ch = ch;
                out.push(item);
            }
        }
    }
    out
}

fn toggled(format: &CharacterFormat, mark: &str, on: bool) -> Result<CharacterFormat, PatchError> {
    let mut out = format.clone();
    match mark {
        "bold" => out.bold = on,
        "italic" => out.italic = on,
        "underline" => {
            out.underline = if on {
                Some(true)
            } else if format.underline == Some(true) {
                None
            } else {
                Some(false)
            };
        }
        _ => {
            return Err(PatchError::refused(format!(
                "there is no {mark} formatting; choose bold, italic, or underline"
            )));
        }
    }
    Ok(out)
}

fn format_text(
    value: &str,
    format: &TextFormat,
    context: &MarkupContext,
) -> Result<String, PatchError> {
    let trailing = value.ends_with('\n');
    let mut body = if trailing {
        value[..value.len() - 1].to_string()
    } else {
        value.to_string()
    };
    let mut ranges = format.ranges.clone();
    ranges.sort_by(|a, b| (b.paragraph, b.start).cmp(&(a.paragraph, a.start)));
    for range in ranges {
        let parsed = parse_markup(&body, false, context)?;
        if range.paragraph < 0 || (range.paragraph as usize) >= parsed.len() {
            return Err(PatchError::refused(
                "the text changed since it was selected",
            ));
        }
        let p_idx = range.paragraph as usize;
        let paragraph = &parsed[p_idx];
        let chars = characters(paragraph);
        let mut start = (range.start.max(0) as usize).min(chars.len());
        let mut end = (range.end.max(start as i32) as usize).min(chars.len());
        while start < end && chars[start].ch == ' ' {
            start += 1;
        }
        while end > start && chars[end - 1].ch == ' ' {
            end -= 1;
        }
        if start == end {
            continue;
        }
        let before = char_formats(paragraph);
        let mut wanted = Vec::with_capacity(before.len());
        for (idx, cf) in before.iter().enumerate() {
            if idx >= start && idx < end {
                wanted.push(toggled(cf, &format.mark, format.on)?);
            } else {
                wanted.push(cf.clone());
            }
        }
        let mut marked = true;
        for cf in &before[start..end] {
            if toggled(cf, &format.mark, true)? != *cf {
                marked = false;
                break;
            }
        }
        if !format.on && !marked && format.mark != "underline" {
            return Err(PatchError::refused(format!(
                "that text is {} by its style, so {} can't be turned off here",
                format.mark, format.mark
            )));
        }
        if wanted == before {
            continue;
        }
        let mut lines: Vec<String> = body.split('\n').map(str::to_string).collect();
        let line = lines[paragraph.line].clone();
        let from = chars[start].start;
        let to = chars[end - 1].end;
        let candidates = if format.on || !marked {
            wrapped(&line, from, to, format)
        } else {
            let text_starts: Vec<usize> = chars.iter().map(|c| c.start).collect();
            unwrapped(&line, from, to, &format.mark, &text_starts)
        };
        let mut chosen: Option<String> = None;
        for cand in candidates {
            lines[paragraph.line] = cand;
            let joined = lines.join("\n");
            if reads_as(&joined, &parsed, p_idx, &wanted, context) {
                chosen = Some(joined);
                break;
            }
        }
        body = chosen.ok_or_else(|| {
            PatchError::refused(format!(
                "that {} crosses formatting, such as a span or a link, so it can't be made here",
                format.mark
            ))
        })?;
    }
    if trailing {
        body.push('\n');
    }
    Ok(body)
}

fn reads_as(
    body: &str,
    before: &[Paragraph],
    index: usize,
    wanted: &[CharacterFormat],
    context: &MarkupContext,
) -> bool {
    let Ok(after) = parse_markup(body, false, context) else {
        return false;
    };
    if after.len() != before.len() {
        return false;
    }
    after.iter().enumerate().all(|(at, p)| {
        if p.level != before[at].level || p.style != before[at].style {
            return false;
        }
        let got: Vec<CharacterFormat> = char_formats(p).into_iter().map(seen).collect();
        let expected: Vec<CharacterFormat> = if at == index {
            wanted.iter().cloned().map(seen).collect()
        } else {
            char_formats(&before[at]).into_iter().map(seen).collect()
        };
        got == expected
    })
}

fn seen(mut format: CharacterFormat) -> CharacterFormat {
    if format.ch == ' ' {
        format.bold = false;
        format.italic = false;
    }
    format
}

fn markers(mark: &str, on: bool) -> (&'static str, &'static str) {
    match mark {
        "bold" => ("**", "**"),
        "italic" => ("*", "*"),
        _ => (
            "[",
            if on {
                "]{underline=true}"
            } else {
                "]{underline=false}"
            },
        ),
    }
}

fn wrapped(line: &str, from: usize, to: usize, format: &TextFormat) -> Vec<String> {
    let (open, close) = markers(&format.mark, format.on);
    let inside = if format.mark == "underline" {
        unnested(&line[from..to])
    } else {
        line[from..to].to_string()
    };
    vec![format!("{}{open}{inside}{close}{}", &line[..from], &line[to..])]
}

fn unnested(text: &str) -> String {
    let (open, close) = markers("underline", true);
    let mut text = text.to_string();
    let mut search_end = text.len();
    while let Some(at) = text[..search_end].rfind(open) {
        if let Some((closed, closer)) = bracketed(&text, at) {
            if closer == close {
                text = format!(
                    "{}{}{}",
                    &text[..at],
                    &text[at + 1..closed],
                    &text[closed + close.len()..]
                );
            }
        }
        if at == 0 {
            break;
        }
        search_end = at;
    }
    text
}

fn unwrapped(
    line: &str,
    from: usize,
    to: usize,
    mark: &str,
    texts: &[usize],
) -> Vec<String> {
    let (open, close) = markers(mark, true);
    let opens: Vec<usize> = occurrences(line, open)
        .into_iter()
        .filter(|&at| at + open.len() <= from)
        .rev()
        .take(4)
        .collect();
    let closes: Vec<usize> = occurrences(line, close)
        .into_iter()
        .filter(|&at| at >= to)
        .take(4)
        .collect();
    let mut out = Vec::new();
    for opened in opens {
        for &closed in &closes {
            let inner = opened + open.len();
            let start = if texts.iter().any(|&at| at >= inner && at < from) {
                from
            } else {
                inner
            };
            let end = if texts.iter().any(|&at| at >= to && at < closed) {
                to
            } else {
                closed
            };
            let left = remark(&line[inner..start], open, close, mark != "underline");
            let right = remark(&line[end..closed], open, close, mark != "underline");
            let inside = if mark == "underline" {
                unnested(&line[start..end])
            } else {
                line[start..end].to_string()
            };
            out.push(format!(
                "{}{left}{inside}{right}{}",
                &line[..opened],
                &line[closed + close.len()..]
            ));
        }
    }
    out
}

fn occurrences(line: &str, token: &str) -> Vec<usize> {
    let mut out = Vec::new();
    let mut offset = 0usize;
    while offset < line.len() {
        if let Some(rel) = line[offset..].find(token) {
            let at = offset + rel;
            out.push(at);
            let step = line[at..].chars().next().map(char::len_utf8).unwrap_or(1);
            offset = at + step;
        } else {
            break;
        }
    }
    out
}

fn remark(text: &str, open: &str, close: &str, outside: bool) -> String {
    if !outside {
        return if text.is_empty() {
            String::new()
        } else {
            format!("{open}{text}{close}")
        };
    }
    let core = text.trim_matches(' ');
    if core.is_empty() {
        return text.to_string();
    }
    let lead = text.len() - text.trim_start_matches(' ').len();
    let tail = text.len() - text.trim_end_matches(' ').len();
    format!("{}{open}{core}{close}{}", &text[..lead], &text[text.len() - tail..])
}

fn compute_hunks(
    before: &str,
    after: &str,
    before_fields: Option<&[Option<String>]>,
    after_fields: Option<&[String]>,
) -> Vec<(usize, usize, String)> {
    let b_chars: Vec<char> = before.chars().collect();
    let a_chars: Vec<char> = after.chars().collect();
    let rows = b_chars.len();
    let cols = a_chars.len();

    let left: Vec<Option<&str>> = match (after_fields, before_fields) {
        (Some(_), Some(bf)) => bf.iter().map(|s| s.as_deref()).collect(),
        _ => vec![None; rows],
    };
    let mut right: Vec<Option<&str>> = vec![None; cols];
    if let Some(af) = after_fields {
        let mut named = 0usize;
        for col in 0..cols {
            if a_chars[col] == Patcher::FIELD_MARK && named < af.len() {
                right[col] = Some(af[named].as_str());
                named += 1;
            }
        }
    }
    let same = |r: usize, c: usize| b_chars[r] == a_chars[c] && left[r] == right[c];

    let field_weight = (rows + 1) as i64;
    let stride = cols + 1;
    let mut common = vec![0i64; (rows + 1) * stride];
    for r in (0..rows).rev() {
        let w = if matches!(b_chars[r], Patcher::FIELD_MARK | '\n') {
            field_weight
        } else {
            1
        };
        for c in (0..cols).rev() {
            common[r * stride + c] = if same(r, c) {
                common[(r + 1) * stride + (c + 1)] + w
            } else {
                common[(r + 1) * stride + c].max(common[r * stride + (c + 1)])
            };
        }
    }

    let mut hunks = Vec::new();
    let mut start: Option<usize> = None;
    let mut typed = String::new();
    let mut i = 0usize;
    let mut j = 0usize;
    while i < rows || j < cols {
        if i < rows && j < cols && same(i, j) {
            if let Some(s) = start.take() {
                hunks.push((s, i, std::mem::take(&mut typed)));
            }
            i += 1;
            j += 1;
            continue;
        }
        if start.is_none() {
            start = Some(i);
        }
        if j >= cols || (i < rows && common[(i + 1) * stride + j] >= common[i * stride + (j + 1)]) {
            i += 1;
        } else {
            typed.push(a_chars[j]);
            j += 1;
        }
    }
    if let Some(s) = start {
        hunks.push((s, i, typed));
    }
    hunks
}

fn parse_markup(
    value: &str,
    plain: bool,
    context: &MarkupContext,
) -> Result<Vec<Paragraph>, PatchError> {
    let origin = Origin::new("", 0, 0);
    let res = if plain {
        Markup::parse_plain_str(value, &origin, context.field_problem.as_ref()).map(|runs| {
            vec![Paragraph {
                runs,
                ..Default::default()
            }]
        })
    } else {
        Markup::parse_str(value, |_| origin.clone(), context)
    };
    res.map_err(|err| PatchError::refused(format!("the text doesn't read: {}", err.problem)))
}

fn characters(paragraph: &Paragraph) -> Vec<SourceChar> {
    let mut out = Vec::new();
    for run in &paragraph.runs {
        if let Some(field) = &run.field {
            let (s, e) = run.sources[0];
            out.push(SourceChar {
                ch: Patcher::FIELD_MARK,
                start: s,
                end: e,
                field: Some(field.clone()),
            });
            continue;
        }
        for (idx, ch) in run.text.chars().enumerate() {
            let (s, e) = run.sources[idx];
            out.push(SourceChar {
                ch,
                start: s,
                end: e,
                field: None,
            });
        }
    }
    out
}

fn plain_text(paragraph: &Paragraph) -> String {
    let mut out = String::new();
    for run in &paragraph.runs {
        if run.field.is_some() {
            out.push(Patcher::FIELD_MARK);
        } else {
            out.push_str(&run.text);
        }
    }
    out
}

fn escape(text: &str, plain: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    for (i, &ch) in chars.iter().enumerate() {
        let field = ch == '$' && i + 1 < chars.len() && chars[i + 1] == '{';
        if field || (!plain && matches!(ch, '\\' | '*' | '[' | ']')) {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

fn patch_folded(text: &str, scalar: &YamlNode, value: &str, updated: &str) -> String {
    let vb = value.as_bytes();
    let ub = updated.as_bytes();
    let mut prefix = 0usize;
    while prefix < vb.len().min(ub.len()) && vb[prefix] == ub[prefix] {
        prefix += 1;
    }
    while prefix > 0 && (!value.is_char_boundary(prefix) || !updated.is_char_boundary(prefix)) {
        prefix -= 1;
    }
    let mut suffix = 0usize;
    while suffix < vb.len().min(ub.len()) - prefix
        && vb[vb.len() - 1 - suffix] == ub[ub.len() - 1 - suffix]
    {
        suffix += 1;
    }
    while suffix > 0
        && (!value.is_char_boundary(vb.len() - suffix)
            || !updated.is_char_boundary(ub.len() - suffix))
    {
        suffix -= 1;
    }
    let typed = &updated[prefix..ub.len() - suffix];
    if typed.contains('\n') {
        return text.to_string();
    }
    let end = vb.len() - suffix;
    let source = scalar.span(text);
    let mut offset = 0usize;
    let mut start: Option<usize> = None;
    for (left, right) in line_spans(source).into_iter().skip(1) {
        let content = source[left..right].trim_start_matches(' ');
        if content.is_empty() {
            continue;
        }
        let Some(rel) = value[offset..].find(content) else {
            break;
        };
        let index = offset + rel;
        offset = index + content.len();
        if start.is_none() && index <= prefix && prefix <= offset {
            start = Some(right - (offset - prefix));
        }
        if let Some(s) = start {
            if index <= end && end <= offset {
                let replacement = splice(source, s, right - (offset - end), typed);
                return splice_node(text, scalar, &replacement);
            }
        }
    }
    text.to_string()
}

fn patch_lines(text: &str, scalar: &YamlNode, value: &str, updated: &str) -> String {
    let before: Vec<&str> = value.split('\n').collect();
    let after: Vec<&str> = updated.split('\n').collect();
    let spans = line_spans(text);
    let first_line = scalar.line();
    let Some(sample) = before.iter().position(|l| !l.trim().is_empty()) else {
        return text.to_string();
    };
    if first_line + sample >= spans.len() {
        return text.to_string();
    }
    let (sl_s, sl_e) = spans[first_line + sample];
    let sample_line = &text[sl_s..sl_e];
    let indent = leading_spaces(sample_line).saturating_sub(leading_spaces(before[sample]));
    let mut patched = text.to_string();
    if before.len() != after.len() {
        let kept = usize::from(value.ends_with('\n'));
        let end_idx = first_line + before.len() - 1 - kept;
        if first_line >= spans.len() || end_idx >= spans.len() {
            return text.to_string();
        }
        let start = spans[first_line].0;
        let end = spans[end_idx].1;
        let replacement = indented(&after[..after.len() - kept], indent);
        patched.replace_range(start..end, &replacement);
        return patched;
    }
    for index in (0..before.len()).rev() {
        if before[index] == after[index] {
            continue;
        }
        if first_line + index >= spans.len() {
            return text.to_string();
        }
        let (start, end) = spans[first_line + index];
        let repl = if after[index].is_empty() {
            String::new()
        } else {
            format!("{}{}", " ".repeat(indent), after[index])
        };
        patched.replace_range(start..end, &repl);
    }
    patched
}

fn indented(lines: &[&str], indent: usize) -> String {
    let pad = " ".repeat(indent);
    lines
        .iter()
        .map(|line| {
            if line.is_empty() {
                String::new()
            } else {
                format!("{pad}{line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn block_scalar(
    text: &str,
    scalar: &YamlNode,
    key_node: Option<&YamlNode>,
    updated: &str,
) -> String {
    let Some(key) = key_node else {
        return text.to_string();
    };
    let kept = updated.ends_with('\n');
    let body = if kept {
        &updated[..updated.len() - 1]
    } else {
        updated
    };
    let lines: Vec<&str> = body.split('\n').collect();
    let indent = key.column().saturating_sub(1) + 2;
    let stated = if lines
        .iter()
        .find(|l| !l.trim().is_empty())
        .is_some_and(|l| l.starts_with(' '))
    {
        "2"
    } else {
        ""
    };
    let is_block = matches!(
        scalar,
        YamlNode::Scalar {
            style: ScalarStyle::Literal | ScalarStyle::Folded,
            ..
        }
    );
    let source = scalar.span(text);
    let header = if is_block {
        source.split('\n').next().unwrap_or("").trim_end_matches('\r')
    } else {
        ""
    };
    let tail = match header.find([' ', '\t']) {
        Some(pos) => &header[pos..],
        None => "",
    };
    let end = if is_block && source.ends_with('\n') {
        "\n"
    } else {
        ""
    };
    let chomp = if kept { "" } else { "-" };
    let replacement = format!("|{stated}{chomp}{tail}\n{}{end}", indented(&lines, indent));
    splice_node(text, scalar, &replacement)
}

fn line_spans(text: &str) -> Vec<(usize, usize)> {
    let mut lines = Vec::new();
    let mut start = 0usize;
    let bytes = text.as_bytes();
    loop {
        let rel = text[start..].find('\n');
        let end = match rel {
            Some(off) => start + off,
            None => text.len(),
        };
        let trimmed_end = if end > start && bytes[end - 1] == b'\r' {
            end - 1
        } else {
            end
        };
        lines.push((start, trimmed_end));
        match rel {
            Some(off) => start = start + off + 1,
            None => return lines,
        }
    }
}

fn leading_spaces(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

fn double_quoted(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn text_at(text: &str, path: &str) -> Result<Option<String>, PatchError> {
    let root = parse_yaml(text)?;
    Ok(match locate(&root, path).node {
        Some(YamlNode::Scalar { value, .. }) => Some(value.clone()),
        _ => None,
    })
}

// ---- Locating nodes & splicing ----

fn parse_yaml(text: &str) -> Result<YamlNode, PatchError> {
    parse_raw_yaml(text)
        .map_err(|_| PatchError::conflict("the file doesn't read as YAML just now"))
}

struct Located<'a> {
    node: Option<&'a YamlNode>,
    key_node: Option<&'a YamlNode>,
}

fn locate<'a>(root: &'a YamlNode, path: &str) -> Located<'a> {
    let parts: Vec<&str> = path.split('.').collect();
    let mut current: Option<&'a YamlNode> = Some(root);
    let mut key_node: Option<&'a YamlNode> = None;
    let mut index = 0usize;
    while index < parts.len() {
        let Some(curr) = current else {
            return Located {
                node: None,
                key_node: None,
            };
        };
        let parent = curr;
        if let YamlNode::Sequence { children, .. } = curr {
            let mut found = None;
            for last in index..parts.len() {
                let candidate_key = parts[index..=last].join(".");
                if let Some(entry) = children.iter().find(|entry| {
                    if let YamlNode::Mapping { children: map, .. } = entry {
                        matches!(
                            map_value(map, "id"),
                            Some(YamlNode::Scalar { value, .. }) if *value == candidate_key
                        )
                    } else {
                        false
                    }
                }) {
                    found = Some(entry);
                    index = last;
                    break;
                }
            }
            current = found;
            key_node = None;
            index += 1;
            continue;
        }
        let key = parts[index];
        if let YamlNode::Mapping { children, .. } = parent {
            if let Some((k, v)) = map_entry(children, key) {
                current = Some(v);
                key_node = Some(k);
            } else if let Some(caps) = placed_entry_re().captures(key) {
                let list_key = &caps[1];
                let at: usize = caps[2].parse::<usize>().unwrap_or(1) - 1;
                if let Some(YamlNode::Sequence { children: list, .. }) =
                    map_value(children, list_key)
                {
                    current = list.get(at);
                    key_node = None;
                } else {
                    current = None;
                    key_node = None;
                }
            } else {
                current = None;
                key_node = None;
            }
        } else {
            current = None;
            key_node = None;
        }
        index += 1;
    }
    Located {
        node: current,
        key_node,
    }
}

fn placed_entry_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^(.+)\[([1-9][0-9]{0,5})\]$").expect("valid regex"))
}

fn map_entry<'a>(
    children: &'a [(YamlNode, YamlNode)],
    key: &str,
) -> Option<(&'a YamlNode, &'a YamlNode)> {
    children.iter().find_map(|(k, v)| match k {
        YamlNode::Scalar { value, .. } if value == key => Some((k, v)),
        _ => None,
    })
}

fn map_value<'a>(children: &'a [(YamlNode, YamlNode)], key: &str) -> Option<&'a YamlNode> {
    map_entry(children, key).map(|(_, v)| v)
}

fn existing(root: &YamlNode, path: &str) -> String {
    let mut current = path.to_string();
    while locate(root, &current).node.is_none() {
        if let Some(dot) = current.rfind('.') {
            current.truncate(dot);
        } else {
            break;
        }
    }
    current
}

fn expect(text: &str, node: &YamlNode, edit: &ValueEdit) -> Result<(), PatchError> {
    if edit.source.as_deref() != Some(node.span(text)) {
        return Err(conflict(edit));
    }
    Ok(())
}

fn conflict(edit: &ValueEdit) -> PatchError {
    let changed = if edit.path.is_empty() {
        "the slide"
    } else {
        &edit.path
    };
    PatchError::conflict(format!(
        "{changed} changed since the slide was drawn, so the edit was dropped"
    ))
}

fn one_line(text: &str, node: &YamlNode) -> bool {
    !node.span(text).contains('\n')
}

fn splice_node(text: &str, node: &YamlNode, replacement: &str) -> String {
    let (mut start, end) = node.extent();
    let bytes = text.as_bytes();
    if matches!(node, YamlNode::Scalar { .. }) && start == end {
        let mut colon = start;
        while colon > 0 && matches!(bytes[colon - 1], b' ' | b'\t') {
            colon -= 1;
        }
        if colon > 0 && bytes[colon - 1] == b':' {
            let mut after = colon;
            while after < bytes.len() && matches!(bytes[after], b' ' | b'\t') {
                after += 1;
            }
            let padded;
            let repl = if replacement.is_empty() {
                ""
            } else {
                padded = format!(" {replacement}");
                &padded
            };
            return splice(text, colon, after, repl);
        }
    }
    if matches!(node, YamlNode::Scalar { .. })
        && replacement.is_empty()
        && start >= 2
        && bytes[start - 1] == b' '
        && bytes[start - 2] == b':'
        && (end == bytes.len() || matches!(bytes[end], b'\n' | b'\r'))
    {
        start -= 1;
    }
    splice(text, start, end, replacement)
}

fn splice(text: &str, start: usize, end: usize, replacement: &str) -> String {
    let mut out = String::with_capacity(text.len() - (end - start) + replacement.len());
    out.push_str(&text[..start]);
    out.push_str(replacement);
    out.push_str(&text[end..]);
    out
}

fn first<F>(edit: &ValueEdit, written: F, candidates: &[String]) -> Result<String, PatchError>
where
    F: Fn(&str) -> Result<bool, PatchError>,
{
    for candidate in candidates {
        if let Ok(true) = written(candidate) {
            return Ok(candidate.clone());
        }
    }
    Err(PatchError::refused(format!(
        "{} can't be written back as it was edited, so the edit was dropped",
        edit.path
    )))
}
