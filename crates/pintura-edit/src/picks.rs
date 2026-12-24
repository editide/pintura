use chrono::NaiveDateTime;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use pintura_loader::{CommentFile as LoaderCommentFile, PickFile as LoaderPickFile};
use pintura_model::{
    GitObjects, Node, Pick, PickResolution, Presentation, Revisions, Slide, SourceFile, YamlNode,
    YamlValue, YamlWriter, parse_raw_yaml,
};

use crate::comments::{CommentChange, CommentEditor, Snapshot};
use crate::entry_list::EntryList;
use crate::patcher::{PatchError, Patcher};
use crate::transaction::{FileTransaction, files_gate};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PickChange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pick: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reopen: Option<PickUndo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shown: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub revisit: bool,
}

fn is_false(v: &bool) -> bool {
    !*v
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PickUndo {
    pub pick: String,
    pub kept: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    pub files: HashMap<String, String>,
    pub comments: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moved: Option<HashMap<String, Vec<String>>>,
}

#[derive(Debug, Clone)]
struct Entry {
    pick: Pick,
    start: usize,
    end: usize,
    indent: usize,
}

pub struct PickEditor;

impl PickEditor {
    pub const NAME: &'static str = "picks.yaml";
    pub const RESOLVED_NAME: &'static str = "picks-resolved.yaml";
    pub const NONE: &'static str = "none";

    pub fn letter(index: usize) -> String {
        ((b'A' + index as u8) as char).to_string()
    }

    pub fn slides(pick: &Pick) -> Vec<&str> {
        pick.variants.iter().map(|v| v.slide.as_str()).collect()
    }

    fn shuffled(pick: &Pick, shown: &[String]) -> bool {
        let mut a: Vec<&str> = shown.iter().map(String::as_str).collect();
        let mut b: Vec<&str> = Self::slides(pick);
        a.sort_unstable();
        b.sort_unstable();
        a == b
    }

    pub fn warnings(presentation: &Presentation) -> Vec<String> {
        let mut out = Vec::new();
        for slide in &presentation.slides {
            if let Some(rejected) = &slide.rejected {
                out.push(format!(
                    "slide {} is {}, which the reviewer rejected in pick {}",
                    slide.number, slide.id, rejected.pick
                ));
                continue;
            }
            if let Some(pick_id) = &slide.pick {
                let variants: Vec<&str> = presentation
                    .offered()
                    .into_iter()
                    .filter(|s| s.pick.as_deref() == Some(pick_id.as_str()))
                    .map(|s| s.id.as_str())
                    .collect();
                out.push(format!(
                    "slide {} is {}, the first variant of pick {pick_id}, which waits on the reviewer to keep one of {}",
                    slide.number,
                    slide.id,
                    variants.join(", ")
                ));
            }
        }
        out
    }

    pub fn apply(
        presentation: &Presentation,
        change: &PickChange,
        author: &str,
        now: NaiveDateTime,
        seen: Option<&Snapshot>,
        transaction: Option<&mut FileTransaction>,
    ) -> Result<(PickChange, HashMap<PathBuf, Option<String>>), PatchError> {
        if let Some(reopen) = &change.reopen {
            return Self::reopen(presentation, reopen, now, transaction);
        }
        if change.revisit {
            let id = change
                .pick
                .as_deref()
                .ok_or_else(|| PatchError::refused("name the pick to choose again"))?;
            return Self::revisit(presentation, id, now, transaction);
        }
        let id = change
            .pick
            .as_deref()
            .ok_or_else(|| PatchError::refused("name the pick to resolve"))?;
        Self::resolve(
            presentation,
            id,
            change.keep.as_deref(),
            change.why.as_deref(),
            change.shown.as_deref(),
            author,
            now,
            seen,
            transaction,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn resolve(
        presentation: &Presentation,
        id: &str,
        keep: Option<&str>,
        why: Option<&str>,
        shown: Option<&[String]>,
        author: &str,
        now: NaiveDateTime,
        seen: Option<&Snapshot>,
        transaction: Option<&mut FileTransaction>,
    ) -> Result<(PickChange, HashMap<PathBuf, Option<String>>), PatchError> {
        let why = why
            .map(|w| w.trim().replace("\r\n", " ").replace(['\r', '\n'], " "))
            .filter(|w| !w.is_empty());
        if keep.is_none() && why.is_none() {
            return Err(PatchError::refused("say why none of the variants will do"));
        }
        let own_tx = transaction.is_none();
        let _guard = own_tx.then(|| files_gate().lock().unwrap_or_else(|e| e.into_inner()));
        let mut local_tx = FileTransaction::new();
        let files = match transaction {
            Some(tx) => tx,
            None => &mut local_tx,
        };
        let root = Path::new(&presentation.root);
        let list = root.join("presentation.yaml");
        let picks_path = root.join(Self::NAME);
        let resolved_path = root.join(Self::RESOLVED_NAME);
        let (live, entries) = Self::parsed(files, &picks_path, root, false)?;
        let (archive, archived) = Self::parsed(files, &resolved_path, root, true)?;
        let at = entries
            .iter()
            .position(|e| e.pick.id == id)
            .ok_or_else(|| PatchError::conflict(format!("pick {id} is gone; someone resolved it")))?;
        let pick = entries[at].pick.clone();
        if let Some(k) = keep {
            if !Self::slides(&pick).contains(&k) {
                return Err(PatchError::refused(format!(
                    "{k} isn't one of pick {id}'s variants"
                )));
            }
        }
        if let Some(s) = shown {
            if !Self::shuffled(&pick, s) {
                return Err(PatchError::conflict(format!(
                    "pick {id}'s variants changed since they were shown"
                )));
            }
        }
        let kept = pick.variants[0].slide.clone();
        let others: Vec<String> = pick
            .variants
            .iter()
            .map(|v| v.slide.clone())
            .filter(|s| s != &kept)
            .collect();
        let before = entries.get(at + 1).map(|e| e.pick.id.clone());
        let mut deleted: HashMap<String, String> = HashMap::new();
        let mut moved: HashMap<String, Vec<String>> = HashMap::new();

        let res: Result<(), PatchError> = (|| {
            let list_text = files
                .read(&list)
                .map_err(|e| PatchError::refused(e.to_string()))?
                .ok_or_else(|| PatchError::conflict("presentation.yaml is gone"))?;
            files.write(&list, Some(&Patcher::settle(&list_text, id, &kept)?), "the pick")?;
            let resolution = PickResolution {
                by: Some(author.to_string()),
                date: Some(EntryList::stamp(now)),
                rev: seen.map(|s| s.rev.clone()),
                shown: shown.map(|s| s.to_vec()),
                chosen: keep.unwrap_or(Self::NONE).to_string(),
                why,
            };
            files.write(
                &picks_path,
                Self::without_entry(&live, &entries, at).as_deref(),
                "the pick",
            )?;
            let archived_text = Self::append_entry(
                &archive,
                &archived,
                &Self::archived_entry(&live, &entries[at], &resolution),
            );
            files.write(&resolved_path, Some(&archived_text), "the pick")?;
            let first = root.join("slides").join(format!("{kept}.yaml"));
            if let Some(k) = keep {
                if k != kept {
                    let chosen_path = root.join("slides").join(format!("{k}.yaml"));
                    let chosen = files
                        .read(&chosen_path)
                        .map_err(|e| PatchError::refused(e.to_string()))?
                        .ok_or_else(|| PatchError::conflict(format!("slides/{k}.yaml is gone")))?;
                    if let Some(offered) = files
                        .read(&first)
                        .map_err(|e| PatchError::refused(e.to_string()))?
                    {
                        deleted.insert(kept.clone(), offered);
                    }
                    files.write(&first, Some(&chosen), "the pick")?;
                }
            }
            for slide in &others {
                let path = root.join("slides").join(format!("{slide}.yaml"));
                if let Some(text) = files
                    .read(&path)
                    .map_err(|e| PatchError::refused(e.to_string()))?
                {
                    deleted.insert(slide.clone(), text);
                    files.write(&path, None, "the pick")?;
                }
                let ids = CommentEditor::move_slide(presentation, slide, &kept, None, Some(files))?;
                if !ids.is_empty() {
                    moved.insert(slide.clone(), ids);
                }
            }
            if keep.is_none() {
                if let Some(slide_text) = files
                    .read(&first)
                    .map_err(|e| PatchError::refused(e.to_string()))?
                {
                    let marked = format!(
                        "rejected: {}\n{}",
                        YamlWriter::text(id),
                        Self::unmarked(&slide_text, None)
                    );
                    files.write(&first, Some(&marked), "the pick")?;
                }
            }
            Ok(())
        })();

        if let Err(err) = res {
            if own_tx {
                files.restore();
            }
            return Err(err);
        }

        let undo = PickChange {
            reopen: Some(PickUndo {
                pick: id.to_string(),
                kept,
                before,
                files: deleted,
                comments: Vec::new(),
                moved: Some(moved),
            }),
            ..Default::default()
        };
        Ok((undo, files.before.clone()))
    }

    fn reopen(
        presentation: &Presentation,
        undo: &PickUndo,
        now: NaiveDateTime,
        transaction: Option<&mut FileTransaction>,
    ) -> Result<(PickChange, HashMap<PathBuf, Option<String>>), PatchError> {
        let own_tx = transaction.is_none();
        let _guard = own_tx.then(|| files_gate().lock().unwrap_or_else(|e| e.into_inner()));
        let mut local_tx = FileTransaction::new();
        let files = match transaction {
            Some(tx) => tx,
            None => &mut local_tx,
        };
        let root = Path::new(&presentation.root);
        let list = root.join("presentation.yaml");
        let picks_path = root.join(Self::NAME);
        let resolved_path = root.join(Self::RESOLVED_NAME);
        let (live, entries) = Self::parsed(files, &picks_path, root, false)?;
        let (archive, archived) = Self::parsed(files, &resolved_path, root, true)?;
        let at = archived
            .iter()
            .rposition(|e| e.pick.id == undo.pick)
            .filter(|_| !entries.iter().any(|e| e.pick.id == undo.pick))
            .ok_or_else(|| {
                PatchError::conflict(format!(
                    "pick {} isn't resolved; someone reopened it",
                    undo.pick
                ))
            })?;
        let pick = archived[at].pick.clone();
        let res_info = pick.resolved.as_ref().unwrap();
        let why = res_info.why.clone();
        let keep = if res_info.chosen == Self::NONE {
            None
        } else {
            Some(res_info.chosen.clone())
        };

        let res: Result<(), PatchError> = (|| {
            let list_text = files
                .read(&list)
                .map_err(|e| PatchError::refused(e.to_string()))?
                .ok_or_else(|| PatchError::conflict("presentation.yaml is gone"))?;
            files.write(
                &list,
                Some(&Patcher::unsettle(&list_text, &undo.kept, &undo.pick)?),
                "the pick",
            )?;
            for (slide, text) in &undo.files {
                let path = root.join("slides").join(format!("{slide}.yaml"));
                if slide != &undo.kept && path.exists() {
                    return Err(PatchError::conflict(format!(
                        "slides/{slide}.yaml exists again, so reopening pick {} was dropped",
                        undo.pick
                    )));
                }
                files.write(&path, Some(text), "the pick")?;
            }
            let index = undo
                .before
                .as_deref()
                .and_then(|b| entries.iter().position(|e| e.pick.id == b))
                .unwrap_or(entries.len());
            let first = root.join("slides").join(format!("{}.yaml", undo.kept));
            if keep.is_none() {
                if let Some(slide_text) = files
                    .read(&first)
                    .map_err(|e| PatchError::refused(e.to_string()))?
                {
                    let cleaned = Self::unmarked(&slide_text, Some(&undo.pick));
                    files.write(&first, Some(&cleaned), "the pick")?;
                }
            }
            let unresolved = Self::unresolved_entry(&archive, &archived[at]);
            let next_live = Self::insert_entry(&live, &entries, index, &unresolved);
            files.write(&picks_path, Some(&next_live), "the pick")?;
            files.write(
                &resolved_path,
                Self::without_entry(&archive, &archived, at).as_deref(),
                "the pick",
            )?;
            if !undo.comments.is_empty() {
                let many: Vec<CommentChange> = undo
                    .comments
                    .iter()
                    .map(|cid| CommentChange {
                        reopen: Some(cid.clone()),
                        ..Default::default()
                    })
                    .collect();
                CommentEditor::apply(
                    presentation,
                    &CommentChange {
                        many: Some(many),
                        ..Default::default()
                    },
                    "",
                    now,
                    None,
                    Some(files),
                )?;
            }
            if let Some(moved) = &undo.moved {
                for (slide, ids) in moved {
                    let set: HashSet<String> = ids.iter().cloned().collect();
                    CommentEditor::move_slide(
                        presentation,
                        &undo.kept,
                        slide,
                        Some(&set),
                        Some(files),
                    )?;
                }
            }
            Ok(())
        })();

        if let Err(err) = res {
            if own_tx {
                files.restore();
            }
            return Err(err);
        }

        let redo = PickChange {
            pick: Some(undo.pick.clone()),
            keep,
            why: Some(why.unwrap_or_default()),
            shown: res_info.shown.clone(),
            ..Default::default()
        };
        Ok((redo, files.before.clone()))
    }

    fn revisit(
        presentation: &Presentation,
        id: &str,
        now: NaiveDateTime,
        transaction: Option<&mut FileTransaction>,
    ) -> Result<(PickChange, HashMap<PathBuf, Option<String>>), PatchError> {
        let root = Path::new(&presentation.root);
        let resolved_picks = LoaderPickFile::load_resolved(root, root, None)
            .map_err(|e| PatchError::refused(e.to_string()))?;
        let pick = resolved_picks
            .into_iter()
            .rfind(|p| p.id == id)
            .ok_or_else(|| {
                PatchError::conflict(format!("pick {id} isn't resolved; someone reopened it"))
            })?;
        let resolved = pick.resolved.as_ref().unwrap();
        if resolved.chosen != Self::NONE {
            return Err(PatchError::refused(format!(
                "pick {id} kept {}, so there's nothing to choose again",
                resolved.chosen
            )));
        }
        let mut files: HashMap<String, String> = HashMap::new();
        let scope = if resolved.rev.is_some() && Revisions::inside(root) {
            Revisions::scope(root).ok()
        } else {
            None
        };
        let commit = match (&scope, &resolved.rev) {
            (Some(_), Some(rev)) => Revisions::commit(root, rev).ok(),
            _ => None,
        };
        for variant in pick.variants.iter().skip(1) {
            let text = match (&scope, &commit) {
                (Some(sc), Some(c)) => GitObjects::for_repo(Path::new(&sc.top))
                    .try_read_text(&format!("{c}:{}/{}.yaml", sc.slides(), variant.slide))
                    .ok()
                    .flatten(),
                _ => None,
            };
            let Some(text) = text else {
                return Err(PatchError::refused(format!(
                    "slides/{}.yaml wasn't saved when pick {id} was resolved, so its variants can't be brought back",
                    variant.slide
                )));
            };
            files.insert(variant.slide.clone(), text);
        }
        let archived_comments = LoaderCommentFile::load_resolved(root, root, None)
            .map_err(|e| PatchError::refused(e.to_string()))?;
        let comments: Vec<String> = archived_comments
            .into_iter()
            .filter(|c| {
                c.resolved.as_ref().is_some_and(|r| {
                    r.outcome == "removed" && r.date == resolved.date && files.contains_key(&c.slide)
                })
            })
            .map(|c| c.id)
            .collect();
        let undo = PickUndo {
            pick: id.to_string(),
            kept: pick.variants[0].slide.clone(),
            before: None,
            files,
            comments,
            moved: None,
        };
        Self::reopen(presentation, &undo, now, transaction)
    }

    pub fn changed_since_rejected(presentation: &Presentation, slide: &Slide) -> bool {
        let Some(rejected) = &slide.rejected else {
            return false;
        };
        let pick_id = &rejected.pick;
        let root = Path::new(&presentation.root);
        let Ok(resolved) = LoaderPickFile::load_resolved(root, root, None) else {
            return false;
        };
        let rev = resolved
            .into_iter()
            .rfind(|p| p.id == *pick_id)
            .and_then(|p| p.resolved)
            .and_then(|r| r.rev);
        let path = root.join("slides").join(format!("{}.yaml", slide.id));
        let Some(rev) = rev else {
            return false;
        };
        if !path.is_file() {
            return false;
        }
        let then: Option<String> = if Revisions::inside(root) {
            Revisions::scope(root).ok().and_then(|sc| {
                let c = Revisions::commit(root, &rev).ok()?;
                GitObjects::for_repo(Path::new(&sc.top))
                    .try_read_text(&format!("{c}:{}/{}.yaml", sc.slides(), slide.id))
                    .ok()?
            })
        } else {
            None
        };
        let Some(then) = then else {
            return false;
        };
        let Ok(now_text) = fs::read_to_string(&path) else {
            return false;
        };
        let normal = |t: &str| {
            Self::unmarked(t, Some(pick_id))
                .replace("\r\n", "\n")
                .replace('\r', "\n")
                .trim_end()
                .to_string()
        };
        normal(&now_text) != normal(&then)
    }

    fn archived_entry(text: &str, entry: &Entry, resolution: &PickResolution) -> String {
        let mut map = IndexMap::new();
        if let Some(by) = &resolution.by {
            map.insert("by".to_string(), YamlValue::from(by.as_str()));
        }
        if let Some(date) = &resolution.date {
            map.insert("date".to_string(), YamlValue::from(date.as_str()));
        }
        if let Some(rev) = &resolution.rev {
            map.insert("rev".to_string(), YamlValue::from(rev.as_str()));
        }
        if let Some(shown) = &resolution.shown {
            let mut smap = IndexMap::new();
            for (idx, slide) in shown.iter().enumerate() {
                smap.insert(Self::letter(idx), YamlValue::from(slide.as_str()));
            }
            map.insert("shown".to_string(), YamlValue::Map(smap));
        }
        map.insert("chosen".to_string(), YamlValue::from(resolution.chosen.as_str()));
        if let Some(why) = &resolution.why {
            map.insert("why".to_string(), YamlValue::from(why.as_str()));
        }
        let lines = Self::dedented(text[entry.start..entry.end].trim_end(), entry.indent);
        let mut keys = 1usize;
        while keys < lines.len() && lines.as_bytes()[keys] == b' ' {
            keys += 1;
        }
        let mut outer = IndexMap::new();
        outer.insert("resolved".to_string(), YamlValue::Map(map));
        let resolved_item = YamlWriter::item(&outer);
        let resolved = &resolved_item[2..];
        let extra = " ".repeat(keys.saturating_sub(2));
        let shifted: String = resolved
            .split('\n')
            .enumerate()
            .map(|(i, line)| {
                if i == 0 || line.is_empty() {
                    line.to_string()
                } else {
                    format!("{extra}{line}")
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        format!("{lines}\n{}{shifted}", " ".repeat(keys))
    }

    fn unmarked(text: &str, pick: Option<&str>) -> String {
        let Ok(YamlNode::Mapping { children, .. }) = parse_raw_yaml(text) else {
            return text.to_string();
        };
        let found = children.iter().find_map(|(k, v)| match (k, v) {
            (
                YamlNode::Scalar { value: key, .. },
                YamlNode::Scalar { value: val, .. },
            ) if key == "rejected" && pick.is_none_or(|p| p == val) => Some((k, v)),
            _ => None,
        });
        let Some((key, value)) = found else {
            return text.to_string();
        };
        let start = EntryList::line_start(text, key.start_byte());
        let after_val = value.end_byte().min(text.len());
        match text[after_val..].find('\n') {
            Some(off) => format!("{}{}", &text[..start], &text[after_val + off + 1..]),
            None => text[..start].to_string(),
        }
    }

    fn unresolved_entry(text: &str, entry: &Entry) -> String {
        let lines = Self::dedented(text[entry.start..entry.end].trim_end(), entry.indent);
        let Ok(YamlNode::Sequence { children, .. }) = parse_raw_yaml(&lines) else {
            return lines;
        };
        let Some(YamlNode::Mapping { children: map, .. }) = children.first() else {
            return lines;
        };
        let Some((key, value)) = map
            .iter()
            .find(|(k, _)| matches!(k, YamlNode::Scalar { value, .. } if value == "resolved"))
        else {
            return lines;
        };
        let start = EntryList::line_start(&lines, key.start_byte());
        let val_end = value.end_byte().min(lines.len());
        let end = match lines[val_end..].find('\n') {
            Some(off) => val_end + off + 1,
            None => lines.len(),
        };
        format!("{}{}", &lines[..start], &lines[end..])
            .trim_end()
            .to_string()
    }

    fn dedented(lines: &str, indent: usize) -> String {
        if indent == 0 {
            return lines.to_string();
        }
        lines
            .split('\n')
            .map(|line| {
                if line.len() >= indent && line[..indent].trim().is_empty() {
                    &line[indent..]
                } else {
                    line.trim_start()
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn indented(lines: &str, indent: usize) -> String {
        let margin = " ".repeat(indent);
        lines
            .split('\n')
            .map(|line| {
                if line.is_empty() {
                    String::new()
                } else {
                    format!("{margin}{line}")
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn append_entry(text: &str, entries: &[Entry], lines: &str) -> String {
        EntryList::append(text, entries.len(), lines)
    }

    fn insert_entry(text: &str, entries: &[Entry], index: usize, lines: &str) -> String {
        let indented = if entries.is_empty() {
            lines.to_string()
        } else {
            Self::indented(lines, entries[0].indent)
        };
        let starts: Vec<usize> = entries.iter().map(|e| e.start).collect();
        EntryList::insert(text, &starts, index, &indented)
    }

    fn without_entry(text: &str, entries: &[Entry], index: usize) -> Option<String> {
        let starts: Vec<usize> = entries.iter().map(|e| e.start).collect();
        EntryList::without(text, &starts, index)
    }

    fn parsed(
        files: &mut FileTransaction,
        path: &Path,
        root: &Path,
        archive: bool,
    ) -> Result<(String, Vec<Entry>), PatchError> {
        let Some(text) = files
            .read(path)
            .map_err(|e| PatchError::refused(e.to_string()))?
        else {
            return Ok((String::new(), Vec::new()));
        };
        let doc = SourceFile::for_path(path, root, None)
            .load_text(text.clone(), "picks")
            .map_err(|e| PatchError::refused(e.to_string()))?;
        let entries = Self::read_entries(&doc, archive)?;
        Ok((text, entries))
    }

    fn read_entries(doc: &Node, archive: bool) -> Result<Vec<Entry>, PatchError> {
        match &doc.yaml {
            YamlNode::Mapping { children, .. } if children.is_empty() => return Ok(Vec::new()),
            YamlNode::Scalar { value, .. } if value.is_empty() => return Ok(Vec::new()),
            _ => {}
        }
        let picks = LoaderPickFile::read_node(doc, archive)
            .map_err(|e| PatchError::refused(e.to_string()))?;
        let list = doc
            .as_list()
            .map_err(|e| PatchError::refused(e.to_string()))?;
        let text = &doc.file.text;
        let mut out = Vec::with_capacity(picks.len());
        for (pick, node) in picks.into_iter().zip(list) {
            let (start, end) = node.extent();
            let line = EntryList::line_start(text, start);
            let dash = text[line..].find('-').map(|off| line + off).unwrap_or(line);
            out.push(Entry {
                pick,
                start: line,
                end,
                indent: dash - line,
            });
        }
        Ok(out)
    }
}

pub struct PickList;

impl PickList {
    pub fn write(
        presentation: &Presentation,
        as_json: bool,
        output: &mut dyn Write,
    ) -> Result<i32, String> {
        let picks = &presentation.picks;
        if as_json {
            let s = serde_json::to_string(picks).map_err(|e| e.to_string())?;
            writeln!(output, "{s}").map_err(|e| e.to_string())?;
            return Ok(0);
        }
        if picks.is_empty() {
            writeln!(output, "no open picks").map_err(|e| e.to_string())?;
            return Ok(0);
        }
        for pick in picks {
            let placed = presentation
                .slides
                .iter()
                .find(|s| s.pick.as_deref() == Some(pick.id.as_str()));
            let where_at = match placed {
                None => "not in slides".to_string(),
                Some(s) => format!("slide {}", s.number),
            };
            writeln!(output, "{}  {where_at}{}", pick.id, Self::offered(pick))
                .map_err(|e| e.to_string())?;
            Self::write_variants(pick, output)?;
        }
        let plural = if picks.len() == 1 { "" } else { "s" };
        writeln!(
            output,
            "{} open pick{plural} in {}, each waiting on the reviewer to keep a variant in the preview.",
            picks.len(),
            picks[0].origin.file
        )
        .map_err(|e| e.to_string())?;
        Ok(0)
    }

    pub fn write_resolved(
        root: &Path,
        as_json: bool,
        output: &mut dyn Write,
    ) -> Result<i32, String> {
        let cwd = std::env::current_dir().unwrap_or_else(|_| root.to_path_buf());
        let resolved = LoaderPickFile::load_resolved(root, &cwd, None)
            .map_err(|e| e.to_string())?;
        if as_json {
            let s = serde_json::to_string(&resolved).map_err(|e| e.to_string())?;
            writeln!(output, "{s}").map_err(|e| e.to_string())?;
            return Ok(0);
        }
        if resolved.is_empty() {
            writeln!(output, "no resolved picks").map_err(|e| e.to_string())?;
            return Ok(0);
        }
        for pick in &resolved {
            let res = pick.resolved.as_ref().unwrap();
            let by = match (&res.by, &res.date) {
                (None, _) => String::new(),
                (Some(b), None) => format!(" by {b}"),
                (Some(b), Some(d)) => format!(" by {b}, {d}"),
            };
            let at = match &res.rev {
                None => String::new(),
                Some(r) => format!(" at {r}"),
            };
            let kept = if res.chosen == PickEditor::NONE {
                "kept none".to_string()
            } else {
                format!("kept {}", res.chosen)
            };
            writeln!(output, "{}  {kept}{by}{at}", pick.id).map_err(|e| e.to_string())?;
            Self::write_variants(pick, output)?;
            if let Some(shown) = &res.shown {
                let parts: Vec<String> = shown
                    .iter()
                    .enumerate()
                    .map(|(i, s)| format!("{} {s}", PickEditor::letter(i)))
                    .collect();
                writeln!(output, "    shown: {}", parts.join(", ")).map_err(|e| e.to_string())?;
            }
            if let Some(why) = &res.why {
                writeln!(output, "    why: {why}").map_err(|e| e.to_string())?;
            }
            writeln!(output).map_err(|e| e.to_string())?;
        }
        let none = resolved
            .iter()
            .filter(|p| p.resolved.as_ref().is_some_and(|r| r.chosen == PickEditor::NONE))
            .count();
        let plural = if resolved.len() == 1 { "" } else { "s" };
        writeln!(
            output,
            "{} resolved pick{plural}: {} kept a variant, {none} kept none.",
            resolved.len(),
            resolved.len() - none
        )
        .map_err(|e| e.to_string())?;
        Ok(0)
    }

    fn offered(pick: &Pick) -> String {
        match (&pick.by, &pick.date) {
            (None, _) => String::new(),
            (Some(b), None) => format!("  by {b}"),
            (Some(b), Some(d)) => format!("  by {b}, {d}"),
        }
    }

    fn write_variants(pick: &Pick, output: &mut dyn Write) -> Result<(), String> {
        let width = pick
            .variants
            .iter()
            .map(|v| v.slide.len())
            .max()
            .unwrap_or(0);
        for v in &pick.variants {
            let mark = if pick.resolved.as_ref().is_some_and(|r| r.chosen == v.slide) {
                "* "
            } else {
                "  "
            };
            writeln!(output, "  {mark}{:<width$}  {}", v.slide, v.intent)
                .map_err(|e| e.to_string())?;
        }
        if pick.resolved.is_none() {
            writeln!(output).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}
