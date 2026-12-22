use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use http::StatusCode;
use pintura_edit::{DeckDiff, Differ, Patcher, SaveStatus, Saves, Snapshot as EditSnapshot, ValueEdit};
use pintura_loader::load_at_revision;
use pintura_model::{DeckVersion, FileSystem, Presentation, Revisions, json};
use pintura_scene::{DeckPayload, PayloadBuilder, SceneBuilder};
use serde::{Deserialize, Serialize};

use crate::store::PresentationStore;

pub fn slide_file(presentation: &Presentation, slide: &str) -> PathBuf {
    Path::new(&presentation.root)
        .join("slides")
        .join(format!("{slide}.yaml"))
}

/// An element, the title, or a placeholder of a slide, or with no id the whole slide, to write back as
/// the revision `base` has it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RevertRequest {
    pub base: String,
    pub slide: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
}

/// The changes since a version, or between two; `latest` names the slides a later version draws as
/// the working tree does, which take comments though the version shows in its place.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComparePayload {
    pub base: String,
    pub commit: String,
    pub version: DeckVersion,
    pub before: DeckPayload,
    pub diff: DeckDiff,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_save: Option<DeckVersion>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head: Option<DeckVersion>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<DeckPayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest: Option<Vec<String>>,
}

/// A version that changed a slide as drawn, and the version before it, with the name the slide has at
/// the later one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlideStep {
    pub base: DeckVersion,
    pub head: DeckVersion,
    pub slide: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompareError {
    pub status: StatusCode,
    pub message: String,
    pub slide: Option<String>,
    pub aborted: bool,
}

impl CompareError {
    pub fn conflict(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::CONFLICT,
            message: message.into(),
            slide: None,
            aborted: false,
        }
    }

    pub fn bad_request(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            message: message.into(),
            slide: None,
            aborted: false,
        }
    }

    pub fn not_found(message: impl Into<String>, slide: Option<String>) -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            message: message.into(),
            slide,
            aborted: false,
        }
    }

    pub fn unprocessable(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::UNPROCESSABLE_ENTITY,
            message: message.into(),
            slide: None,
            aborted: false,
        }
    }

    pub fn aborted() -> Self {
        Self {
            status: StatusCode::REQUEST_TIMEOUT,
            message: "request aborted".to_string(),
            slide: None,
            aborted: true,
        }
    }
}

pub struct RevertPlan {
    pub presentation: Arc<Presentation>,
    pub slide: String,
    pub edits: Vec<ValueEdit>,
}

#[derive(Clone)]
struct Side {
    commit: String,
    version: DeckVersion,
    presentation: Arc<Presentation>,
    deck: DeckPayload,
    media: HashSet<String>,
}

struct CachedAnswer {
    base: Option<String>,
    commit: String,
    head: Option<String>,
    after: Arc<Presentation>,
    diff: DeckDiff,
    json: String,
}

#[derive(Default)]
struct CompareState {
    answer: Option<CachedAnswer>,
}

#[derive(Default)]
struct HistoryCache {
    changed_slides: HashMap<String, (HashSet<String>, HashMap<String, String>)>,
}

/// Compares the working tree against a revision for the page. The last revisions are loaded once per
/// commit, and the diff again only when the commit or the working tree's model moves, which a line moving
/// without the drawing changing still does.
pub struct Comparison {
    store: Arc<PresentationStore>,
    gate: Mutex<CompareState>,
    sides: RwLock<Vec<Side>>,
    history_gate: Mutex<HistoryCache>,
    renames: Mutex<HashMap<(String, String), HashMap<String, String>>>,
}

impl Comparison {
    pub fn new(store: Arc<PresentationStore>) -> Self {
        Self {
            store,
            gate: Mutex::new(CompareState::default()),
            sides: RwLock::new(Vec::new()),
            history_gate: Mutex::new(HistoryCache::default()),
            renames: Mutex::new(HashMap::new()),
        }
    }

