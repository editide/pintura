use chrono::NaiveDateTime;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use pintura_loader::{CommentFile as LoaderCommentFile, PresentationLoader};
use pintura_model::{
    Comment, Node, Origin, Presentation, Reply, Resolution, Revisions, SlideSelection, SourceFile,
    YamlNode, YamlValue, YamlWriter, json,
};
use pintura_scene::SceneBuilder;

use crate::entry_list::EntryList;
use crate::patcher::PatchError;
use crate::transaction::{FileTransaction, files_gate};

/// The commit a deck was at and what had changed since, as a reviewer saw it.
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub rev: String,
    pub shared: bool,
    pub slides: HashSet<String>,
}

impl Snapshot {
    pub fn uncommitted(&self, slide: &str) -> bool {
        self.shared || self.slides.contains(slide)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommentChange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub add: Option<Comment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remove: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub revert: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restore: Option<Comment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub many: Option<Vec<CommentChange>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolve: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reopen: Option<String>,
}

fn is_false(v: &bool) -> bool {
    !*v
}

impl CommentChange {
    pub fn kinds(&self) -> usize {
        usize::from(self.add.is_some())
            + usize::from(self.remove.is_some())
            + usize::from(self.id.is_some())
            + usize::from(self.reply.is_some())
            + usize::from(self.restore.is_some())
            + usize::from(self.many.is_some())
            + usize::from(self.resolve.is_some())
            + usize::from(self.reopen.is_some())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommentEntry {
    pub id: String,
    pub slide: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub element: Option<String>,
    #[serde(with = "json::vec_f64")]
    pub at: Vec<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub done: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skipped: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replies: Option<Vec<Reply>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
}

pub const COMMENT_OUTCOMES: &[&str] = &[
    "accepted",
    "partly",
    "reverted",
    "skipped",
    "withdrawn",
    "removed",
];

const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";

#[derive(Debug, Clone)]
struct Entry {
    comment: Comment,
    start: usize,
}

struct Texts {
    live: String,
    entries: Vec<Entry>,
    archive: String,
    archived: Vec<Entry>,
}

pub struct CommentEditor;

impl CommentEditor {
    pub const NAME: &'static str = "comments.yaml";
    pub const RESOLVED_NAME: &'static str = "comments-resolved.yaml";

    pub fn apply(
        presentation: &Presentation,
        change: &CommentChange,
        author: &str,
        now: NaiveDateTime,
        seen: Option<&Snapshot>,
        transaction: Option<&mut FileTransaction>,
    ) -> Result<CommentChange, PatchError> {
        if let Some(many) = &change.many {
            let own_tx = transaction.is_none();
            let _guard = own_tx.then(|| files_gate().lock().unwrap_or_else(|e| e.into_inner()));
            let mut local_tx = FileTransaction::new();
            let files = match transaction {
                Some(tx) => tx,
                None => &mut local_tx,
            };
            let mut undos = Vec::new();
            for each in many {
                match Self::apply_inner(presentation, each, author, now, seen, files) {
                    Ok(u) => undos.insert(0, u),
                    Err(err) => {
                        if own_tx {
                            files.restore();
                        }
                        return Err(err);
                    }
                }
            }
            return Ok(CommentChange {
                many: Some(undos),
                ..Default::default()
            });
        }
        let own_tx = transaction.is_none();
        let _guard = own_tx.then(|| files_gate().lock().unwrap_or_else(|e| e.into_inner()));
        let mut local_tx = FileTransaction::new();
        let files = match transaction {
            Some(tx) => tx,
            None => &mut local_tx,
        };
        match Self::apply_inner(presentation, change, author, now, seen, files) {
            Ok(undo) => Ok(undo),
            Err(err) => {
                if own_tx {
                    files.restore();
                }
                Err(err)
            }
        }
    }

    fn apply_inner(
        presentation: &Presentation,
        change: &CommentChange,
        author: &str,
        now: NaiveDateTime,
        seen: Option<&Snapshot>,
        files: &mut FileTransaction,
    ) -> Result<CommentChange, PatchError> {
        if let Some(many) = &change.many {
            let mut undos = Vec::new();
            for each in many {
                undos.insert(0, Self::apply_inner(presentation, each, author, now, seen, files)?);
            }
            return Ok(CommentChange {
                many: Some(undos),
                ..Default::default()
            });
        }
        if let Some(reopen) = &change.reopen {
            return Self::reopen_inner(presentation, reopen, change.before.as_deref(), files);
        }
        if let Some(resolve) = &change.resolve {
            let (_, undo) =
                Self::resolve_inner(presentation, resolve, author, now, seen, None, files)?;
            return Ok(undo);
        }
        Self::rewrite_inner(presentation, files, |t| {
            if let Some(draft) = &change.add {
                let comment = Self::draft(presentation, draft, &t, author, now, seen)?;
                let index = change
                    .before
                    .as_deref()
                    .and_then(|b| t.entries.iter().position(|e| e.comment.id == b))
                    .unwrap_or_else(|| Self::in_deck_order(presentation, &t.entries, &comment.slide));
                let live = Self::insert_entry(&t.live, &t.entries, index, &comment);
                return Ok((
                    Some(live),
                    Some(t.archive.clone()),
                    CommentChange {
                        remove: Some(comment.id),
                        ..Default::default()
                    },
                ));
            }
            let id = change
                .remove
                .as_deref()
                .or(change.id.as_deref())
                .or(change.reply.as_deref())
                .or_else(|| change.restore.as_ref().map(|c| c.id.as_str()))
                .ok_or_else(|| PatchError::refused("comment change carries no id"))?;
            let at = Self::find(&t.entries, id)?;
            let existing = t.entries[at].comment.clone();
            if change.remove.is_some() {
                let next = t.entries.get(at + 1).map(|e| e.comment.id.clone());
                let live = Self::without_entry(&t.live, &t.entries, at);
                return Ok((
                    live,
                    Some(t.archive.clone()),
                    CommentChange {
                        add: Some(existing),
                        before: next,
                        ..Default::default()
                    },
                ));
            }
            let changed = if let Some(restore) = &change.restore {
                let mut c = existing.clone();
                c.text = Self::words(Some(&restore.text))?;
                c.done = restore.done.clone();
                c.skipped = restore.skipped.clone();
                c.replies = restore.replies.clone().filter(|r| !r.is_empty());
                c
            } else if change.reply.is_some() {
                let ans = Self::answer(&existing, change, author, now, seen)?;
                let mut c = existing.clone();
                let mut replies = c.replies.unwrap_or_default();
                replies.push(ans);
                c.replies = Some(replies);
                c
            } else {
                Self::reworded(&existing, Self::words(change.text.as_deref())?)
            };
            let live = Self::replace_entry(&t.live, &t.entries, at, &changed);
            Ok((
                Some(live),
                Some(t.archive.clone()),
                CommentChange {
                    restore: Some(existing),
                    ..Default::default()
                },
            ))
        })
    }

    fn resolve_inner(
        presentation: &Presentation,
        id: &str,
        author: &str,
        now: NaiveDateTime,
        seen: Option<&Snapshot>,
        outcome: Option<&str>,
        files: &mut FileTransaction,
    ) -> Result<(Comment, CommentChange), PatchError> {
        Self::rewrite_inner(presentation, files, |t| {
            let at = Self::find(&t.entries, id)?;
            let existing = t.entries[at].comment.clone();
            let before = t.entries.get(at + 1).map(|e| e.comment.id.clone());
            let mut archived = existing.clone();
            archived.resolved = Some(Resolution {
                by: Some(author.to_string()),
                date: Some(EntryList::stamp(now)),
                rev: seen.map(|s| s.rev.clone()),
                uncommitted: seen.is_some_and(|s| s.uncommitted(&existing.slide)),
                outcome: outcome
                    .map(str::to_string)
                    .unwrap_or_else(|| Self::outcome(&existing).to_string()),
            });
            let live = Self::without_entry(&t.live, &t.entries, at);
            let archive = Self::insert_entry(&t.archive, &t.archived, t.archived.len(), &archived);
            let undo = CommentChange {
                reopen: Some(id.to_string()),
                before,
                ..Default::default()
            };
            Ok((live, Some(archive), (archived, undo)))
        })
    }

    fn reopen_inner(
        presentation: &Presentation,
        id: &str,
        before: Option<&str>,
        files: &mut FileTransaction,
    ) -> Result<CommentChange, PatchError> {
        Self::rewrite_inner(presentation, files, |t| {
            let at = t
                .archived
                .iter()
                .rposition(|e| e.comment.id == id)
                .ok_or_else(|| {
                    PatchError::conflict(format!("comment {id} isn't resolved; someone reopened it"))
                })?;
            if t.entries.iter().any(|e| e.comment.id == id) {
                return Err(PatchError::conflict(format!(
                    "comment {id} is already there"
                )));
            }
            let mut comment = t.archived[at].comment.clone();
            comment.resolved = None;
            let index = before
                .and_then(|b| t.entries.iter().position(|e| e.comment.id == b))
                .unwrap_or_else(|| Self::in_deck_order(presentation, &t.entries, &comment.slide));
            let live = Self::insert_entry(&t.live, &t.entries, index, &comment);
            let archive = Self::without_entry(&t.archive, &t.archived, at);
            Ok((
                Some(live),
                archive,
                CommentChange {
                    resolve: Some(id.to_string()),
                    ..Default::default()
                },
            ))
        })
    }

    pub fn outcome(comment: &Comment) -> &'static str {
        if comment
            .replies
            .as_ref()
            .is_some_and(|r| r.iter().any(|rep| rep.revert))
        {
            return "reverted";
        }
        if comment.last_done().is_none() && comment.last_skipped().is_none() {
            return "withdrawn";
        }
        if comment.replies.as_ref().is_some_and(|r| !r.is_empty()) {
            return "partly";
        }
        if comment.done.is_some() {
            "accepted"
        } else {
            "skipped"
        }
    }

    pub fn remove_slide(
        presentation: &Presentation,
        slide: &str,
        author: &str,
        now: NaiveDateTime,
        seen: Option<&Snapshot>,
        transaction: Option<&mut FileTransaction>,
    ) -> Result<Vec<Comment>, PatchError> {
        let root = Path::new(&presentation.root);
        let existing = LoaderCommentFile::load(root, root, None)
            .map_err(|e| PatchError::refused(e.to_string()))?;
        let matching: Vec<String> = existing
            .into_iter()
            .filter(|c| c.slide == slide)
            .map(|c| c.id)
            .collect();
        let _guard = transaction
            .is_none()
            .then(|| files_gate().lock().unwrap_or_else(|e| e.into_inner()));
        let mut local_tx = FileTransaction::new();
        let files = match transaction {
            Some(tx) => tx,
            None => &mut local_tx,
        };
        let mut removed = Vec::new();
        for id in matching {
            let (archived, _) =
                Self::resolve_inner(presentation, &id, author, now, seen, Some("removed"), files)?;
            removed.push(archived);
        }
        Ok(removed)
    }

    pub fn move_slide(
        presentation: &Presentation,
        from: &str,
        to: &str,
        only: Option<&HashSet<String>>,
        transaction: Option<&mut FileTransaction>,
    ) -> Result<Vec<String>, PatchError> {
        let own_tx = transaction.is_none();
        let _guard = own_tx.then(|| files_gate().lock().unwrap_or_else(|e| e.into_inner()));
        let mut local_tx = FileTransaction::new();
        let files = match transaction {
            Some(tx) => tx,
            None => &mut local_tx,
        };
        let res = Self::rewrite_inner(presentation, files, |t| {
            let mut text = t.live.clone();
            let mut moved = Vec::new();
            for at in (0..t.entries.len()).rev() {
                let c = &t.entries[at].comment;
                if c.slide == from && only.is_none_or(|set| set.contains(&c.id)) {
                    let mut updated = c.clone();
                    updated.slide = to.to_string();
                    text = Self::replace_entry(&text, &t.entries, at, &updated);
                    moved.insert(0, c.id.clone());
                }
            }
            Ok((Some(text), Some(t.archive.clone()), moved))
        });
        if res.is_err() && own_tx {
            files.restore();
        }
        res
    }

    pub fn author(root: &Path) -> String {
        let (name, _) = Revisions::identity(root);
        if !name.is_empty() {
            return name;
        }
        std::env::var("USER")
            .or_else(|_| std::env::var("USERNAME"))
            .unwrap_or_default()
    }

    fn find(entries: &[Entry], id: &str) -> Result<usize, PatchError> {
        entries
            .iter()
            .position(|e| e.comment.id == id)
            .ok_or_else(|| PatchError::conflict(format!("comment {id} is gone; someone resolved it")))
    }

    fn rewrite_inner<T, F>(
        presentation: &Presentation,
        files: &mut FileTransaction,
        change: F,
    ) -> Result<T, PatchError>
    where
        F: FnOnce(Texts) -> Result<(Option<String>, Option<String>, T), PatchError>,
    {
        let root = Path::new(&presentation.root);
        let live_path = root.join(Self::NAME);
        let archive_path = root.join(Self::RESOLVED_NAME);
        let (live, entries) = Self::read_file(files, &live_path, root, false)?;
        let (archive, archived) = Self::read_file(files, &archive_path, root, true)?;
        let (written_live, written_archive, answer) = change(Texts {
            live: live.clone(),
            entries,
            archive: archive.clone(),
            archived,
        })?;
        let live_changed = written_live.as_deref() != Some(live.as_str())
            && !(written_live.is_none() && live.is_empty());
        let archive_changed = written_archive.as_deref() != Some(archive.as_str())
            && !(written_archive.is_none() && archive.is_empty());
        if live_changed {
            files.write(&live_path, written_live.as_deref(), "the comment")?;
        }
        if archive_changed {
            files.write(&archive_path, written_archive.as_deref(), "the comment")?;
        }
        Ok(answer)
    }

    fn read_file(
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
            .load_text(text.clone(), "comments")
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
        let comments = LoaderCommentFile::read_node(doc, archive)
            .map_err(|e| PatchError::refused(e.to_string()))?;
        let list = doc
            .as_list()
            .map_err(|e| PatchError::refused(e.to_string()))?;
        let text = &doc.file.text;
        let mut out = Vec::with_capacity(comments.len());
        for (comment, node) in comments.into_iter().zip(list) {
            let (start, _) = node.extent();
            out.push(Entry {
                comment,
                start: EntryList::line_start(text, start),
            });
        }
        Ok(out)
    }

    fn answer(
        comment: &Comment,
        change: &CommentChange,
        author: &str,
        now: NaiveDateTime,
        seen: Option<&Snapshot>,
    ) -> Result<Reply, PatchError> {
        if comment.last_done().is_none() && comment.last_skipped().is_none() {
            return Err(PatchError::conflict(format!(
                "comment {} still waits on an agent; reword it instead",
                comment.id
            )));
        }
        if change.revert && comment.last_done().is_none() {
            return Err(PatchError::conflict(format!(
                "comment {} was skipped, so there's nothing to revert",
                comment.id
            )));
        }
        let text = if change.revert
            && change.text.as_deref().is_none_or(|t| t.trim().is_empty())
        {
            None
        } else {
            Some(Self::words(change.text.as_deref())?)
        };
        Ok(Reply {
            by: Some(author.to_string()),
            date: Some(EntryList::stamp(now)),
            rev: seen.map(|s| s.rev.clone()),
            uncommitted: seen.is_some_and(|s| s.uncommitted(&comment.slide)),
            text,
            revert: change.revert,
            done: None,
            skipped: None,
        })
    }

    fn reworded(comment: &Comment, text: String) -> Comment {
        let mut out = comment.clone();
        if let Some(replies) = &mut out.replies {
            if let Some(last) = replies.last_mut() {
                last.text = Some(text);
                last.done = None;
                last.skipped = None;
                return out;
            }
        }
        out.text = text;
        out.done = None;
        out.skipped = None;
        out
    }

    fn draft(
        presentation: &Presentation,
        draft: &Comment,
        files: &Texts,
        author: &str,
        now: NaiveDateTime,
        seen: Option<&Snapshot>,
    ) -> Result<Comment, PatchError> {
        let fresh = draft.id.is_empty();
        let slide = presentation.find(&draft.slide);
        if fresh && slide.is_none() {
            return Err(PatchError::refused(format!("no slide {}", draft.slide)));
        }
        if fresh {
            if let (Some(element), Some(s)) = (&draft.element, slide) {
                if s.error.is_none() {
                    if let Ok(scene) = SceneBuilder::build(presentation, s) {
                        if !scene.items.iter().any(|item| item.id == *element) {
                            return Err(PatchError::refused(format!(
                                "no element {element} on {}",
                                s.id
                            )));
                        }
                    }
                }
            }
        }
        if draft.at.len() != 2 || !draft.at[0].is_finite() || !draft.at[1].is_finite() {
            return Err(PatchError::refused("a comment's at is [x, y] in points"));
        }
        if !fresh && files.entries.iter().any(|e| e.comment.id == draft.id) {
            return Err(PatchError::conflict(format!(
                "comment {} is already there",
                draft.id
            )));
        }
        let taken: HashSet<&str> = files
            .entries
            .iter()
            .chain(&files.archived)
            .map(|e| e.comment.id.as_str())
            .collect();
        let round1 = |v: f64| {
            let r = (v * 10.0).round() / 10.0;
            if r == 0.0 { 0.0 } else { r }
        };
        let mut out = draft.clone();
        out.id = if fresh {
            Self::new_id(&taken)
        } else {
            draft.id.clone()
        };
        out.at = vec![round1(draft.at[0]), round1(draft.at[1])];
        out.by = draft.by.clone().or_else(|| Some(author.to_string()));
        out.date = draft.date.clone().or_else(|| Some(EntryList::stamp(now)));
        out.rev = if fresh {
            seen.map(|s| s.rev.clone())
        } else {
            draft.rev.clone()
        };
        out.uncommitted = if fresh {
            seen.is_some_and(|s| s.uncommitted(&draft.slide))
        } else {
            draft.uncommitted
        };
        out.text = Self::words(Some(&draft.text))?;
        out.resolved = None;
        Ok(out)
    }

    fn words(text: Option<&str>) -> Result<String, PatchError> {
        let normalized = text
            .unwrap_or("")
            .trim()
            .replace("\r\n", "\n")
            .replace('\r', "\n");
        if normalized.is_empty() {
            Err(PatchError::refused("a comment needs words"))
        } else {
            Ok(normalized)
        }
    }

    fn new_id(taken: &HashSet<&str>) -> String {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let seed_base = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x517cc1b727220a95);
        loop {
            let mut z = seed_base
                .wrapping_add(COUNTER.fetch_add(1, Ordering::Relaxed).wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let mut id = String::with_capacity(4);
            for _ in 0..4 {
                z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
                z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
                let idx = ((z ^ (z >> 31)) as usize) % ALPHABET.len();
                id.push(ALPHABET[idx] as char);
            }
            if id.as_bytes()[0].is_ascii_alphabetic() && !taken.contains(id.as_str()) {
                return id;
            }
        }
    }

    fn in_deck_order(presentation: &Presentation, entries: &[Entry], slide: &str) -> usize {
        let order: Vec<&str> = presentation
            .offered()
            .into_iter()
            .map(|s| s.id.as_str())
            .collect();
        let place = order
            .iter()
            .position(|&id| id == slide)
            .map(|p| p as isize)
            .unwrap_or(-1);
        entries
            .iter()
            .position(|e| {
                let p = order
                    .iter()
                    .position(|&id| id == e.comment.slide)
                    .map(|i| i as isize)
                    .unwrap_or(-1);
                p > place
            })
            .unwrap_or(entries.len())
    }

    fn render(comment: &Comment) -> String {
        let mut map = IndexMap::new();
        map.insert("id".to_string(), YamlValue::from(comment.id.as_str()));
        map.insert("slide".to_string(), YamlValue::from(comment.slide.as_str()));
        if let Some(el) = &comment.element {
            map.insert("element".to_string(), YamlValue::from(el.as_str()));
        }
        map.insert(
            "at".to_string(),
            YamlValue::List(vec![
                YamlValue::Float(comment.at[0]),
                YamlValue::Float(comment.at[1]),
            ]),
        );
        if let Some(by) = &comment.by {
            map.insert("by".to_string(), YamlValue::from(by.as_str()));
        }
        if let Some(date) = &comment.date {
            map.insert("date".to_string(), YamlValue::from(date.as_str()));
        }
        Self::insert_seen(&mut map, comment.rev.as_deref(), comment.uncommitted);
        map.insert("text".to_string(), YamlValue::from(comment.text.as_str()));
        if let Some(done) = &comment.done {
            map.insert("done".to_string(), YamlValue::from(done.as_str()));
        }
        if let Some(skipped) = &comment.skipped {
            map.insert("skipped".to_string(), YamlValue::from(skipped.as_str()));
        }
        let mut rendered = YamlWriter::item(&map);
        if let Some(replies) = &comment.replies {
            if !replies.is_empty() {
                let mut reply_lines = Vec::new();
                for reply in replies {
                    for line in YamlWriter::item(&Self::render_reply(reply)).split('\n') {
                        if line.is_empty() {
                            reply_lines.push(String::new());
                        } else {
                            reply_lines.push(format!("    {line}"));
                        }
                    }
                }
                rendered.push_str("\n  replies:\n");
                rendered.push_str(&reply_lines.join("\n"));
            }
        }
        if let Some(resolved) = &comment.resolved {
            let mut res_map = IndexMap::new();
            if let Some(by) = &resolved.by {
                res_map.insert("by".to_string(), YamlValue::from(by.as_str()));
            }
            if let Some(date) = &resolved.date {
                res_map.insert("date".to_string(), YamlValue::from(date.as_str()));
            }
            Self::insert_seen(&mut res_map, resolved.rev.as_deref(), resolved.uncommitted);
            res_map.insert(
                "outcome".to_string(),
                YamlValue::from(resolved.outcome.as_str()),
            );
            let mut outer = IndexMap::new();
            outer.insert("resolved".to_string(), YamlValue::Map(res_map));
            let item = YamlWriter::item(&outer);
            rendered.push_str("\n  ");
            rendered.push_str(&item[2..]);
        }
        rendered
    }

    fn insert_seen(map: &mut IndexMap<String, YamlValue>, rev: Option<&str>, uncommitted: bool) {
        if let Some(r) = rev {
            map.insert("rev".to_string(), YamlValue::from(r));
        }
        if uncommitted {
            map.insert("uncommitted".to_string(), YamlValue::Bool(true));
        }
    }

    fn render_reply(reply: &Reply) -> IndexMap<String, YamlValue> {
        let mut map = IndexMap::new();
        if let Some(by) = &reply.by {
            map.insert("by".to_string(), YamlValue::from(by.as_str()));
        }
        if let Some(date) = &reply.date {
            map.insert("date".to_string(), YamlValue::from(date.as_str()));
        }
        Self::insert_seen(&mut map, reply.rev.as_deref(), reply.uncommitted);
        if let Some(text) = &reply.text {
            map.insert("text".to_string(), YamlValue::from(text.as_str()));
        }
        if reply.revert {
            map.insert("revert".to_string(), YamlValue::Bool(true));
        }
        if let Some(done) = &reply.done {
            map.insert("done".to_string(), YamlValue::from(done.as_str()));
        }
        if let Some(skipped) = &reply.skipped {
            map.insert("skipped".to_string(), YamlValue::from(skipped.as_str()));
        }
        map
    }

    fn insert_entry(text: &str, entries: &[Entry], index: usize, comment: &Comment) -> String {
        let starts: Vec<usize> = entries.iter().map(|e| e.start).collect();
        EntryList::insert(text, &starts, index, &Self::render(comment))
    }

    fn without_entry(text: &str, entries: &[Entry], index: usize) -> Option<String> {
        let starts: Vec<usize> = entries.iter().map(|e| e.start).collect();
        EntryList::without(text, &starts, index)
    }

    fn replace_entry(text: &str, entries: &[Entry], index: usize, comment: &Comment) -> String {
        let start = entries[index].start;
        let mut end = if index + 1 < entries.len() {
            entries[index + 1].start
        } else {
            text.len()
        };
        while end > start && text[..end].chars().next_back().is_some_and(char::is_whitespace) {
            let ch = text[..end].chars().next_back().unwrap();
            end -= ch.len_utf8();
        }
        format!("{}{}{}", &text[..start], Self::render(comment), &text[end..])
    }
}

pub struct CommentList;

impl CommentList {
    pub fn entries(presentation: &Presentation) -> Vec<CommentEntry> {
        let order: Vec<&str> = presentation
            .offered()
            .into_iter()
            .map(|s| s.id.as_str())
            .collect();
        let mut items: Vec<(usize, &Comment)> = presentation
            .comments
            .iter()
            .map(|c| {
                let place = order
                    .iter()
                    .position(|&id| id == c.slide)
                    .unwrap_or(usize::MAX);
                (place, c)
            })
            .collect();
        items.sort_by_key(|(place, _)| *place);
        items
            .into_iter()
            .map(|(_, c)| {
                let target = Self::target(presentation, c);
                CommentEntry {
                    id: c.id.clone(),
                    slide: c.slide.clone(),
                    element: c.element.clone(),
                    at: c.at.clone(),
                    by: c.by.clone(),
                    date: c.date.clone(),
                    text: c.text.clone(),
                    done: c.done.clone(),
                    skipped: c.skipped.clone(),
                    replies: c.replies.clone(),
                    file: target.as_ref().map(|o| o.file.clone()),
                    line: target.as_ref().map(|o| o.line),
                }
            })
            .collect()
    }

