use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use pintura_model::files::{DiskFiles, FileSystem, GitObjects, Revisions};
use pintura_model::model::{
    Comment, Pick, PickResolution, Presentation, Reply, Resolution, Slide, Variant, is_slide_stem,
};
use pintura_model::yaml::{LoadError, Node, Origin, SourceFile, YamlNode, line_start};

pub struct CommentFile;

impl CommentFile {
    pub const NAME: &str = "comments.yaml";
    pub const RESOLVED_NAME: &str = "comments-resolved.yaml";
    pub const OUTCOMES: [&str; 6] = [
        "accepted",
        "partly",
        "reverted",
        "skipped",
        "withdrawn",
        "removed",
    ];

    pub fn load(
        root: &Path,
        display_base: &Path,
        files: Option<Arc<dyn FileSystem>>,
    ) -> Result<Vec<Comment>, LoadError> {
        let fs = files.unwrap_or_else(|| Arc::new(DiskFiles));
        Self::load_file(&root.join(Self::NAME), display_base, false, fs)
    }

    /// The resolved comments, in the order they were resolved.
    pub fn load_resolved(
        root: &Path,
        display_base: &Path,
        files: Option<Arc<dyn FileSystem>>,
    ) -> Result<Vec<Comment>, LoadError> {
        let fs = files.unwrap_or_else(|| Arc::new(DiskFiles));
        Self::load_file(&root.join(Self::RESOLVED_NAME), display_base, true, fs)
    }

    fn load_file(
        path: &Path,
        display_base: &Path,
        archive: bool,
        files: Arc<dyn FileSystem>,
    ) -> Result<Vec<Comment>, LoadError> {
        if !files.exists(path) {
            return Ok(Vec::new());
        }
        let doc = SourceFile::for_path(path, display_base, Some(files)).load("comments")?;
        Self::read_node(&doc, archive)
    }

    pub fn read_node(document: &Node, archive: bool) -> Result<Vec<Comment>, LoadError> {
        match &document.yaml {
            YamlNode::Mapping { children, .. } if children.is_empty() => return Ok(Vec::new()),
            YamlNode::Scalar { value, .. } if value.is_empty() => return Ok(Vec::new()),
            _ => {}
        }
        let mut entries = Vec::new();
        let mut ids = HashSet::new();
        for node in document.as_list()? {
            let mut map = node.as_map()?;
            let replies_nodes = match map.take("replies") {
                Some(n) => n.as_list()?,
                None => Vec::new(),
            };
            let id = map.require("id")?.as_string()?;
            let slide = map.require("slide")?.as_string()?;
            let element = match map.take("element") {
                Some(n) => Some(n.as_string()?),
                None => None,
            };
            let at = map.require("at")?.as_numbers(2, "[x, y] in points")?;
            let by = match map.take("by") {
                Some(n) => Some(n.as_string()?),
                None => None,
            };
            let date = match map.take("date") {
                Some(n) => Some(n.as_string()?),
                None => None,
            };
            let rev = match map.take("rev") {
                Some(n) => Some(n.as_string()?),
                None => None,
            };
            let uncommitted = match map.take("uncommitted") {
                Some(n) => n.as_boolean()?,
                None => false,
            };
            let text = map.require("text")?.as_string()?;
            let done = match map.take("done") {
                Some(n) => Some(n.as_string()?),
                None => None,
            };
            let skipped = match map.take("skipped") {
                Some(n) => Some(n.as_string()?),
                None => None,
            };
            let replies = if replies_nodes.is_empty() {
                None
            } else {
                let mut list = Vec::with_capacity(replies_nodes.len());
                for r in &replies_nodes {
                    list.push(Self::read_reply(r)?);
                }
                Some(list)
            };
            let resolved = if archive {
                Some(Self::read_resolution(&map.require("resolved")?)?)
            } else {
                None
            };
            map.done()?;

            if done.is_some() && skipped.is_some() {
                return Err(node.error(
                    format!("comment {id} is either done or skipped, not both"),
                    None,
                ));
            }
            let mut prev_done = done.as_deref();
            let mut prev_skipped = skipped.as_deref();
            if let Some(reply_list) = &replies {
                for (idx, reply) in reply_list.iter().enumerate() {
                    if prev_done.is_none() && prev_skipped.is_none() {
                        return Err(replies_nodes[idx].error(
                            format!(
                                "comment {id} has a reply before an agent marked what it answers"
                            ),
                            None,
                        ));
                    }
                    if reply.revert && prev_done.is_none() {
                        return Err(replies_nodes[idx].error(
                            format!("comment {id} reverts what an agent skipped rather than did"),
                            None,
                        ));
                    }
                    if reply.done.is_some() && reply.skipped.is_some() {
                        return Err(replies_nodes[idx].error(
                            format!("comment {id} has a reply either done or skipped, not both"),
                            None,
                        ));
                    }
                    prev_done = reply.done.as_deref();
                    prev_skipped = reply.skipped.as_deref();
                }
            }
            if !ids.insert(id.clone()) && !archive {
                return Err(node.error(format!("comment {id} is written twice"), None));
            }
            let node_origin = node.origin();
            entries.push(Comment {
                id,
                slide,
                element,
                at,
                by,
                date,
                rev,
                uncommitted,
                text,
                done,
                skipped,
                replies,
                resolved,
                origin: Origin::new(&document.file.display, node_origin.line, node_origin.column),
            });
        }
        Ok(entries)
    }