    /// Without a revision, the changes since the last save, or the changes that save made when there are
    /// none, so a page left open shows each round as it's saved. With a head, the changes between two versions.
    pub fn answer(
        &self,
        revision: Option<&str>,
        head: Option<&str>,
    ) -> Result<String, CompareError> {
        let commit = Revisions::commit(self.store.root(), revision.unwrap_or("HEAD"))
            .map_err(|e| CompareError::conflict(e.to_string()))?;
        let head_commit = match head {
            Some(h) => Some(
                Revisions::commit(self.store.root(), h)
                    .map_err(|e| CompareError::conflict(e.to_string()))?,
            ),
            None => None,
        };

        let mut state = self.gate.lock().unwrap_or_else(|e| e.into_inner());
        let Some(current) = self.store.presentation() else {
            return Err(CompareError::conflict(
                "the presentation doesn't load; fix its error first",
            ));
        };
        if self.store.deck().error.is_some() {
            return Err(CompareError::conflict(
                "the presentation doesn't load; fix its error first",
            ));
        }
        if let Some(last) = &state.answer {
            if last.base.as_deref() == revision
                && last.commit == commit
                && last.head == head_commit
                && Arc::ptr_eq(&last.after, &current)
            {
                return Ok(last.json.clone());
            }
        }

        let payload = if let Some(hc) = &head_commit {
            let earlier = self.before(&commit)?;
            let later = self.before(hc)?;
            let ren_hc = self.renamed(hc, None)?;
            let latest = Differ::compare(&later.presentation, &current, false, Some(&ren_hc));
            // A slide renamed since takes its comments under a name the version doesn't know it by.
            let mut since: HashSet<String> = latest
                .slides
                .iter()
                .filter(|s| s.status != "moved")
                .map(|s| s.id.clone())
                .collect();
            if let Some(ren) = &latest.renamed {
                for v in ren.values() {
                    since.insert(v.clone());
                }
            }
            let latest_ids: Vec<String> = later
                .presentation
                .slides
                .iter()
                .map(|s| s.id.clone())
                .filter(|id| !since.contains(id))
                .collect();
            let ren_pair = self.renamed(&commit, Some(hc))?;
            let diff = Differ::compare(
                &earlier.presentation,
                &later.presentation,
                false,
                Some(&ren_pair),
            );
            ComparePayload {
                base: revision.unwrap_or("HEAD").to_string(),
                commit: commit.clone(),
                version: earlier.version,
                before: earlier.deck,
                diff,
                last_save: None,
                head: Some(later.version),
                after: Some(later.deck),
                latest: Some(latest_ids),
            }
        } else {
            let mut payload = self.compare(revision.unwrap_or("HEAD"), &commit, &current)?;
            if revision.is_none() && payload.diff.slides.is_empty() {
                let versions = Revisions::versions(self.store.root(), 2);
                if let [saved, previous] = versions.as_slice() {
                    let mut prev_payload =
                        self.compare(&previous.commit, &previous.commit, &current)?;
                    prev_payload.last_save = Some(saved.clone());
                    payload = prev_payload;
                }
            }
            payload
        };

        let json = json::to_string(&payload)
            .map_err(|e| CompareError::conflict(format!("serialization failed: {e}")))?;
        state.answer = Some(CachedAnswer {
            base: revision.map(str::to_string),
            commit,
            head: head_commit,
            after: current,
            diff: payload.diff,
            json: json.clone(),
        });
        Ok(json)
    }

    /// A revision's deck as the page draws it, which needn't be the working tree's to load.
    pub fn deck(&self, revision: &str) -> Result<DeckPayload, CompareError> {
        let commit = Revisions::commit(self.store.root(), revision)
            .map_err(|e| CompareError::conflict(e.to_string()))?;
        let _state = self.gate.lock().unwrap_or_else(|e| e.into_inner());
        Ok(self.before(&commit)?.deck)
    }

