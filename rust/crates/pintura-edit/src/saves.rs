use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use indexmap::IndexMap;
use pintura_loader::load_presentation;
use pintura_model::files::{
    DeckVersion, GitObjects, Revisions, VersionScope, full_path, full_path_from, relative_path,
};
use pintura_model::model::{Pick, Presentation};
use pintura_model::yaml::{ScalarStyle, YamlNode, parse_raw_yaml};
use serde::{Deserialize, Serialize};

use crate::comments::Snapshot;
use crate::diff::{DeckDiff, DiffCommand, Differ, SlideDiff};
use crate::edits::PageEdits;
use crate::picks::PickEditor;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveStatus {
    pub unsaved: bool,
    pub next: i32,
    pub slides: Vec<String>,
    pub shared: bool,
}

impl SaveStatus {
    pub fn edited(&self) -> bool {
        self.shared || !self.slides.is_empty()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveRequest {
    pub message: Option<String>,
    pub files: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavePart {
    pub label: String,
    pub files: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveBox {
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mixed: Option<String>,
    pub parts: Vec<SavePart>,
}

#[derive(Debug, Clone)]
struct Pending {
    head: Option<String>,
    all: Vec<String>,
    changed: Vec<String>,
    wrote: HashMap<String, bool>,
}

impl Pending {
    fn edited(&self) -> HashMap<String, bool> {
        let changed_set: HashSet<&str> = self.changed.iter().map(String::as_str).collect();
        self.wrote
            .iter()
            .filter(|(k, _)| changed_set.contains(k.as_str()))
            .map(|(k, &v)| (k.clone(), v))
            .collect()
    }
}

pub struct Saves;

impl Saves {
    pub const FIRST: &'static str = "First version";
    const FALLBACK: &'static str = "Edited the presentation's files";

    pub fn status(root: &Path) -> Result<SaveStatus, String> {
        if !Revisions::inside(root) {
            return Ok(SaveStatus {
                unsaved: true,
                next: 1,
                slides: Vec::new(),
                shared: true,
            });
        }
        let scope = Revisions::scope(root).map_err(|e| e.to_string())?;
        let pending = Self::pend(&scope, root, None);
        let edited = pending.edited();
        let next = match &pending.head {
            None => 1,
            Some(head) => Revisions::count(&scope, head) + 1,
        };
        let mut slides: Vec<String> = edited
            .keys()
            .filter_map(|p| scope.slide(p))
            .collect();
        slides.sort();
        let shared = edited.keys().any(|p| scope.slide(p).is_none());
        Ok(SaveStatus {
            unsaved: !pending.changed.is_empty(),
            next,
            slides,
            shared,
        })
    }

    pub fn snapshot(root: &Path) -> Option<Snapshot> {
        let info = Revisions::try_locate(root)?;
        let head = Revisions::head(Path::new(&info.top))?;
        let scope = Revisions::scope(root).ok()?;
        let changed = Self::substantive(&scope, Some(&head), Self::changes(&scope, Some(&head)));
        let rev = match Revisions::run(Path::new(&info.top), &["rev-parse", "--short", &head]) {
            Ok((0, out, _)) => out.trim().to_string(),
            _ => head,
        };
        let shared = changed.iter().any(|p| scope.slide(p).is_none());
        let slides = changed.iter().filter_map(|p| scope.slide(p)).collect();
        Some(Snapshot {
            rev,
            shared,
            slides,
        })
    }

    pub fn save_box<F>(
        root: &Path,
        current: &Presentation,
        only: Option<&[String]>,
        compare: Option<F>,
    ) -> Result<SaveBox, String>
    where
        F: Fn(&str) -> Option<(Presentation, DeckDiff)>,
    {
        if !Revisions::inside(root) {
            return Ok(SaveBox {
                message: Self::FIRST.to_string(),
                mixed: None,
                parts: Vec::new(),
            });
        }
        let scope = Revisions::scope(root).map_err(|e| e.to_string())?;
        let all = Self::pend(&scope, root, None);
        let chosen = Self::narrow(&scope, all.clone(), only);
        let message = Self::draft_inner(root, current, &scope, &chosen, compare);
        let mixed = Self::mixed_inner(&scope, current, &chosen);
        let parts = Self::parts_inner(&scope, current, &all);
        Ok(SaveBox {
            message,
            mixed,
            parts,
        })
    }

    pub fn parts(root: &Path, current: &Presentation) -> Result<Vec<SavePart>, String> {
        if !Revisions::inside(root) {
            return Ok(Vec::new());
        }
        let scope = Revisions::scope(root).map_err(|e| e.to_string())?;
        let pending = Self::pend(&scope, root, None);
        Ok(Self::parts_inner(&scope, current, &pending))
    }

    pub fn draft(
        root: &Path,
        current: Option<&Presentation>,
        only: Option<&[String]>,
    ) -> Result<String, String> {
        let owned;
        let after = match current {
            Some(p) => p,
            None => {
                owned = load_presentation(root, None, None, None).map_err(|e| e.to_string())?;
                &owned
            }
        };
        if !Revisions::inside(root) {
            return Ok(Self::FIRST.to_string());
        }
        let scope = Revisions::scope(root).map_err(|e| e.to_string())?;
        let pending = Self::pend(&scope, root, only);
        Ok(Self::draft_inner::<fn(&str) -> Option<(Presentation, DeckDiff)>>(
            root, after, &scope, &pending, None,
        ))
    }

    pub fn mixed(
        root: &Path,
        current: &Presentation,
        only: Option<&[String]>,
    ) -> Result<Option<String>, String> {
        if !Revisions::inside(root) {
            return Ok(None);
        }
        let scope = Revisions::scope(root).map_err(|e| e.to_string())?;
        let pending = Self::pend(&scope, root, only);
        Ok(Self::mixed_inner(&scope, current, &pending))
    }

    pub fn save(
        root: &Path,
        message: Option<&str>,
        current: Option<&Presentation>,
        only: Option<&[String]>,
    ) -> Result<DeckVersion, String> {
        let root = full_path(root);
        if !Revisions::inside(&root) {
            Self::check(Revisions::run(&root, &["init", "-q"]))?;
        }
        let scope = Revisions::scope(&root).map_err(|e| e.to_string())?;
        let pending = Self::pend(&scope, &root, only);
        if pending.edited().is_empty() {
            return Err("there are no changes to save".to_string());
        }
        let subject = match message.map(str::trim).filter(|m| !m.is_empty()) {
            Some(m) => m.to_string(),
            None => {
                let owned;
                let pres = match current {
                    Some(p) => p,
                    None => {
                        owned = load_presentation(&root, None, None, None)
                            .map_err(|e| e.to_string())?;
                        &owned
                    }
                };
                Self::draft_inner::<fn(&str) -> Option<(Presentation, DeckDiff)>>(
                    &root, pres, &scope, &pending, None,
                )
            }
        };
        let comment_file = scope.comment_file();
        let resolved_file = scope.resolved_file();
        let pick_file = scope.pick_file();
        let resolved_pick_file = scope.resolved_pick_file();
        let files: Vec<String> = pending
            .all
            .iter()
            .filter(|p| {
                **p == comment_file
                    || **p == resolved_file
                    || **p == pick_file
                    || **p == resolved_pick_file
                    || pending.wrote.contains_key(*p)
            })
            .cloned()
            .collect();
        let paths: Vec<String> = files.iter().map(|p| format!(":(literal){p}")).collect();

        let mut add_args: Vec<&str> = vec!["add", "-A", "--"];
        add_args.extend(paths.iter().map(String::as_str));
        Self::check(Revisions::run(Path::new(&scope.top), &add_args))?;

        let id_settings = Self::identity(Path::new(&scope.top));
        let trailer = format!("{}: Pintura", Revisions::SAVED_FROM);
        let mut commit_args: Vec<&str> = id_settings.iter().map(String::as_str).collect();
        commit_args.extend([
            "commit",
            "-q",
            "--only",
            "-m",
            &subject,
            "--trailer",
            &trailer,
            "--",
        ]);
        commit_args.extend(paths.iter().map(String::as_str));
        Self::check(Revisions::run(Path::new(&scope.top), &commit_args))?;

        PageEdits::forget(&scope, &root, &files);
        Revisions::versions(&root, 1)
            .into_iter()
            .next()
            .ok_or_else(|| "git couldn't save: no version created".to_string())
    }

    pub fn draft_diff(diff: &DeckDiff, picked: Option<&[i32]>) -> String {
        let mut slides: IndexMap<&str, Vec<i32>> = IndexMap::from([
            ("added", Vec::new()),
            ("removed", Vec::new()),
            ("reworded", Vec::new()),
            ("rearranged", Vec::new()),
            ("restyled", Vec::new()),
            ("edited", Vec::new()),
        ]);
        let mut reordered = false;
        for slide in &diff.slides {
            reordered |= slide.moved || slide.status == "moved";
            if matches!(slide.status.as_str(), "added" | "removed") {
                if let Some(num) = slide.after.or(slide.before) {
                    slides.get_mut(slide.status.as_str()).unwrap().push(num);
                }
                continue;
            }
            if slide.status != "changed" {
                continue;
            }
            let mut kinds: HashSet<&str> = HashSet::new();
            for item in &slide.items {
                if item.status != "changed" {
                    kinds.insert("edited");
                    continue;
                }
                let own: Vec<_> = item
                    .changes
                    .iter()
                    .filter(|c| c.cause.is_none())
                    .cloned()
                    .collect();
                let (reworded, moved, restyled) = DiffCommand::kinds(&own);
                if reworded {
                    kinds.insert("reworded");
                }
                if moved {
                    kinds.insert("rearranged");
                }
                if restyled {
                    kinds.insert("restyled");
                }
            }
            if !slide.changes.is_empty() {
                kinds.insert("restyled");
            }
            if let Some(after) = slide.after {
                for kind in kinds {
                    slides.get_mut(kind).unwrap().push(after);
                }
            }
        }
        let mut parts: Vec<String> = slides
            .into_iter()
            .filter(|(_, nums)| !nums.is_empty())
            .map(|(k, nums)| format!("{k} {}", Self::numbers(nums)))
            .collect();
        if let Some(p) = picked {
            if !p.is_empty() {
                parts.insert(
                    0,
                    format!(
                        "resolved the {} on {}",
                        if p.len() == 1 { "pick" } else { "picks" },
                        Self::numbers(p.to_vec())
                    ),
                );
            }
        }
        if reordered {
            parts.push("reordered the slides".to_string());
        }
        if !diff.causes.is_empty() {
            parts.push("changed the theme".to_string());
        }
        if parts.is_empty() {
            return Self::FALLBACK.to_string();
        }
        let sentence = if parts.len() == 1 {
            parts[0].clone()
        } else {
            let oxford = parts.len() > 2 || parts.iter().any(|p| p.contains(" and "));
            let sep = if oxford { ", and " } else { " and " };
            format!("{}{sep}{}", parts[..parts.len() - 1].join(", "), parts[parts.len() - 1])
        };
        capitalize(&sentence)
    }

    fn pend(scope: &VersionScope, root: &Path, only: Option<&[String]>) -> Pending {
        let head = Revisions::head(Path::new(&scope.top));
        let all = Self::changes(scope, head.as_deref());
        let changed = Self::substantive(scope, head.as_deref(), all.clone());
        let wrote = match &head {
            Some(_) => {
                let all_set: HashSet<String> = all.iter().cloned().collect();
                PageEdits::read(scope, root, &all_set)
            }
            None => all.iter().map(|p| (p.clone(), false)).collect(),
        };
        Self::narrow(
            scope,
            Pending {
                head,
                all,
                changed,
                wrote,
            },
            only,
        )
    }

    fn narrow(scope: &VersionScope, mut pending: Pending, only: Option<&[String]>) -> Pending {
        let Some(only) = only else {
            return pending;
        };
        let only_set: HashSet<&str> = only.iter().map(String::as_str).collect();
        let changed_set: HashSet<&str> = pending.changed.iter().map(String::as_str).collect();
        let edited_keys: Vec<String> = pending
            .wrote
            .keys()
            .filter(|k| changed_set.contains(k.as_str()))
            .cloned()
            .collect();
        let chosen: HashSet<String> = Self::groups(scope, pending.head.as_deref(), &edited_keys)
            .into_iter()
            .filter(|files| files.iter().any(|f| only_set.contains(f.as_str())))
            .flatten()
            .collect();
        pending.wrote.retain(|k, _| chosen.contains(k));
        pending
    }

    fn parts_inner(scope: &VersionScope, current: &Presentation, pending: &Pending) -> Vec<SavePart> {
        if pending.head.is_none() {
            return Vec::new();
        }
        let number = |path: &str| -> usize {
            let Some(slide_id) = scope.slide(path) else {
                return 0;
            };
            current
                .slides
                .iter()
                .position(|s| s.id == slide_id)
                .map(|i| i + 1)
                .unwrap_or(0)
        };
        let edited_keys: Vec<String> = pending.edited().into_keys().collect();
        let mut groups = Self::groups(scope, pending.head.as_deref(), &edited_keys);
        groups.sort_by_key(|files| {
            if files.len() == 1 && scope.slide(&files[0]).is_some() {
                number(&files[0])
            } else {
                usize::MAX
            }
        });
        groups
            .into_iter()
            .map(|files| SavePart {
                label: Self::label(scope, &files, &number),
                files,
            })
            .collect()
    }

    fn groups(scope: &VersionScope, head: Option<&str>, edited: &[String]) -> Vec<Vec<String>> {
        let mut sorted = edited.to_vec();
        sorted.sort();
        let manifest = scope.manifest();
        let mut slides: Vec<Vec<String>> = Vec::new();
        let mut listed: Vec<String> = Vec::new();
        let mut themed: Vec<String> = Vec::new();
        for path in sorted {
            if path == manifest
                || Self::picked(scope, &path)
                || (scope.slide(&path).is_some() && Self::came_or_went(scope, head, &path))
            {
                listed.push(path);
            } else if scope.slide(&path).is_some() {
                slides.push(vec![path]);
            } else {
                themed.push(path);
            }
        }
        if !listed.is_empty() {
            slides.push(listed);
        }
        if !themed.is_empty() {
            slides.push(themed);
        }
        slides
    }

    fn picked(scope: &VersionScope, path: &str) -> bool {
        path == scope.pick_file() || path == scope.resolved_pick_file()
    }

    fn themed(scope: &VersionScope, path: &str) -> bool {
        scope.slide(path).is_none() && path != scope.manifest() && !Self::picked(scope, path)
    }

    fn came_or_went(scope: &VersionScope, head: Option<&str>, path: &str) -> bool {
        let saved = head.is_some_and(|h| {
            GitObjects::for_repo(Path::new(&scope.top))
                .try_read(&format!("{h}:{path}"))
                .ok()
                .flatten()
                .is_some()
        });
        saved != Path::new(&scope.top).join(path).is_file()
    }

    fn label(scope: &VersionScope, files: &[String], number: &dyn Fn(&str) -> usize) -> String {
        let slides: Vec<&String> = files
            .iter()
            .filter(|p| scope.slide(p).is_some())
            .collect();
        let numbers: Vec<i32> = slides
            .iter()
            .map(|p| number(p))
            .filter(|&n| n > 0)
            .map(|n| n as i32)
            .collect();
        let removed: Vec<String> = slides
            .iter()
            .filter(|p| number(p) == 0)
            .filter_map(|p| scope.slide(p))
            .collect();
        let mut parts = Vec::new();
        if !numbers.is_empty() {
            parts.push(Self::numbers(numbers));
        }
        if files.iter().any(|p| p == &scope.manifest()) {
            parts.push("presentation.yaml".to_string());
        }
        if files.iter().any(|p| Self::themed(scope, p)) {
            parts.push("the theme".to_string());
        }
        if parts.is_empty() && removed.is_empty() && files.iter().any(|p| Self::picked(scope, p)) {
            parts.push("the picks".to_string());
        }
        let mut label = Self::joined(&parts).unwrap_or_default();
        if !removed.is_empty() {
            let gone = format!(
                "removing {} {}",
                if removed.len() == 1 { "slide" } else { "slides" },
                Self::joined(&removed).unwrap_or_default()
            );
            label = if label.is_empty() {
                gone
            } else {
                format!("{label}, {gone}")
            };
        }
        if label.is_empty() || label.starts_with("presentation.yaml") {
            label
        } else {
            capitalize(&label)
        }
    }

    fn substantive(scope: &VersionScope, head: Option<&str>, changes: Vec<String>) -> Vec<String> {
        let comment = scope.comment_file();
        let resolved = scope.resolved_file();
        changes
            .into_iter()
            .filter(|p| p != &comment && p != &resolved && !Self::reformatted(scope, head, p))
            .collect()
    }

    fn reformatted(scope: &VersionScope, head: Option<&str>, path: &str) -> bool {
        let Some(head) = head else {
            return false;
        };
        if !path.to_ascii_lowercase().ends_with(".yaml") {
            return false;
        }
        let file = Path::new(&scope.top).join(path);
        if !file.is_file() {
            return false;
        }
        let Ok(Some(before)) = GitObjects::for_repo(Path::new(&scope.top))
            .try_read_text(&format!("{head}:{path}"))
        else {
            return false;
        };
        let Ok(now_text) = fs::read_to_string(&file) else {
            return false;
        };
        let (Ok(was), Ok(now)) = (parse_raw_yaml(&before), parse_raw_yaml(&now_text)) else {
            return false;
        };
        Self::same_yaml(&was, &now)
    }

    fn same_yaml(was: &YamlNode, now: &YamlNode) -> bool {
        match (was, now) {
            (
                YamlNode::Scalar {
                    value: a,
                    style: sa,
                    ..
                },
                YamlNode::Scalar {
                    value: b,
                    style: sb,
                    ..
                },
            ) => a == b && (*sa == ScalarStyle::Plain) == (*sb == ScalarStyle::Plain),
            (YamlNode::Sequence { children: a, .. }, YamlNode::Sequence { children: b, .. }) => {
                a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| Self::same_yaml(x, y))
            }
            (YamlNode::Mapping { children: a, .. }, YamlNode::Mapping { children: b, .. }) => {
                if a.len() != b.len() {
                    return false;
                }
                let mut keyed: HashMap<&str, &YamlNode> = HashMap::new();
                for (k, v) in b {
                    let YamlNode::Scalar { value: name, .. } = k else {
                        return false;
                    };
                    keyed.insert(name.as_str(), v);
                }
                if a.len() != keyed.len() {
                    return false;
                }
                a.iter().all(|(k, v)| match k {
                    YamlNode::Scalar { value: name, .. } => keyed
                        .get(name.as_str())
                        .is_some_and(|bv| Self::same_yaml(v, bv)),
                    _ => false,
                })
            }
            _ => false,
        }
    }

    fn changes(scope: &VersionScope, head: Option<&str>) -> Vec<String> {
        let listed = |args: &[&str]| -> Vec<String> {
            let mut full: Vec<&str> = args.to_vec();
            full.push("--");
            full.extend(scope.saved.iter().map(String::as_str));
            match Revisions::run(Path::new(&scope.top), &full) {
                Ok((0, out, _)) => out
                    .split('\0')
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect(),
                _ => Vec::new(),
            }
        };
        let mut changed = BTreeSet::new();
        let mut added = listed(&["ls-files", "-z", "--others", "--exclude-standard"]);
        if let Some(h) = head {
            let entries = listed(&["diff", "-z", "--name-status", "--no-renames", h]);
            let mut i = 0;
            while i + 1 < entries.len() {
                if entries[i] == "A" {
                    added.push(entries[i + 1].clone());
                } else {
                    changed.insert(entries[i + 1].clone());
                }
                i += 2;
            }
        } else {
            added.extend(listed(&["ls-files", "-z", "--cached"]));
        }
        let named = Self::named(scope);
        for path in added {
            if path.to_ascii_lowercase().ends_with(".yaml") || named.contains(&path) {
                changed.insert(path);
            }
        }
        changed.into_iter().collect()
    }

    fn named(scope: &VersionScope) -> HashSet<String> {
        let mut named = HashSet::new();
        let top = Path::new(&scope.top);
        for saved in &scope.saved {
            let folder = full_path_from(Path::new(saved), top);
            if !folder.is_dir() {
                continue;
            }
            let mut files = Vec::new();
            collect_yaml_files(&folder, &mut files);
            for file in files {
                let Ok(text) = fs::read_to_string(&file) else {
                    continue;
                };
                let Ok(doc) = parse_raw_yaml(&text) else {
                    continue;
                };
                let dir = file.parent().unwrap_or(top);
                for value in Revisions::file_values(&doc) {
                    let target = full_path_from(Path::new(&value), dir);
                    named.insert(relative_path(top, &target));
                }
            }
        }
        named
    }

    fn draft_inner<F>(
        root: &Path,
        after: &Presentation,
        scope: &VersionScope,
        pending: &Pending,
        compare: Option<F>,
    ) -> String
    where
        F: Fn(&str) -> Option<(Presentation, DeckDiff)>,
    {
        let Some(head) = &pending.head else {
            return Self::FIRST.to_string();
        };
        let (before, diff) = match compare.as_ref().and_then(|f| f(head)) {
            Some(pair) => pair,
            None => match DiffCommand::load_revision(root, head) {
                Ok(b) => {
                    let d = Differ::compare(&b, after, false, None);
                    (b, d)
                }
                Err(_) => {
                    return if Revisions::count(scope, head) == 0 {
                        Self::FIRST.to_string()
                    } else {
                        Self::FALLBACK.to_string()
                    };
                }
            },
        };
        let edited: HashSet<String> = pending.edited().into_keys().collect();
        let mine: HashSet<String> = edited.iter().filter_map(|p| scope.slide(p)).collect();
        let others: HashSet<String> = pending
            .changed
            .iter()
            .filter(|p| !edited.contains(*p))
            .filter_map(|p| scope.slide(p))
            .collect();
        let listed = edited.contains(&scope.manifest());
        let themed = edited.iter().any(|p| Self::themed(scope, p));
        let resolved: Vec<&Pick> = before
            .picks
            .iter()
            .filter(|p| after.picks.iter().all(|open| open.id != p.id))
            .collect();
        let offered: HashSet<String> = resolved
            .iter()
            .flat_map(|p| PickEditor::slides(p).into_iter().map(String::from))
            .collect();
        let slides: Vec<SlideDiff> = diff
            .slides
            .into_iter()
            .filter(|s| {
                mine.contains(&s.id) || ((listed || themed) && !others.contains(&s.id))
            })
            .filter(|s| listed || s.status != "moved")
            .filter(|s| !offered.contains(&s.id))
            .map(|mut s| {
                if !listed {
                    s.moved = false;
                }
                s
            })
            .collect();
        let picked: Vec<i32> = resolved
            .iter()
            .filter_map(|p| {
                before
                    .slides
                    .iter()
                    .find(|s| s.pick.as_deref() == Some(p.id.as_str()))
                    .map(|s| s.number)
            })
            .collect();
        Self::draft_diff(
            &DeckDiff {
                slides,
                causes: if themed { diff.causes } else { Vec::new() },
                renamed: None,
            },
            Some(&picked),
        )
    }

    fn mixed_inner(
        scope: &VersionScope,
        current: &Presentation,
        pending: &Pending,
    ) -> Option<String> {
        let mixed: Vec<String> = pending
            .edited()
            .into_iter()
            .filter(|(_, is_mixed)| *is_mixed)
            .map(|(k, _)| k)
            .collect();
        let numbers: Vec<i32> = mixed
            .iter()
            .filter_map(|p| scope.slide(p))
            .filter_map(|id| {
                current
                    .slides
                    .iter()
                    .position(|s| s.id == id)
                    .map(|i| (i + 1) as i32)
            })
            .collect();
        let mut parts = Vec::new();
        if !numbers.is_empty() {
            parts.push(Self::numbers(numbers));
        }
        if mixed.iter().any(|p| p == &scope.manifest()) {
            parts.push("presentation.yaml".to_string());
        }
        if mixed.iter().any(|p| Self::picked(scope, p)) {
            parts.push("the picks".to_string());
        }
        if mixed.iter().any(|p| Self::themed(scope, p)) {
            parts.push("the theme".to_string());
        }
        Self::joined(&parts)
    }

    fn joined(parts: &[String]) -> Option<String> {
        match parts {
            [] => None,
            [one] => Some(one.clone()),
            _ => {
                let sep = if parts.len() > 2 { ", and " } else { " and " };
                Some(format!(
                    "{}{sep}{}",
                    parts[..parts.len() - 1].join(", "),
                    parts[parts.len() - 1]
                ))
            }
        }
    }

    fn numbers(mut numbers: Vec<i32>) -> String {
        numbers.sort();
        let mut spans = Vec::new();
        let mut start = 0usize;
        while start < numbers.len() {
            let mut end = start;
            while end + 1 < numbers.len() && numbers[end + 1] == numbers[end] + 1 {
                end += 1;
            }
            if end - start >= 2 {
                spans.push(format!("{}–{}", numbers[start], numbers[end]));
                start = end + 1;
            } else {
                spans.push(numbers[start].to_string());
                start += 1;
            }
        }
        let listed = if spans.len() == 1 {
            spans[0].clone()
        } else {
            format!(
                "{} and {}",
                spans[..spans.len() - 1].join(", "),
                spans[spans.len() - 1]
            )
        };
        if numbers.len() == 1 {
            format!("slide {listed}")
        } else {
            format!("slides {listed}")
        }
    }

    fn identity(top: &Path) -> Vec<String> {
        let mut settings = Vec::new();
        let (name, email) = Revisions::identity(top);
        let user = std::env::var("USER")
            .or_else(|_| std::env::var("USERNAME"))
            .unwrap_or_else(|_| "user".to_string());
        let host = std::env::var("HOSTNAME")
            .or_else(|_| fs::read_to_string("/etc/hostname").map(|s| s.trim().to_string()))
            .unwrap_or_else(|_| "localhost".to_string());
        if name.is_empty() {
            settings.push("-c".to_string());
            settings.push(format!("user.name={user}"));
        }
        if email.is_empty() {
            settings.push("-c".to_string());
            settings.push(format!("user.email={user}@{host}"));
        }
        settings
    }

    fn check(result: std::io::Result<(i32, String, String)>) -> Result<(), String> {
        match result {
            Ok((0, _, _)) => Ok(()),
            Ok((_, _, err)) => Err(format!("git couldn't save: {}", err.trim())),
            Err(err) => Err(format!("git couldn't save: {err}")),
        }
    }
}

fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        None => String::new(),
        Some(c) => {
            let mut out = String::new();
            for u in c.to_uppercase() {
                out.push(u);
            }
            out.push_str(chars.as_str());
            out
        }
    }
}

fn collect_yaml_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_yaml_files(&path, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("yaml"))
        {
            out.push(path);
        }
    }
}