    fn read_reply(node: &Node) -> Result<Reply, LoadError> {
        let mut map = node.as_map()?;
        let revert = match map.take("revert") {
            Some(n) => n.as_boolean()?,
            None => false,
        };
        let by = match map.take("by") {
            Some(n) => Some(n.as_string()?),
            None => None,
        };
        let date = match map.take("date") {
            Some(n) => Some(n.as_string()?),
            None => None,
        };
        let rev = match map.take("rev") {
            Some(n) => Some(n.as_string()?),
            None => None,
        };
        let uncommitted = match map.take("uncommitted") {
            Some(n) => n.as_boolean()?,
            None => false,
        };
        let text = if revert {
            match map.take("text") {
                Some(n) => Some(n.as_string()?),
                None => None,
            }
        } else {
            Some(map.require("text")?.as_string()?)
        };
        let done = match map.take("done") {
            Some(n) => Some(n.as_string()?),
            None => None,
        };
        let skipped = match map.take("skipped") {
            Some(n) => Some(n.as_string()?),
            None => None,
        };
        map.done()?;
        Ok(Reply {
            by,
            date,
            rev,
            uncommitted,
            text,
            revert,
            done,
            skipped,
        })
    }

    fn read_resolution(node: &Node) -> Result<Resolution, LoadError> {
        let mut map = node.as_map()?;
        let outcome_node = map.require("outcome")?;
        let by = match map.take("by") {
            Some(n) => Some(n.as_string()?),
            None => None,
        };
        let date = match map.take("date") {
            Some(n) => Some(n.as_string()?),
            None => None,
        };
        let rev = match map.take("rev") {
            Some(n) => Some(n.as_string()?),
            None => None,
        };
        let uncommitted = match map.take("uncommitted") {
            Some(n) => n.as_boolean()?,
            None => false,
        };
        let outcome = outcome_node.as_string()?;
        map.done()?;
        if !Self::OUTCOMES.contains(&outcome.as_str()) {
            return Err(outcome_node.error(
                format!("outcome is one of {}", Self::OUTCOMES.join(", ")),
                None,
            ));
        }
        Ok(Resolution {
            by,
            date,
            rev,
            uncommitted,
            outcome,
        })
    }
}

pub struct PickFile;

impl PickFile {
    pub const NAME: &str = "picks.yaml";
    pub const RESOLVED_NAME: &str = "picks-resolved.yaml";
    pub const NONE: &str = "none";

    pub fn load(
        root: &Path,
        display_base: &Path,
        files: Option<Arc<dyn FileSystem>>,
    ) -> Result<Vec<Pick>, LoadError> {
        let fs = files.unwrap_or_else(|| Arc::new(DiskFiles));
        Self::load_file(&root.join(Self::NAME), display_base, false, fs)
    }

    /// The resolved picks, in the order they were resolved.
    pub fn load_resolved(
        root: &Path,
        display_base: &Path,
        files: Option<Arc<dyn FileSystem>>,
    ) -> Result<Vec<Pick>, LoadError> {
        let fs = files.unwrap_or_else(|| Arc::new(DiskFiles));
        Self::load_file(&root.join(Self::RESOLVED_NAME), display_base, true, fs)
    }

    fn load_file(
        path: &Path,
        display_base: &Path,
        archive: bool,
        files: Arc<dyn FileSystem>,
    ) -> Result<Vec<Pick>, LoadError> {
        if !files.exists(path) {
            return Ok(Vec::new());
        }
        let doc = SourceFile::for_path(path, display_base, Some(files)).load("picks")?;
        Self::read_node(&doc, archive)
    }