    /// The nearest version before or after one that changed the slide, which is named as that one has
    /// it and followed through its renames. A page that stops waiting stops the walk at the next
    /// version, keeping what it learned of those it passed.
    pub fn step(
        &self,
        mut slide: String,
        before: Option<&str>,
        after: Option<&str>,
        aborted: Option<&AtomicBool>,
    ) -> Result<SlideStep, CompareError> {
        if before.is_some() == after.is_some() {
            return Err(CompareError::bad_request("name one of before or after"));
        }
        let rev = before.or(after).unwrap();
        let from = Revisions::commit(self.store.root(), rev)
            .map_err(|e| CompareError::conflict(e.to_string()))?;
        let versions = Revisions::versions(self.store.root(), 50);
        let Some(index) = versions.iter().position(|v| v.commit == from) else {
            let short: String = rev.chars().take(7.min(from.len())).collect();
            return Err(CompareError::not_found(
                format!("{short} isn't among the last {} versions", versions.len()),
                None,
            ));
        };

        // Newest first, so earlier versions lie at higher indexes, and each version's previous one at the next.
        let candidates: Vec<usize> = if before.is_some() {
            (index..versions.len().saturating_sub(1)).collect()
        } else {
            (0..index).rev().collect()
        };

        let mut cache = self.history_gate.lock().unwrap_or_else(|e| e.into_inner());
        let mut loaded: HashMap<String, Arc<Presentation>> = HashMap::new();
        for candidate in candidates {
            if aborted.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
                return Err(CompareError::aborted());
            }
            let Some((changed, renamed)) = self.changes(
                &mut cache,
                &slide,
                &versions[candidate],
                &versions[candidate + 1],
                &mut loaded,
            )?
            else {
                continue;
            };
            let was = renamed.get(&slide).cloned();
            let now = renamed
                .iter()
                .find(|(_, v)| v.as_str() == slide.as_str())
                .map(|(k, _)| k.clone());
            let here = if before.is_some() {
                slide.clone()
            } else {
                now.unwrap_or_else(|| slide.clone())
            };
            if changed.contains(&here) {
                return Ok(SlideStep {
                    base: versions[candidate + 1].clone(),
                    head: versions[candidate].clone(),
                    slide: here,
                });
            }
            slide = if before.is_some() {
                was.unwrap_or(slide)
            } else {
                here
            };
        }

