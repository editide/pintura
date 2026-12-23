use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use pintura_model::{Presentation, SlideSelection, full_path};
use serde_json::Value;

use super::svg::{Drawing, Rasterize, draw_svgs, drawing, picture_properties};
use super::{ExportBilling, Exporter, id};
use crate::manifest::{ExportManifest, ExportedSlide, suffixed};
use crate::model::ExportBuilder;
use crate::node::{Object, items};
use crate::package;
use crate::tools::{ToolHost, ToolSession, Tools};
use crate::vocabulary::Workarounds;

static BLANK: &[u8] = include_bytes!("../../../../../src/Pintura/Resources/blank.pptx");

/// The API's largest attachment.
const MOST_PICTURE_BYTES: u64 = 10 * 1024 * 1024;

pub struct ExportOptions<'o> {
    /// Hears the share of the calls made, against an estimate, so it stops short of 1.
    pub progress: Option<&'o dyn Fn(f64)>,
    /// Whether to write every slide, whatever an earlier export left.
    pub fresh: bool,
    /// Writes just these slides: into a deck an earlier export wrote, alongside its other slides, left as they were,
    /// and refusing one it would have to replace.
    pub only: Option<&'o SlideSelection>,
    pub rasterize: Rasterize<'o>,
}

#[derive(Debug, Clone)]
pub struct ExportReport {
    pub file: PathBuf,
    pub slides: usize,
    pub calls: usize,
    pub elapsed: Duration,
    pub gaps: Vec<String>,
    pub reused: usize,
    pub workarounds: Vec<String>,
    /// Where the deck went, saved since its last export, such as in PowerPoint, before this one replaced it.
    pub edited: Option<PathBuf>,
    pub billed: ExportBilling,
}

struct CountingTools<'t> {
    inner: &'t dyn ToolSession,
    calls: Cell<usize>,
    called: &'t dyn Fn(usize),
}

impl Tools for CountingTools<'_> {
    fn call(&self, tool: &str, input: Object) -> Result<Value, String> {
        let answer = self.inner.call(tool, input)?;
        self.calls.set(self.calls.get() + 1);
        (self.called)(self.calls.get());
        Ok(answer)
    }
}

/// A folder of the export's own, gone when it ends.
struct Scratch(PathBuf);

static NEXT_SCRATCH: AtomicU64 = AtomicU64::new(0);