    pub fn read_node(document: &Node, archive: bool) -> Result<Vec<Pick>, LoadError> {
        match &document.yaml {
            YamlNode::Mapping { children, .. } if children.is_empty() => return Ok(Vec::new()),
            YamlNode::Scalar { value, .. } if value.is_empty() => return Ok(Vec::new()),
            _ => {}
        }
        let mut entries = Vec::new();
        let mut ids = HashSet::new();
        for node in document.as_list()? {
            let mut map = node.as_map()?;
            let variants_node = map.require("variants")?;
            let id = map.require("id")?.as_string()?;
            let by = match map.take("by") {
                Some(n) => Some(n.as_string()?),
                None => None,
            };
            let date = match map.take("date") {
                Some(n) => Some(n.as_string()?),
                None => None,
            };
            let rev = match map.take("rev") {
                Some(n) => Some(n.as_string()?),
                None => None,
            };
            let mut variants = Vec::new();
            for v_node in variants_node.as_list()? {
                variants.push(Self::read_variant(&v_node)?);
            }
            let node_origin = node.origin();
            let mut pick = Pick {
                id,
                by,
                date,
                rev,
                variants,
                resolved: None,
                origin: Origin::new(&document.file.display, node_origin.line, node_origin.column),
            };
            if archive {
                let resolved_node = map.require("resolved")?;
                pick.resolved = Some(Self::read_resolution(&resolved_node, &pick)?);
            }
            map.done()?;

            if pick.variants.is_empty() {
                return Err(variants_node.error(
                    format!("pick {} offers no variants", pick.id),
                    None,
                ));
            }
            let mut seen_slides = HashSet::new();
            for variant in &pick.variants {
                if !seen_slides.insert(variant.slide.as_str()) {
                    return Err(variants_node.error(
                        format!("pick {} offers {} twice", pick.id, variant.slide),
                        None,
                    ));
                }
            }
            if !ids.insert(pick.id.clone()) && !archive {
                return Err(node.error(format!("pick {} is written twice", pick.id), None));
            }
            entries.push(pick);
        }
        Ok(entries)
    }

    fn read_variant(node: &Node) -> Result<Variant, LoadError> {
        let mut map = node.as_map()?;
        let slide_node = map.require("slide")?;
        let slide = slide_node.as_string()?;
        let intent = map.require("intent")?.as_string()?;
        map.done()?;
        if !is_slide_stem(&slide) {
            return Err(slide_node.error(
                format!("name a variant by its slide's file stem, not {slide}"),
                None,
            ));
        }
        Ok(Variant { slide, intent })
    }

    fn read_resolution(node: &Node, pick: &Pick) -> Result<PickResolution, LoadError> {
        let mut map = node.as_map()?;
        let chosen_node = map.require("chosen")?;
        let by = match map.take("by") {
            Some(n) => Some(n.as_string()?),
            None => None,
        };
        let date = match map.take("date") {
            Some(n) => Some(n.as_string()?),
            None => None,
        };
        let rev = match map.take("rev") {
            Some(n) => Some(n.as_string()?),
            None => None,
        };
        let shown_node = map.take("shown");
        let shown = match &shown_node {
            Some(n) => Some(Self::read_shown(n, pick)?),
            None => None,
        };
        let chosen = chosen_node.as_string()?;
        let why = match map.take("why") {
            Some(n) => Some(n.as_string()?),
            None => None,
        };
        map.done()?;

        if let (Some(shown_list), Some(sn)) = (&shown, &shown_node) {
            if !Self::shuffled(pick, shown_list) {
                let slides: Vec<&str> = pick.variants.iter().map(|v| v.slide.as_str()).collect();
                return Err(sn.error(
                    format!(
                        "shown is the variants, {}, in the order shown",
                        slides.join(", ")
                    ),
                    None,
                ));
            }
        }
        if chosen != Self::NONE && pick.variants.iter().all(|v| v.slide != chosen) {
            let slides: Vec<&str> = pick.variants.iter().map(|v| v.slide.as_str()).collect();
            return Err(chosen_node.error(
                format!(
                    "chosen is one of the variants, {}, or {}",
                    slides.join(", "),
                    Self::NONE
                ),
                None,
            ));
        }
        Ok(PickResolution {
            by,
            date,
            rev,
            shown,
            chosen,
            why,
        })
    }

    fn read_shown(node: &Node, pick: &Pick) -> Result<Vec<String>, LoadError> {
        if !node.is_map() {
            return Err(node.error(
                format!(
                    "write shown as each letter the reviewer saw with its variant, as A: {}",
                    pick.variants[0].slide
                ),
                None,
            ));
        }
        let mut shown = Vec::new();
        for (letter, slide) in node.as_map()?.entries() {
            let expected = Self::letter(shown.len());
            if letter != expected {
                return Err(slide.error(
                    format!(
                        "shown letters the variants A, B, C in order, so {letter} should be {expected}"
                    ),
                    None,
                ));
            }
            shown.push(slide.as_string()?);
        }
        Ok(shown)
    }