        Err(CompareError::not_found(
            format!(
                "no {} version changed {slide}",
                if before.is_some() { "earlier" } else { "later" }
            ),
            Some(slide),
        ))
    }

    // What a version changed and renamed, or None when it changed only other slides' files: each slide's
    // file draws only that slide, so such a version is passed over without loading it. Called under history_gate.
    fn changes(
        &self,
        cache: &mut HistoryCache,
        slide: &str,
        version: &DeckVersion,
        previous: &DeckVersion,
        loaded: &mut HashMap<String, Arc<Presentation>>,
    ) -> Result<Option<(HashSet<String>, HashMap<String, String>)>, CompareError> {
        if let Some(existing) = cache.changed_slides.get(&version.commit) {
            return Ok(Some(existing.clone()));
        }
        let scope = Revisions::scope(self.store.root())
            .map_err(|e| CompareError::conflict(e.to_string()))?;
        let files = Revisions::changed_files(&scope, &previous.commit, &version.commit)
            .map_err(|e| CompareError::conflict(e.to_string()))?;
        if files
            .iter()
            .all(|file| matches!(scope.slide(file), Some(ref touched) if touched != slide))
        {
            return Ok(None);
        }
        let prev_pres = self.load_for_history(&previous.commit, loaded)?;
        let cur_pres = self.load_for_history(&version.commit, loaded)?;
        let ren = self.renamed(&previous.commit, Some(&version.commit))?;
        let diff = Differ::compare(&prev_pres, &cur_pres, false, Some(&ren));
        let changed: HashSet<String> = diff.slides.into_iter().map(|s| s.id).collect();
        let renamed: HashMap<String, String> = diff
            .renamed
            .unwrap_or_default()
            .into_iter()
            .collect();
        let entry = (changed, renamed);
        cache
            .changed_slides
            .insert(version.commit.clone(), entry.clone());
        Ok(Some(entry))
    }

    fn load_for_history(
        &self,
        commit: &str,
        loaded: &mut HashMap<String, Arc<Presentation>>,
    ) -> Result<Arc<Presentation>, CompareError> {
        if let Some(pres) = loaded.get(commit) {
            return Ok(Arc::clone(pres));
        }
        let books = self.store.books();
        let pres = Arc::new(
            load_at_revision(self.store.root(), commit, None, books.as_deref())
                .map_err(|e| CompareError::conflict(e.to_string()))?,
        );
        loaded.insert(commit.to_string(), Arc::clone(&pres));
        Ok(pres)
    }

    /// Computes the edits that write a slide-owned item, or the whole slide's file, back as the revision has it.
    pub fn prepare_revert(&self, request: &RevertRequest) -> Result<RevertPlan, CompareError> {
        let commit = Revisions::commit(self.store.root(), &request.base)
            .map_err(|e| CompareError::conflict(e.to_string()))?;
        let (current, side) = {
            let _state = self.gate.lock().unwrap_or_else(|e| e.into_inner());
            let Some(presentation) = self.store.presentation() else {
                return Err(CompareError::conflict(
                    "the presentation doesn't load; fix its error first",
                ));
            };
            if self.store.deck().error.is_some() {
                return Err(CompareError::conflict(
                    "the presentation doesn't load; fix its error first",
                ));
            }
            let side = self.before(&commit)?;
            (presentation, side)
        };

        let now = current.slides.iter().find(|s| s.id == request.slide);
        let ren = self.renamed(&side.commit, None)?;
        let was = side
            .presentation
            .slides
            .iter()
            .find(|s| s.id == request.slide)
            .or_else(|| {
                ren.get(&request.slide)
                    .and_then(|name| side.presentation.slides.iter().find(|s| s.id == *name))
            });
        let (Some(now), Some(was)) = (now, was) else {
            return Err(CompareError::unprocessable(format!(
                "{} was {} since {}; revert it in presentation.yaml",
                request.slide,
                if now.is_none() { "removed" } else { "added" },
                request.base
            )));
        };

        let mut path: Option<String> = None;
        if let Some(id) = &request.id {
            if request.owner.as_deref() != Some("slide") {
                return Err(CompareError::unprocessable(format!(
                    "{id} is on the {}; revert it there",
                    request.owner.as_deref().unwrap_or("unknown")
                )));
            }
            path = Self::item_path(&current, now, id)
                .or_else(|| Self::item_path(&side.presentation, was, id));
            if path.is_none() {
                return Err(CompareError::not_found(
                    format!("no {id} on {}", request.slide),
                    None,
                ));
            }
        }

        let now_text = fs::read_to_string(slide_file(&current, &now.id))
            .map_err(|e| CompareError::unprocessable(e.to_string()))?;
        let was_text = side
            .presentation
            .files
            .read_all_text(&slide_file(&side.presentation, &was.id))
            .map_err(|e| CompareError::unprocessable(e.to_string()))?;
        let edits = Patcher::revert(&now_text, &was_text, path.as_deref())
            .map_err(|e| CompareError::unprocessable(e.message))?;
        if edits.is_empty() {
            return Err(CompareError::unprocessable(format!(
                "{} reads in its file as {} has it; what changed came from the theme, the layout, or the files they read",
                request.id.as_deref().unwrap_or(&request.slide),
                request.base
            )));
        }

        let slide_id = now.id.clone();
        Ok(RevertPlan {
            presentation: current,
            slide: slide_id,
            edits,
        })
    }

    fn item_path(
        presentation: &Presentation,
        slide: &pintura_model::Slide,
        id: &str,
    ) -> Option<String> {
        if slide.error.is_some() {
            return None;
        }
        let scene = SceneBuilder::build(presentation, slide).ok()?;
        let item = scene
            .items
            .into_iter()
            .find(|candidate| candidate.id == id && candidate.owner == "slide")?;
        if let Some(element) = item.element {
            return Some(element.origin.path);
        }
        if item.role.as_deref() == Some("title") {
            slide.title.as_ref().map(|t| t.origin.path.clone())
        } else {
            slide.placeholders.get(&item.id).map(|p| p.origin.path.clone())
        }
    }

    /// The cached presentation and diff against `commit` for `current`, reusing the loaded revision
    /// and diff already computed for the page.
    pub fn diff(&self, commit: &str, current: &Presentation) -> Option<(Presentation, DeckDiff)> {
        let state = self.gate.lock().unwrap_or_else(|e| e.into_inner());
        let side = self.before(commit).ok()?;
        if let Some(last) = &state.answer {
            if last.commit == commit && last.head.is_none() && std::ptr::eq(last.after.as_ref(), current) {
                return Some(((*side.presentation).clone(), last.diff.clone()));
            }
        }
        Some((
            (*side.presentation).clone(),
            Differ::compare(&side.presentation, current, false, None),
        ))
    }

    fn compare(
        &self,
        revision: &str,
        commit: &str,
        current: &Presentation,
    ) -> Result<ComparePayload, CompareError> {
        let side = self.before(commit)?;
        let ren = self.renamed(commit, None)?;
        let diff = Differ::compare(&side.presentation, current, false, Some(&ren));
        Ok(ComparePayload {
            base: revision.to_string(),
            commit: commit.to_string(),
            version: side.version,
            before: side.deck,
            diff,
            last_save: None,
            head: None,
            after: None,
            latest: None,
        })
    }

    /// The slides renamed between two commits, or since one as far as the last commit, which is as far
    /// as git knows the working tree's names.
    fn renamed(
        &self,
        from: &str,
        to: Option<&str>,
    ) -> Result<HashMap<String, String>, CompareError> {
        let to_commit = match to {
            Some(t) => t.to_string(),
            None => Revisions::commit(self.store.root(), "HEAD")
                .map_err(|e| CompareError::conflict(e.to_string()))?,
        };
        let key = (from.to_string(), to_commit.clone());
        if let Some(existing) = self
            .renames
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key)
        {
            return Ok(existing.clone());
        }
        let computed = Revisions::renamed(self.store.root(), from, &to_commit)
            .map_err(|e| CompareError::conflict(e.to_string()))?;
        self.renames
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key, computed.clone());
        Ok(computed)
    }

    // Three: with nothing unsaved the page compares against the last save and then the version before it,
    // and between two versions it keeps both. Called under `gate`.
    fn before(&self, commit: &str) -> Result<Side, CompareError> {
        if let Some(kept) = self
            .sides
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|side| side.commit == commit)
            .cloned()
        {
            return Ok(kept);
        }
        let books = self.store.books();
        let presentation = Arc::new(
            load_at_revision(self.store.root(), commit, None, books.as_deref())
                .map_err(|e| CompareError::conflict(e.to_string()))?,
        );
        let version = Revisions::describe(self.store.root(), commit)
            .map_err(|e| CompareError::conflict(e.to_string()))?;
        let files_ref: &dyn FileSystem = presentation.files.as_ref();
        let deck = PayloadBuilder::build(
            &presentation,
            0,
            |path, fill| PresentationStore::media_url(files_ref, path, fill),
            None,
        );
        let media = PresentationStore::media(&presentation);
        let loaded = Side {
            commit: commit.to_string(),
            version,
            presentation,
            deck,
            media,
        };
        let mut sides = self.sides.write().unwrap_or_else(|e| e.into_inner());
        let tail_start = sides.len().saturating_sub(2);
        let mut kept: Vec<Side> = sides[tail_start..].to_vec();
        kept.push(loaded.clone());
        *sides = kept;
        Ok(loaded)
    }

    /// The files of the loaded revision at `commit`, when it places or ships `path`.
    pub fn media(&self, path: &str, commit: &str) -> Option<Arc<dyn FileSystem>> {
        let sides = self.sides.read().unwrap_or_else(|e| e.into_inner());
        let side = sides
            .iter()
            .find(|side| side.commit == commit && side.media.contains(path))?;
        if side.presentation.files.exists(Path::new(path)) {
            Some(Arc::clone(&side.presentation.files))
        } else {
            None
        }
    }
}