    pub fn target(presentation: &Presentation, comment: &Comment) -> Option<Origin> {
        let slide = presentation.find(&comment.slide)?;
        if comment.element.is_none() || slide.error.is_some() {
            return Some(slide.origin.clone());
        }
        let el = comment.element.as_deref().unwrap();
        SceneBuilder::build(presentation, slide)
            .ok()?
            .items
            .into_iter()
            .find(|item| item.id == el)
            .map(|item| item.origin)
    }

    pub fn write(
        presentation: &Presentation,
        as_json: bool,
        output: &mut dyn Write,
        only: Option<&SlideSelection>,
        all: bool,
    ) -> Result<i32, String> {
        let mut entries = Self::entries(presentation);
        let mut named = "";
        if let Some(sel) = only {
            let picked: HashSet<String> = presentation
                .named(sel)
                .map_err(|e| e.to_string())?
                .into_iter()
                .map(|s| s.id.clone())
                .collect();
            entries.retain(|e| picked.contains(&e.slide));
            named = " on the slides named";
        }
        let done = entries.iter().filter(|e| Self::last(e).done.is_some()).count();
        let skipped = entries
            .iter()
            .filter(|e| Self::last(e).skipped.is_some())
            .count();
        let open = entries.len() - done - skipped;
        let shown: Vec<&CommentEntry> = if all {
            entries.iter().collect()
        } else {
            entries
                .iter()
                .filter(|e| {
                    let l = Self::last(e);
                    l.done.is_none() && l.skipped.is_none()
                })
                .collect()
        };
        if as_json {
            let s = serde_json::to_string(&shown).map_err(|e| e.to_string())?;
            writeln!(output, "{s}").map_err(|e| e.to_string())?;
            return Ok(0);
        }
        if entries.is_empty() {
            writeln!(output, "no comments{named}").map_err(|e| e.to_string())?;
            return Ok(0);
        }
        for entry in &shown {
            let where_at = match &entry.element {
                None => format!(
                    "{} at [{}, {}]",
                    entry.slide,
                    YamlWriter::number(entry.at[0]),
                    YamlWriter::number(entry.at[1])
                ),
                Some(el) => format!("{}/{el}", entry.slide),
            };
            let target = match &entry.file {
                None => "no longer in the presentation".to_string(),
                Some(f) => format!("{f}:{}", entry.line.unwrap_or(0)),
            };
            let last = Self::last(entry);
            let mark = if last.done.is_some() {
                "  done"
            } else if last.skipped.is_some() {
                "  skipped"
            } else {
                ""
            };
            writeln!(output, "{}  {where_at}  {target}{mark}", entry.id)
                .map_err(|e| e.to_string())?;
            let first = Reply {
                by: entry.by.clone(),
                date: entry.date.clone(),
                text: Some(entry.text.clone()),
                done: entry.done.clone(),
                skipped: entry.skipped.clone(),
                ..Default::default()
            };
            Self::write_thread(&first, entry.replies.as_deref(), output)?;
        }
        let file = &presentation.comments[0].origin.file;
        let plural = if entries.len() == 1 { "" } else { "s" };
        writeln!(
            output,
            "{} comment{plural}{named} in {file}: {open} open, {done} done, {skipped} skipped.",
            entries.len()
        )
        .map_err(|e| e.to_string())?;
        if open > 0 {
            writeln!(
                output,
                "Act on each open one, then mark it done: with what you changed, or skipped: with why, for the reviewer to resolve; in a thread, mark its last reply."
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(0)
    }

    pub fn write_resolved(
        root: &Path,
        as_json: bool,
        output: &mut dyn Write,
        only: Option<&SlideSelection>,
        last: Option<usize>,
    ) -> Result<i32, String> {
        let cwd = std::env::current_dir().unwrap_or_else(|_| root.to_path_buf());
        let mut resolved = LoaderCommentFile::load_resolved(root, &cwd, None)
            .map_err(|e| e.to_string())?;
        let mut named = "";
        if let Some(sel) = only {
            let picked = Self::pick_resolved_slides(root, &resolved, sel)?;
            resolved.retain(|c| picked.contains(&c.slide));
            named = " on the slides named";
        }
        let shown: &[Comment] = match last {
            Some(limit) if limit < resolved.len() => &resolved[resolved.len() - limit..],
            _ => &resolved,
        };
        if as_json {
            let s = serde_json::to_string(shown).map_err(|e| e.to_string())?;
            writeln!(output, "{s}").map_err(|e| e.to_string())?;
            return Ok(0);
        }
        if resolved.is_empty() {
            writeln!(output, "no resolved comments{named}").map_err(|e| e.to_string())?;
            return Ok(0);
        }
        for comment in shown {
            let where_at = match &comment.element {
                None => format!(
                    "{} at [{}, {}]",
                    comment.slide,
                    YamlWriter::number(comment.at[0]),
                    YamlWriter::number(comment.at[1])
                ),
                Some(el) => format!("{}/{el}", comment.slide),
            };
            let res = comment.resolved.as_ref().unwrap();
            let by = match (&res.by, &res.date) {
                (None, _) => String::new(),
                (Some(b), None) => format!(" by {b}"),
                (Some(b), Some(d)) => format!(" by {b}, {d}"),
            };
            let at = match &res.rev {
                None => String::new(),
                Some(r) => format!(
                    " at {r}{}",
                    if res.uncommitted { " and later" } else { "" }
                ),
            };
            writeln!(output, "{}  {where_at}  {}{by}{at}", comment.id, res.outcome)
                .map_err(|e| e.to_string())?;
            let first = Reply {
                by: comment.by.clone(),
                date: comment.date.clone(),
                text: Some(comment.text.clone()),
                done: comment.done.clone(),
                skipped: comment.skipped.clone(),
                ..Default::default()
            };
            Self::write_thread(&first, comment.replies.as_deref(), output)?;
        }
        let counts: Vec<String> = COMMENT_OUTCOMES
            .iter()
            .filter_map(|&outcome| {
                let c = resolved
                    .iter()
                    .filter(|cm| cm.resolved.as_ref().is_some_and(|r| r.outcome == outcome))
                    .count();
                if c > 0 {
                    Some(format!("{c} {outcome}"))
                } else {
                    None
                }
            })
            .collect();
        let prefix = if shown.len() < resolved.len() {
            format!("showing last {} of ", shown.len())
        } else {
            String::new()
        };
        let plural = if resolved.len() == 1 { "" } else { "s" };
        writeln!(
            output,
            "{prefix}{} resolved comment{plural}{named}: {}.",
            resolved.len(),
            counts.join(", ")
        )
        .map_err(|e| e.to_string())?;
        Ok(0)
    }

    fn pick_resolved_slides(
        root: &Path,
        resolved: &[Comment],
        only: &SlideSelection,
    ) -> Result<HashSet<String>, String> {
        let archived: HashSet<String> = resolved.iter().map(|c| c.slide.clone()).collect();
        let presentation = match PresentationLoader::load(root, None, None, None) {
            Ok(p) => p,
            Err(err) => {
                let (in_deck, extra) = only.split(|_| false, &archived);
                if in_deck.is_empty() {
                    return Ok(extra);
                }
                return Err(err.to_string());
            }
        };
        let (in_deck, extra) = only.split(
            |id| {
                presentation.find(id).is_some()
                    || presentation
                        .slides
                        .iter()
                        .any(|s| s.pick.as_deref() == Some(id))
            },
            &archived,
        );
        let mut picked: HashSet<String> = presentation
            .named(&in_deck)
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|s| s.id.clone())
            .collect();
        picked.extend(extra);
        Ok(picked)
    }

    fn write_thread(
        first: &Reply,
        replies: Option<&[Reply]>,
        output: &mut dyn Write,
    ) -> Result<(), String> {
        let iter = std::iter::once(first).chain(replies.unwrap_or(&[]).iter());
        for ask in iter {
            let by = match (&ask.by, &ask.date) {
                (None, _) => String::new(),
                (Some(b), None) => format!("{b}: "),
                (Some(b), Some(d)) => format!("{b}, {d}: "),
            };
            let words = if ask.revert {
                match &ask.text {
                    None => "revert".to_string(),
                    Some(t) => format!("revert: {t}"),
                }
            } else {
                ask.text.clone().unwrap_or_default()
            };
            writeln!(output, "    {by}{}", indented(&words)).map_err(|e| e.to_string())?;
            if let Some(done) = &ask.done {
                writeln!(output, "    done: {}", indented(done)).map_err(|e| e.to_string())?;
            }
            if let Some(skipped) = &ask.skipped {
                writeln!(output, "    skipped: {}", indented(skipped)).map_err(|e| e.to_string())?;
            }
        }
        writeln!(output).map_err(|e| e.to_string())?;
        Ok(())
    }

    fn last(entry: &CommentEntry) -> Reply {
        if let Some(replies) = &entry.replies {
            if let Some(last) = replies.last() {
                return last.clone();
            }
        }
        Reply {
            done: entry.done.clone(),
            skipped: entry.skipped.clone(),
            ..Default::default()
        }
    }
}

fn indented(text: &str) -> String {
    text.replace('\n', "\n    ")
}