    /// The letter the preview shows the variant at `index` under.
    pub fn letter(index: usize) -> String {
        ((b'A' + index as u8) as char).to_string()
    }

    pub fn slides(pick: &Pick) -> impl Iterator<Item = &str> {
        pick.variants.iter().map(|v| v.slide.as_str())
    }

    fn shuffled(pick: &Pick, shown: &[String]) -> bool {
        let mut a: Vec<&str> = shown.iter().map(String::as_str).collect();
        let mut b: Vec<&str> = Self::slides(pick).collect();
        a.sort_unstable();
        b.sort_unstable();
        a == b
    }

    /// What an export says of each placed pick still open and of each slide the reviewer rejected.
    pub fn warnings(presentation: &Presentation) -> Vec<String> {
        let offered = presentation.offered();
        presentation
            .slides
            .iter()
            .filter_map(|slide| {
                if let Some(rejected) = &slide.rejected {
                    return Some(format!(
                        "slide {} is {}, which the reviewer rejected in pick {}",
                        slide.number, slide.id, rejected.pick
                    ));
                }
                let pick = slide.pick.as_deref()?;
                let variants: Vec<&str> = offered
                    .iter()
                    .filter(|each| each.pick.as_deref() == Some(pick))
                    .map(|each| each.id.as_str())
                    .collect();
                Some(format!(
                    "slide {} is {}, the first variant of pick {pick}, which waits on the reviewer to keep one of {}",
                    slide.number,
                    slide.id,
                    variants.join(", ")
                ))
            })
            .collect()
    }

    /// Whether a rejected slide's file, its mark aside, differs from the commit its pick was resolved at.
    pub fn changed_since_rejected(presentation: &Presentation, slide: &Slide) -> bool {
        let Some(rejected) = &slide.rejected else {
            return false;
        };
        let pick = &rejected.pick;
        let root = Path::new(&presentation.root);
        let Ok(resolved) = Self::load_resolved(root, root, None) else {
            return false;
        };
        let Some(rev) = resolved
            .iter()
            .rev()
            .find(|each| &each.id == pick)
            .and_then(|each| each.resolved.as_ref())
            .and_then(|r| r.rev.as_deref())
        else {
            return false;
        };
        let path = root.join("slides").join(format!("{}.yaml", slide.id));
        if !path.is_file() {
            return false;
        }
        let Some(info) = Revisions::try_locate(root) else {
            return false;
        };
        let Ok(commit) = Revisions::commit(root, rev) else {
            return false;
        };
        let slides_rel = if info.presentation == "." {
            "slides".to_string()
        } else {
            format!("{}/slides", info.presentation)
        };
        let Ok(Some(then)) = GitObjects::for_repo(Path::new(&info.top))
            .try_read_text(&format!("{commit}:{slides_rel}/{}.yaml", slide.id))
        else {
            return false;
        };
        let Ok(now) = fs::read_to_string(&path) else {
            return false;
        };
        let normalize = |text: &str| {
            Self::unmarked(text, Some(pick))
                .replace("\r\n", "\n")
                .trim_end()
                .to_string()
        };
        normalize(&now) != normalize(&then)
    }

    /// A slide's text without its `rejected` line; with `pick`, only a line naming that pick.
    pub fn unmarked(text: &str, pick: Option<&str>) -> String {
        let Ok(doc) = SourceFile::new("", "").load_text(text, "picks") else {
            return text.to_string();
        };
        let YamlNode::Mapping { children, .. } = &doc.yaml else {
            return text.to_string();
        };
        let found = children.iter().find_map(|(k, v)| match (k, v) {
            (
                YamlNode::Scalar { value: key_val, .. },
                YamlNode::Scalar { value: val_str, .. },
            ) if key_val == "rejected" => Some((k, val_str)),
            _ => None,
        });
        let Some((key_node, val_str)) = found else {
            return text.to_string();
        };
        if let Some(expected) = pick {
            if val_str != expected {
                return text.to_string();
            }
        }
        let val_node = children
            .iter()
            .find(|(k, _)| matches!(k, YamlNode::Scalar { value, .. } if value == "rejected"))
            .map(|(_, v)| v)
            .unwrap();
        let start = line_start(text, key_node.start_byte());
        let end_byte = val_node.end_byte().min(text.len());
        let after = text[end_byte..].find('\n').map(|rel| end_byte + rel);
        let tail = match after {
            Some(nl) => &text[nl + 1..],
            None => "",
        };
        format!("{}{}", &text[..start], tail)
    }
}