#[derive(Default)]
struct SaveCacheState {
    status_key: Option<(i64, i64)>,
    status: Option<SaveStatus>,
    snapshot_key: Option<(i64, i64)>,
    snapshot: Option<Option<EditSnapshot>>,
}

/// Caches `Saves::status` and `Saves::snapshot` for one store version and HEAD, so reloads across open
/// tabs and back-to-back comments don't repeat the same git calls.
pub struct SaveCache {
    store: Arc<PresentationStore>,
    gate: Mutex<SaveCacheState>,
}

impl SaveCache {
    pub fn new(store: Arc<PresentationStore>) -> Self {
        Self {
            store,
            gate: Mutex::new(SaveCacheState::default()),
        }
    }

    pub fn status(&self) -> Result<SaveStatus, String> {
        let key = (self.store.change_version(), self.store.head_version());
        let mut state = self.gate.lock().unwrap_or_else(|e| e.into_inner());
        if state.status_key == Some(key) {
            if let Some(status) = &state.status {
                return Ok(status.clone());
            }
        }
        let computed = Saves::status(self.store.root())?;
        state.status_key = Some(key);
        state.status = Some(computed.clone());
        Ok(computed)
    }

    pub fn snapshot(&self) -> Option<EditSnapshot> {
        let key = (self.store.change_version(), self.store.head_version());
        let mut state = self.gate.lock().unwrap_or_else(|e| e.into_inner());
        if state.snapshot_key == Some(key) {
            if let Some(snap) = &state.snapshot {
                return snap.clone();
            }
        }
        let computed = Saves::snapshot(self.store.root());
        state.snapshot_key = Some(key);
        state.snapshot = Some(computed.clone());
        computed
    }

    pub fn invalidate(&self) {
        let mut state = self.gate.lock().unwrap_or_else(|e| e.into_inner());
        *state = SaveCacheState::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;
    use std::process::Command;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn workspace_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf()
    }