impl Scratch {
    fn new() -> Result<Self, String> {
        loop {
            let number = NEXT_SCRATCH.fetch_add(1, Ordering::Relaxed);
            let folder = std::env::temp_dir().join(format!("pintura-export-{}-{number}", std::process::id()));
            match fs::create_dir(&folder) {
                Ok(()) => return Ok(Self(folder)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(at(&folder)(error)),
            }
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn at(path: &Path) -> impl Fn(io::Error) -> String {
    move |error| format!("{}: {error}", path.display())
}

/// What an earlier export left to build on: its slides, and the gaps its design raised.
struct Held {
    slides: Vec<ExportedSlide>,
    design_gaps: Vec<String>,
}

impl Exporter<'_> {
    /// Where a failed export saves completed slides so the next run resumes incrementally.
    pub fn resume_path(file: &Path) -> PathBuf {
        suffixed(file, ".partial.pptx")
    }

    /// The presentation as the export writes it, without the layouts no slide uses, as editide bills each layout
    /// written.
    pub fn model(presentation: &Presentation) -> Result<Value, String> {
        let mut deck =
            serde_json::to_value(ExportBuilder::build(presentation)?).map_err(|error| error.to_string())?;
        let used: HashSet<String> =
            items(&deck["slides"]).iter().filter_map(|slide| slide["layout"].as_str()).map(str::to_string).collect();
        if let Some(layouts) = deck["layouts"].as_array_mut() {
            layouts.retain(|layout| used.contains(id(layout)));
        }
        Ok(deck)
    }

    /// Writes `presentation` to `output` through `tools`, attaching each picture once. A deck an earlier export wrote,
    /// unedited since and with the same design, keeps its unchanged slides; any other starts from the blank deck at the
    /// presentation's size.
    pub fn write(
        presentation: &Presentation,
        output: &Path,
        tools: &dyn ToolHost,
        options: &ExportOptions,
    ) -> Result<ExportReport, String> {
        let started = Instant::now();
        let root = Path::new(&presentation.root);
        let file = full_path(output);
        let folder = file.parent().ok_or_else(|| format!("{} names no file", file.display()))?;
        fs::create_dir_all(folder).map_err(at(folder))?;
        let mut deck = Self::model(presentation)?;
        let design = ExportManifest::design_hash(&deck, root);
        let (mut previous, edited) = ExportManifest::inspect(&file);
        if options.fresh {
            previous = None;
        }
        let kept = match options.only {
            Some(only) => narrow(&mut deck, &file, only, previous.as_ref(), edited, &design)?,
            None => HashSet::new(),
        };
        refuse_unwritable(&deck)?;

        let resume = Self::resume_path(&file);
        let resumed = if options.fresh || options.only.is_some() { None } else { ExportManifest::read(&resume) };
        let resumed = resumed.filter(|manifest| manifest.design == design);
        let from_resume = resumed.is_some();
        let previous = resumed.or(previous).filter(|manifest| manifest.design == design);
        // Hashed before anything is uploaded, so a picture replaced during the export is exported again next time.
        let mut hashes: HashMap<String, String> = items(&deck["slides"])
            .iter()
            .map(|slide| (id(slide).to_string(), ExportManifest::slide_hash(slide, root)))
            .collect();
        for slide in previous.iter().flat_map(|manifest| &manifest.slides).filter(|slide| kept.contains(&slide.id)) {
            hashes.insert(slide.id.clone(), slide.hash.clone());
        }
        let count = items(&deck["slides"]).len();
        if let Some(previous) = previous.as_ref().filter(|manifest| !from_resume && unchanged(&deck, manifest, &hashes))
        {
            let gaps: BTreeSet<&String> =
                previous.design_gaps.iter().chain(previous.slides.iter().flat_map(|slide| &slide.gaps)).collect();
            return Ok(ExportReport {
                file,
                slides: count,
                calls: 0,
                elapsed: started.elapsed(),
                gaps: gaps.into_iter().cloned().collect(),
                reused: previous.slides.len(),
                workarounds: Vec::new(),
                edited: None,
                billed: ExportBilling::default(),
            });
        }
        let passes =
            passes(&deck, previous.as_ref().map(|manifest| &manifest.slides[..]), &hashes, root, tools.most_pictures())?;
        check_writable(&file)?;

        let scratch = Scratch::new()?;
        let mut workarounds = Workarounds::default();
        let name = file.file_name().ok_or_else(|| format!("{} names no file", file.display()))?;
        let start = scratch.0.join(name);
        if previous.is_some() {
            let base = if from_resume { &resume } else { &file };
            fs::copy(base, &start).map_err(at(base))?;
        } else {
            fs::write(&start, BLANK).map_err(at(&start))?;
            package::resize(&start, [presentation.size[0], presentation.size[1]])?;
            workarounds
                .add("slide size: editide's tools can't set slide size, so ppt/presentation.xml is patched directly");
        }
        package::describe(&start, &presentation.name)?;
        workarounds.add("deck metadata: editide's tools can't set title or dates, so docProps/core.xml is patched directly");
        let drawn = draw_svgs(&deck, root, options.rasterize)?;
        let attachment = |drawing: &Drawing| drawn.get(drawing).unwrap_or(&drawing.0).clone();
        for properties in picture_properties(&deck) {
            let picture = attachment(&drawing(properties, root, &deck));
            if fs::metadata(&picture).map_err(at(&picture))?.len() > MOST_PICTURE_BYTES {
                return Err(format!(
                    "picture {} is over {} MB, the most an export takes",
                    properties["picture"].as_str().unwrap_or_default(),
                    MOST_PICTURE_BYTES / 1024 / 1024
                ));
            }
        }

        // About five calls a slide, and twenty for the theme and layouts.
        let expected = (if previous.is_some() { 0 } else { 20 } + 5 * count) as f64;
        let mut pending: HashSet<&String> = passes.iter().flatten().collect();
        let mut held = previous
            .map(|manifest| Held { slides: manifest.slides, design_gaps: manifest.design_gaps });
        let mut report = ExportReport {
            file: file.clone(),
            slides: count,
            calls: 0,
            elapsed: Duration::ZERO,
            gaps: Vec::new(),
            reused: 0,
            workarounds: Vec::new(),
            edited: None,
            billed: ExportBilling::default(),
        };
        let mut saved = start;
        for (index, pass) in passes.iter().enumerate() {
            for slide in pass {
                pending.remove(slide);
            }
            let mut part = deck.clone();
            if let Some(slides) = part["slides"].as_array_mut() {
                slides.retain(|slide| !pending.iter().any(|waiting| *waiting == id(slide)));
            }
            let session = tools.open(&saved)?;
            let before = report.calls;
            let called = |made: usize| {
                if let Some(progress) = options.progress {
                    progress(((before + made) as f64 / expected).min(0.99));
                }
            };
            let counting = CountingTools { inner: &*session, calls: Cell::new(0), called: &called };
            let attached: RefCell<HashMap<Drawing, String>> = RefCell::default();
            let media = |relative: &str, fill: Option<&str>| {
                let source = full_path(&root.join(relative));
                let drawing = (source.clone(), fill.map(str::to_string));
                if let Some(uri) = attached.borrow().get(&drawing) {
                    return Ok((uri.clone(), source));
                }
                let uri = session.attach(&attachment(&drawing))?;
                attached.borrow_mut().insert(drawing, uri.clone());
                Ok((uri, source))
            };
            let mut exporter = Exporter::new(&counting, Box::new(media), root);
            // Saved beside the scratch copy first, so a failed download leaves the last export and its manifest whole.
            let folder = scratch.0.join(format!("pass {}", index + 1));
            let next = folder.join(name);
            let written = match &held {
                None => exporter.translate(&part),
                Some(held) => exporter.update(&part, &held.slides, &held.design_gaps, &hashes),
            }
            .and_then(|()| fs::create_dir_all(&folder).map_err(at(&folder)))
            .and_then(|()| session.save(&next));
            if let Err(error) = written {
                let last = held.as_ref().filter(|_| index > 0).map(|held| (saved.as_path(), held));
                let partial = save_partial(&*session, &exporter, last, &design, &resume, &scratch);
                return Err(if partial { format!("{error} (partial export saved; re-run to resume)") } else { error });
            }
            saved = next;
            if index == 0 {
                report.reused = exporter.reused;
            }
            report.calls += counting.calls.get();
            report.billed.slides += exporter.billed.slides;
            report.billed.layouts += exporter.billed.layouts;
            report.billed.masters += exporter.billed.masters;
            report.gaps = exporter.gaps();
            workarounds.extend(&exporter.workarounds());
            let slides = items(&part["slides"])
                .iter()
                .filter_map(|slide| {
                    let gaps = exporter.slide_gaps.get(id(slide))?.clone();
                    Some(ExportedSlide { id: id(slide).to_string(), hash: hashes[id(slide)].clone(), gaps })
                })
                .collect();
            held = Some(Held { slides, design_gaps: exporter.design_gaps.clone() });
        }
        if let Some(held) = &held {
            ExportManifest::new(&design, &held.design_gaps, &held.slides).write(&saved)?;
        }
        report.edited = edited.then(|| free(&file, "edited in PowerPoint"));
        put(&saved, &file, report.edited.as_deref())?;
        let _ = fs::remove_file(&resume);
        let _ = fs::remove_file(ExportManifest::path_for(&resume));
        report.workarounds = workarounds.notes();
        report.elapsed = started.elapsed();
        Ok(report)
    }
}

fn refuse_unwritable(deck: &Value) -> Result<(), String> {
    let slides = items(&deck["slides"]);
    if slides.is_empty() {
        return Err("the presentation has no slides to export".to_string());
    }
    let broken: Vec<String> = slides
        .iter()
        .filter_map(|slide| Some(format!("slide {} failed to load: {}", id(slide), slide["error"].as_str()?)))
        .collect();
    if broken.is_empty() {
        return Ok(());
    }
    let them = if broken.len() == 1 { "it" } else { "them" };
    Err(format!("{}; fix {them} and export again", broken.join("; ")))
}

/// The slides to write, in deck order, split into passes that each attach at most `most` different pictures, as many as
/// the tools keep a deck. The first pass also attaches the theme's and layouts' pictures, unless `held`, the slides an
/// earlier export on the same design left, means it writes neither; slides held unchanged are left out. Refuses a slide
/// that alone attaches more.
fn passes(
    deck: &Value,
    held: Option<&[ExportedSlide]>,
    hashes: &HashMap<String, String>,
    root: &Path,
    most: Option<usize>,
) -> Result<Vec<Vec<String>>, String> {
    let most = most.unwrap_or(usize::MAX);
    let drawings = |node: &Value| -> HashSet<Drawing> {
        picture_properties(node).into_iter().map(|properties| drawing(properties, root, deck)).collect()
    };
    let mut attached = HashSet::new();
    if held.is_none() {
        let design = deck.as_object().into_iter().flatten().filter(|(key, _)| *key != "slides");
        attached.extend(design.flat_map(|(_, value)| drawings(value)));
    }
    let mut passes = Vec::new();
    let mut pass = Vec::new();
    for slide in items(&deck["slides"]) {
        let id = id(slide);
        let is_held = |earlier: &ExportedSlide| earlier.id == id && Some(&earlier.hash) == hashes.get(id);
        if held.is_some_and(|held| held.iter().any(is_held)) {
            continue;
        }
        let own = drawings(slide);
        if own.len() > most {
            return Err(format!(
                "slide {id} uses {} different pictures, and an export takes at most {most}",
                own.len()
            ));
        }
        let together = attached.union(&own).count();
        if together > most {
            if pass.is_empty() {
                return Err(format!(
                    "the theme and layouts with slide {id} use {together} different pictures, and an export takes at \
                     most {most}"
                ));
            }
            passes.push(std::mem::take(&mut pass));
            attached.clear();
        }
        pass.push(id.to_string());
        attached.extend(own);
    }
    passes.push(pass);
    Ok(passes)
}

/// Refuses before anything is billed when another program, such as PowerPoint on Windows, holds the deck open, as the
/// export couldn't replace it at the end.
fn check_writable(file: &Path) -> Result<(), String> {
    let mut options = File::options();
    options.read(true).write(true);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 0);
    let held = match options.open(file) {
        Ok(probe) => match probe.try_lock() {
            Err(fs::TryLockError::WouldBlock) => true,
            // A file system without locks can't tell.
            Ok(()) | Err(fs::TryLockError::Error(_)) => false,
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            return Err(format!("can't write {}: {error}", file.display()));
        }
        Err(_) => true,
    };
    if held {
        return Err(format!(
            "can't write {}, as another program, such as PowerPoint, has it open; close it and export again",
            file.display()
        ));
    }
    Ok(())
}

/// Moves a file over any other, across file systems too, where the target is replaced only once whole.
fn replace(from: &Path, to: &Path) -> io::Result<()> {
    match fs::rename(from, to) {
        Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {
            let beside = suffixed(to, ".tmp");
            let moved = fs::copy(from, &beside).and_then(|_| fs::rename(&beside, to));
            if moved.is_err() {
                let _ = fs::remove_file(&beside);
            }
            moved
        }
        moved => moved,
    }
}

/// Puts the saved deck and its manifest where the last export was, first moving a deck edited since to `aside`. A deck
/// that can't go there is kept beside it, as it has been billed.
fn put(saved: &Path, file: &Path, aside: Option<&Path>) -> Result<(), String> {
    let manifest = ExportManifest::path_for(file);
    let pending = suffixed(&manifest, ".tmp");
    fs::copy(ExportManifest::path_for(saved), &pending).map_err(at(&pending))?;
    let moved = aside.map_or(Ok(()), |aside| fs::rename(file, aside)).and_then(|()| replace(saved, file));
    if let Err(error) = moved {
        let kept = free(file, "exported");
        replace(saved, &kept).map_err(at(&kept))?;
        if fs::rename(&pending, ExportManifest::path_for(&kept)).is_err() {
            let _ = fs::remove_file(&pending);
        }
        return Err(format!("can't write {} ({error}); the exported deck is at {}", file.display(), kept.display()));
    }
    fs::rename(&pending, &manifest).map_err(|error| {
        // The old manifest beside the new deck would mark it as edited in PowerPoint.
        let _ = fs::remove_file(&manifest);
        let _ = fs::remove_file(&pending);
        at(&manifest)(error)
    })
}

/// Saves whatever slides finished before an error, so the next export resumes incrementally, or else `last`, the pass
/// before this one, answering whether either could be.
fn save_partial(
    session: &dyn ToolSession,
    exporter: &Exporter,
    last: Option<(&Path, &Held)>,
    design: &str,
    resume: &Path,
    scratch: &Scratch,
) -> bool {
    let staged = scratch.0.join("partial.pptx");
    let place = |design_gaps: &[String], slides: &[ExportedSlide]| {
        ExportManifest::new(design, design_gaps, slides).write(&staged).and_then(|()| put(&staged, resume, None))
    };
    if exporter.design_ready && exporter.deck_state.iter().any(|slide| !slide.hash.is_empty()) {
        let saved = session.save(&staged).and_then(|()| place(&exporter.design_gaps, &exporter.deck_state));
        if saved.is_ok() {
            return true;
        }
    }
    last.is_some_and(|(deck, held)| {
        fs::copy(deck, &staged).is_ok() && place(&held.design_gaps, &held.slides).is_ok()
    })
}

/// A name beside `file` no file has yet, labelled, and numbered past the first.
fn free(file: &Path, label: &str) -> PathBuf {
    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
    let extension = file.extension().map(|extension| format!(".{}", extension.to_string_lossy())).unwrap_or_default();
    (1..)
        .map(|number| if number == 1 { String::new() } else { format!(" {number}") })
        .map(|number| file.with_file_name(format!("{stem} ({label}{number}){extension}")))
        .find(|candidate| !candidate.exists())
        .expect("numbers never run out")
}

/// Whether the deck already holds every slide as it is, in order.
fn unchanged(deck: &Value, previous: &ExportManifest, hashes: &HashMap<String, String>) -> bool {
    let slides = items(&deck["slides"]);
    slides.len() == previous.slides.len()
        && slides
            .iter()
            .zip(&previous.slides)
            .all(|(slide, earlier)| id(slide) == earlier.id && hashes.get(&earlier.id) == Some(&earlier.hash))
}

/// Narrows `deck` to the slides `only` names and, when `file` is a deck an earlier export wrote, the others it holds,
/// returning those to keep as they were. Refuses a deck it would have to replace: one edited since, one on a design that
/// changed, or one Pintura didn't export.
fn narrow(
    deck: &mut Value,
    file: &Path,
    only: &SlideSelection,
    previous: Option<&ExportManifest>,
    edited: bool,
    design: &str,
) -> Result<HashSet<String>, String> {
    let named: HashSet<String> = only
        .pick(items(&deck["slides"]), |slide| slide["id"].as_str())
        .map_err(|error| error.to_string())?
        .into_iter()
        .map(|slide| id(slide).to_string())
        .collect();
    let mut kept = HashSet::new();
    if file.exists() {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        if edited {
            return Err(format!(
                "{name} was edited in PowerPoint since its export, which --slides would lose; export to a new file, or \
                 bring the edits in first, as --diff lists them"
            ));
        }
        let Some(previous) = previous else {
            return Err(format!(
                "Pintura didn't export {name}, so --slides would replace it; export to a new file"
            ));
        };
        if previous.design != design {
            return Err(format!(
                "the theme or layouts changed since {name}'s export, so its other slides can't stay as they were; \
                 export every slide, or to a new file"
            ));
        }
        kept.extend(previous.slides.iter().map(|slide| slide.id.clone()).filter(|id| !named.contains(id)));
    }
    if let Some(slides) = deck["slides"].as_array_mut() {
        slides.retain(|slide| named.contains(id(slide)) || kept.contains(id(slide)));
    }
    Ok(kept)
}