    fn copy_dir_all(src: &Path, dst: &Path) -> std::io::Result<()> {
        fs::create_dir_all(dst)?;
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            let ty = entry.file_type()?;
            if ty.is_dir() {
                copy_dir_all(&entry.path(), &dst.join(entry.file_name()))?;
            } else {
                fs::copy(entry.path(), dst.join(entry.file_name()))?;
            }
        }
        Ok(())
    }

    fn git(dir: &Path, args: &[&str]) {
        let out = Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
    }

    #[test]
    fn comparison_save_cache_and_history_work_on_git_deck() {
        let ws = workspace_root();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let tmp = env::temp_dir().join(format!(
            "pintura-comparison-test-{}-{nanos}",
            std::process::id()
        ));
        let deck_dir = tmp.join("deck");
        let theme_dir = tmp.join("theme");
        let wwwroot = tmp.join("wwwroot");
        fs::create_dir_all(&wwwroot).unwrap();
        copy_dir_all(&ws.join("presentations/example"), &deck_dir).unwrap();
        copy_dir_all(&ws.join("themes/acme"), &theme_dir).unwrap();
        let manifest_path = deck_dir.join("presentation.yaml");
        let orig_manifest = fs::read_to_string(&manifest_path).unwrap();
        fs::write(
            &manifest_path,
            orig_manifest.replace("../../themes/acme", "../theme"),
        )
        .unwrap();

        git(&tmp, &["init", "-q"]);
        git(&tmp, &["config", "user.name", "Test"]);
        git(&tmp, &["config", "user.email", "test@example.com"]);
        git(&tmp, &["add", "-A"]);
        git(&tmp, &["commit", "-q", "-m", "Initial"]);

        let store = PresentationStore::new(
            &deck_dir,
            &wwwroot,
            PresentationStore::null_log(),
            None,
            false,
        );
        let comparison = Comparison::new(Arc::clone(&store));
        let save_cache = SaveCache::new(Arc::clone(&store));

        let status = save_cache.status().unwrap();
        assert!(!status.unsaved);
        assert_eq!(status.next, 2);

        // Edit first slide title
        let first_slide = store.deck().slides[0].id.clone();
        let slide_path = deck_dir.join("slides").join(format!("{first_slide}.yaml"));
        let before_slide = fs::read_to_string(&slide_path).unwrap();
        fs::write(&slide_path, before_slide.replace("Acme", "Acme Updated")).unwrap();
        store.refresh();

        let compare_json = comparison.answer(None, None).unwrap();
        assert!(compare_json.contains(&first_slide));

        // Commit second version
        git(&tmp, &["add", "-A"]);
        git(&tmp, &["commit", "-q", "-m", "Updated cover"]);
        store.refresh();

        // History step before HEAD finds Initial -> Updated cover
        let step = comparison
            .step(first_slide.clone(), Some("HEAD"), None, None)
            .unwrap();
        assert_eq!(step.slide, first_slide);
        assert_eq!(step.head.subject, "Updated cover");
        assert_eq!(step.base.subject, "Initial");

        // Prepare revert of whole slide back to HEAD~1
        let plan = comparison
            .prepare_revert(&RevertRequest {
                base: "HEAD~1".to_string(),
                slide: first_slide.clone(),
                id: None,
                owner: None,
            })
            .unwrap();
        assert!(!plan.edits.is_empty());

        // Clean compare against HEAD falls back to previous commit with lastSave
        let clean_json = comparison.answer(None, None).unwrap();
        let clean_val: serde_json::Value = serde_json::from_str(&clean_json).unwrap();
        assert!(clean_val.get("lastSave").is_some());
        assert_eq!(clean_val["lastSave"]["subject"], "Updated cover");

        // Two-version compare (HEAD~1 vs HEAD) includes head, after, and latest
        let two_json = comparison.answer(Some("HEAD~1"), Some("HEAD")).unwrap();
        let two_val: serde_json::Value = serde_json::from_str(&two_json).unwrap();
        assert_eq!(two_val["head"]["subject"], "Updated cover");
        assert!(two_val.get("after").is_some());
        assert!(two_val["latest"].is_array());

        // Media from cached revision commit is served when present
        let head_commit = Revisions::commit(&deck_dir, "HEAD").unwrap();
        let theme_face = store.presentation().unwrap().theme.faces.first().map(|f| f.path.clone());
        if let Some(face_path) = theme_face {
            assert!(comparison.media(&face_path, &head_commit).is_some());
        }

        // SaveCache invalidation resets cached state
        save_cache.invalidate();
        assert!(!save_cache.status().unwrap().unsaved);

        drop(store);
        let _ = fs::remove_dir_all(&tmp);
    }
}
