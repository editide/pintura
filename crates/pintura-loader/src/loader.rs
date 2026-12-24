use indexmap::IndexMap;
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::env;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use pintura_model::colors::Color;
use pintura_model::files::{
    DiskFiles, FileSystem, GitTree, Revisions, full_path, full_path_from, real_path,
    relative_path, within,
};
use pintura_model::markup::{Markup, MarkupContext};
use pintura_model::model::{
    Area, BUILT_IN_FIELDS, Book, BookValue, Chart, Element, Field, Frame, Layout, NumberFormat,
    Pick, Placeholder, Presentation, Rejection, Section, Slide, Stacked, StyleSheet, Table,
    TextProperties, Theme, is_slide_stem, is_svg, repository,
};
use pintura_model::pictures;
use pintura_model::reference::Reference;
use pintura_model::svg_paint;
use pintura_model::yaml::{LoadError, Node, Origin, PlainNumber, SourceFile};

use crate::books::{BookLine, BookReader, LibretaReader, spell_reference};
use crate::comments_picks::{CommentFile, PickFile};

pub(crate) const UNRESOLVED: &str = "#REF!";

fn adjustment_keys(shape: &str) -> &'static [&'static str] {
    match shape {
        "rounded_rectangle" => &["corner"],
        "chevron" | "home_plate" | "arrow" => &["point"],
        "parallelogram" | "trapezoid" => &["slant"],
        _ => &[],
    }
}

const KINDS: [&str; 7] = [
    "shape", "line", "arc", "picture", "chart", "table", "text",
];

pub fn load_presentation(
    root: &Path,
    display_base: Option<&Path>,
    books: Option<&dyn BookReader>,
    files: Option<Arc<dyn FileSystem>>,
) -> Result<Presentation, LoadError> {
    PresentationLoader::load(root, display_base, books, files)
}

pub fn load_at_revision(
    root: &Path,
    revision: &str,
    display_base: Option<&Path>,
    books: Option<&dyn BookReader>,
) -> Result<Presentation, LoadError> {
    let full_root = full_path(root);
    let display = full_root.to_string_lossy().into_owned();
    let info = Revisions::try_locate(&full_root).ok_or_else(|| {
        LoadError::new(
            format!("{} is not in a git repository", full_root.display()),
            Origin::new(&display, 1, 1),
            "presentations",
        )
    })?;
    let commit = Revisions::commit(&full_root, revision).map_err(|err| {
        LoadError::new(
            err.to_string(),
            Origin::new(&display, 1, 1),
            "presentations",
        )
    })?;
    let tree = Arc::new(
        GitTree::open(Path::new(&info.spelled), &commit).map_err(|err| {
            LoadError::new(
                err.to_string(),
                Origin::new(&display, 1, 1),
                "presentations",
            )
        })?,
    );
    let base_reader = books.unwrap_or_else(|| LibretaReader::shared());
    let at_opt = base_reader.at_tree(&tree);
    let at_reader = at_opt.as_deref().unwrap_or(base_reader);
    let files: Arc<dyn FileSystem> = tree.clone();
    PresentationLoader::load(&full_root, display_base, Some(at_reader), Some(files))
}

/// Reads a presentation folder and its theme into the model, rejecting unknown keys and unknown names with
/// the file, line, and docs topic. A slide that fails keeps its error and the rest of the presentation loads.
pub struct PresentationLoader<'a> {
    pub(crate) root: PathBuf,
    pub(crate) display_base: PathBuf,
    pub(crate) reader: &'a dyn BookReader,
    pub(crate) files: Arc<dyn FileSystem>,
    pub(crate) theme_root: Option<PathBuf>,
    pub(crate) fields: IndexMap<String, Field>,
    pub(crate) books: IndexMap<String, Book>,
    pub(crate) book_lines: Arc<HashMap<String, Result<IndexMap<String, BookLine>, String>>>,
    pub(crate) references: Arc<Mutex<IndexMap<String, BookValue>>>,
    pub(crate) named_colors: IndexMap<String, Color>,
    pub(crate) styles: StyleSheet,
    pub(crate) charts: IndexMap<String, Chart>,
    pub(crate) tables: IndexMap<String, Table>,
    pub(crate) resolved: Option<Vec<Pick>>,
}

impl<'a> PresentationLoader<'a> {
    pub fn load(
        root: &Path,
        display_base: Option<&Path>,
        books: Option<&dyn BookReader>,
        files: Option<Arc<dyn FileSystem>>,
    ) -> Result<Presentation, LoadError> {
        let base_owned = match display_base {
            Some(b) => b.to_path_buf(),
            None => env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
        };
        let base_reader = books.unwrap_or_else(|| LibretaReader::shared());
        let session_opt = base_reader.open_session();
        let reader = session_opt.as_deref().unwrap_or(base_reader);
        let loader = PresentationLoader {
            root: full_path(root),
            display_base: full_path(&base_owned),
            reader,
            files: files.unwrap_or_else(|| Arc::new(DiskFiles)),
            theme_root: None,
            fields: IndexMap::new(),
            books: IndexMap::new(),
            book_lines: Arc::new(HashMap::new()),
            references: Arc::new(Mutex::new(IndexMap::new())),
            named_colors: IndexMap::new(),
            styles: StyleSheet::default(),
            charts: IndexMap::new(),
            tables: IndexMap::new(),
            resolved: None,
        };
        loader.load_presentation()
    }

    pub(crate) fn outside_tree(&self, path: &Path) -> bool {
        let Some(tree) = self.files.git_tree() else {
            return false;
        };
        let rel = relative_path(Path::new(&tree.top), path);
        rel.split('/').next() == Some("..")
    }

    pub(crate) fn file(&self, path: &Path) -> SourceFile {
        SourceFile::for_path(
            full_path(path),
            &self.display_base,
            Some(Arc::clone(&self.files)),
        )
    }

    fn load_presentation(mut self) -> Result<Presentation, LoadError> {
        let doc = self
            .file(&self.root.join("presentation.yaml"))
            .load("presentations")?;
        let mut map = doc.as_map()?;
        let mut origins = IndexMap::new();

        let name = match map.take("name") {
            Some(n) => n.as_string()?,
            None => String::new(),
        };
        let theme_node = map.require("theme")?;
        origins.insert("theme".to_string(), theme_node.origin());
        let mut size = vec![960.0, 540.0];
        if let Some(size_node) = map.take("size") {
            size = size_node.as_numbers(2, "[width, height] in points")?;
            if size.iter().any(|&length| length <= 0.0) {
                return Err(size_node.error(
                    "size must be [width, height] in points, both more than 0",
                    None,
                ));
            }
            origins.insert("size".to_string(), size_node.origin());
        }
        if let Some(fields_node) = map.take("fields") {
            for (key, value) in fields_node.as_map()?.entries() {
                if BUILT_IN_FIELDS.contains(&key.as_str()) {
                    return Err(value.error(
                        format!("{key} is a built-in field and can't be defined"),
                        None,
                    ));
                }
                self.fields.insert(
                    key,
                    Field {
                        value: value.as_string()?,
                        origin: value.origin(),
                    },
                );
            }
        }
        if let Some(books_node) = map.take("books") {
            self.read_books(&books_node)?;
            self.ask_books();
        }
        let slides_node = map.require("slides")?;
        map.done()?;

        let theme_rel = theme_node.as_string()?;
        let theme_root = full_path_from(Path::new(&theme_rel), &self.root);
        if self.outside_tree(&theme_root) {
            return Err(theme_node.error(
                format!(
                    "the theme at {theme_rel} is outside the repository, so it can't be read at a revision"
                ),
                Some("themes"),
            ));
        }
        if !self.files.exists(&theme_root.join("theme.yaml")) {
            return Err(theme_node.error(
                format!("no theme.yaml in {theme_rel}"),
                Some("themes"),
            ));
        }
        self.theme_root = Some(theme_root.clone());
        let theme = self.load_theme(&theme_root)?;

        let picks = PickFile::load(&self.root, &self.display_base, Some(Arc::clone(&self.files)))?;
        let mut offered: HashMap<String, String> = HashMap::new();
        for pick in &picks {
            for variant in &pick.variants {
                if let Some(existing) = offered.get(&variant.slide) {
                    return Err(LoadError::new(
                        format!(
                            "slide {} is offered in picks {existing} and {}",
                            variant.slide, pick.id
                        ),
                        pick.origin.clone(),
                        "picks",
                    ));
                }
                offered.insert(variant.slide.clone(), pick.id.clone());
            }
        }

        let mut sections: Vec<Section> = vec![Section::default()];
        let mut slides: Vec<Slide> = Vec::new();
        let mut variants: Vec<Slide> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        let mut placed: HashSet<String> = HashSet::new();

        for entry in slides_node.as_list()? {
            if entry.is_map() && entry.as_map()?.has("pick") {
                let mut pick_map = entry.as_map()?;
                let pick_node = pick_map.require("pick")?;
                pick_map.done()?;
                let id = pick_node.as_string()?;
                let pick = picks
                    .iter()
                    .find(|c| c.id == id)
                    .ok_or_else(|| {
                        pick_node.error(
                            format!("no open pick {id} in {}", PickFile::NAME),
                            Some("picks"),
                        )
                    })?
                    .clone();
                if !placed.insert(id.clone()) {
                    return Err(pick_node.error(format!("pick {id} is listed twice"), Some("picks")));
                }
                let number = (slides.len() + 1) as i32;
                let section_name = sections.last().and_then(|s| s.name.clone());
                for (idx, variant) in pick.variants.iter().enumerate() {
                    if !seen.insert(variant.slide.clone()) {
                        return Err(pick_node.error(
                            format!(
                                "slide {} is both in slides and offered in pick {id}",
                                variant.slide
                            ),
                            Some("picks"),
                        ));
                    }
                    let slide = self.load_slide(
                        &theme,
                        &variant.slide,
                        number,
                        section_name.as_deref(),
                        &entry,
                        Some(id.as_str()),
                    );
                    if idx == 0 {
                        slides.push(slide);
                    } else {
                        variants.push(slide);
                    }
                }
                sections
                    .last_mut()
                    .unwrap()
                    .slides
                    .push(pick.variants[0].slide.clone());
                continue;
            }
            if entry.is_map() {
                let mut section_map = entry.as_map()?;
                let section_node = section_map.require("section")?;
                section_map.done()?;
                sections.push(Section {
                    name: Some(section_node.as_string()?),
                    origin: Some(section_node.origin()),
                    slides: Vec::new(),
                });
                continue;
            }
            let stem = entry.as_string()?;
            if stem.ends_with(".yaml") || !is_slide_stem(&stem) {
                let normalized = stem.replace('\\', "/");
                let last = normalized.split('/').next_back().unwrap_or("");
                let written = Path::new(last)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("");
                return Err(
                    entry.error(format!("list slides by file stem: write {written}"), None)
                );
            }
            if let Some(offering) = offered.get(&stem) {
                return Err(entry.error(
                    format!("slide {stem} is both in slides and offered in pick {offering}"),
                    Some("picks"),
                ));
            }
            if !seen.insert(stem.clone()) {
                return Err(entry.error(format!("slide {stem} is listed twice"), None));
            }
            sections.last_mut().unwrap().slides.push(stem.clone());
            let section_name = sections.last().and_then(|s| s.name.clone());
            let number = (slides.len() + 1) as i32;
            let slide = self.load_slide(&theme, &stem, number, section_name.as_deref(), &entry, None);
            slides.push(slide);
        }
        if sections[0].slides.is_empty() {
            sections.remove(0);
        }

        let comments =
            CommentFile::load(&self.root, &self.display_base, Some(Arc::clone(&self.files)))?;
        let resolved_picks = match self.resolved {
            Some(r) => r,
            None => PickFile::load_resolved(
                &self.root,
                &self.root,
                Some(Arc::clone(&self.files)),
            )
            .unwrap_or_default(),
        };
        let references = std::mem::take(&mut *self.references.lock().unwrap());

        Ok(Presentation {
            name,
            size,
            fields: self.fields,
            books: self.books,
            references,
            theme,
            sections,
            slides,
            charts: self.charts,
            tables: self.tables,
            comments,
            picks,
            resolved_picks,
            variants,
            root: self.root.to_string_lossy().into_owned(),
            files: self.files,
            origin: doc.origin(),
            origins,
        })
    }

    pub(crate) fn markup(&self) -> MarkupContext {
        let style_names: HashSet<String> = self.styles.styles.keys().cloned().collect();
        let named_colors: HashSet<String> = self.named_colors.keys().cloned().collect();
        let levels = self.styles.levels.len();

        let fields: HashSet<String> = self.fields.keys().cloned().collect();
        let books = self.books.clone();
        let formats = self.styles.formats.clone();
        let is_git = self.files.git_tree().is_some();
        let book_lines = Arc::clone(&self.book_lines);
        let references = Arc::clone(&self.references);

        MarkupContext {
            is_style: Box::new(move |name| style_names.contains(name)),
            field_problem: Box::new(move |name| {
                if Reference::looks(name) {
                    let r = Reference::parse(name)?;
                    let problem = resolve_reference(
                        &r,
                        &books,
                        &formats,
                        &book_lines,
                        &references,
                    );
                    if problem.is_none() || !is_git {
                        return problem;
                    }
                    let origin = books
                        .get(&r.book)
                        .map(|b| b.origin.at(r.to_string()))
                        .unwrap_or_else(|| Origin::new("", 0, 0));
                    references.lock().unwrap().insert(
                        r.to_string(),
                        BookValue {
                            text: UNRESOLVED.to_string(),
                            book: r.book,
                            line: r.line,
                            column: r.column,
                            origin,
                        },
                    );
                    None
                } else if BUILT_IN_FIELDS.contains(&name) || fields.contains(name) {
                    None
                } else {
                    Some(format!(
                        "unknown field {name}; define it in presentation.yaml fields"
                    ))
                }
            }),
            is_named_color: Box::new(move |name| named_colors.contains(name)),
            levels,
        }
    }

    pub(crate) fn read_color(&self, node: &Node, allow_none: bool) -> Result<Color, LoadError> {
        let text = node.as_string()?;
        let color = Color::parse(
            &text,
            |n| self.named_colors.contains_key(n),
            |problem| node.error(format!("{}: {problem}", node.name()), Some("colors")),
        )?;
        if color.is_none() && !allow_none {
            return Err(node.error(format!("{} can't be none", node.name()), Some("colors")));
        }
        Ok(color)
    }

    fn read_books(&mut self, node: &Node) -> Result<(), LoadError> {
        static BOOK_ID_RE: OnceLock<Regex> = OnceLock::new();
        let book_id_re = BOOK_ID_RE
            .get_or_init(|| Regex::new(r"^[A-Za-z][A-Za-z0-9_-]*$").expect("valid regex"));

        for entry in node.with_topic("books").as_list()? {
            let mut map = entry.as_map()?;
            let id_node = map.require("id")?;
            let id = id_node.as_string()?;
            if !book_id_re.is_match(&id) {
                return Err(id_node.error(
                    format!("{id} isn't a book id; use letters, digits, _, and -, starting with a letter"),
                    None,
                ));
            }
            if self.books.contains_key(&id) {
                return Err(id_node.error(format!("book {id} is listed twice"), None));
            }
            let path_node = map.require("path")?;
            map.done()?;
            let path = path_node.as_string()?;
            let book_root = full_path_from(Path::new(&path), &self.root);
            if self.outside_tree(&book_root) {
                return Err(path_node.error(
                    format!("the book at {path} is outside the repository, so it can't be read at a revision"),
                    None,
                ));
            }
            if !self.files.exists(&book_root.join("book.yaml")) {
                return Err(path_node.error(
                    format!("no book.yaml in {path}; paths are relative to presentation.yaml"),
                    None,
                ));
            }
            self.books.insert(
                id.clone(),
                Book {
                    id,
                    path,
                    root: book_root.to_string_lossy().into_owned(),
                    origin: entry.origin(),
                },
            );
        }
        Ok(())
    }

    pub(crate) fn find_book(&self, id: &str) -> Option<&Book> {
        self.books.get(id)
    }

    /// Asks Libreta for each book's lines and every view a table names at once.
    fn ask_books(&mut self) {
        static VIEW_RE: OnceLock<Regex> = OnceLock::new();
        let view_re = VIEW_RE.get_or_init(|| {
            Regex::new(r#"(?m)^\s*view:\s*["']?(?P<book>[A-Za-z][A-Za-z0-9_-]*)::(?P<view>[^"'\s#]+)"#)
                .expect("valid regex")
        });

        let tables_dir = self.root.join("tables");
        let mut questions: Vec<(Book, Option<String>)> = self
            .books
            .values()
            .map(|b| (b.clone(), None))
            .collect();
        let mut seen_views: HashSet<(String, String)> = HashSet::new();

        for file_path in self.files.files(&tables_dir, "*.yaml") {
            let text = self
                .file(Path::new(&file_path))
                .read_text("tables")
                .unwrap_or_default();
            for caps in view_re.captures_iter(&text) {
                let book_id = &caps["book"];
                let view_id = &caps["view"];
                if let Some(book) = self.books.get(book_id) {
                    if seen_views.insert((book_id.to_string(), view_id.to_string())) {
                        questions.push((book.clone(), Some(view_id.to_string())));
                    }
                }
            }
        }

        if questions.is_empty() {
            return;
        }

        let lines_results: Mutex<HashMap<String, Result<IndexMap<String, BookLine>, String>>> =
            Mutex::new(HashMap::new());
        let next = AtomicUsize::new(0);
        let workers = questions.len().min(
            std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(4)
                .max(2),
        );

        std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| {
                    loop {
                        let idx = next.fetch_add(1, Ordering::Relaxed);
                        if idx >= questions.len() {
                            break;
                        }
                        let (ref book, ref view_opt) = questions[idx];
                        match view_opt {
                            Some(view) => {
                                let _ = self.reader.view(&book.root, view);
                            }
                            None => {
                                let res = self.reader.lines(&book.root).map_err(|err| {
                                    format!("book {} can't be read: {err}", book.id)
                                });
                                lines_results.lock().unwrap().insert(book.id.clone(), res);
                            }
                        }
                    }
                });
            }
        });

        self.book_lines = Arc::new(lines_results.into_inner().unwrap());
    }

    pub(crate) fn unknown_book(&self, id: &str) -> String {
        if self.books.is_empty() {
            format!("unknown book {id}; include it under books in presentation.yaml")
        } else {
            let names: Vec<&str> = self.books.keys().map(String::as_str).collect();
            format!(
                "unknown book {id}; the presentation's books are {}",
                Self::and_list(&names)
            )
        }
    }

    pub(crate) fn book_lines(&self, book: &Book) -> Result<IndexMap<String, BookLine>, String> {
        if let Some(cached) = self.book_lines.get(&book.id) {
            return cached.clone();
        }
        self.reader
            .lines(&book.root)
            .map_err(|err| format!("book {} can't be read: {err}", book.id))
    }

    pub(crate) fn no_column(line: &BookLine, column: &str) -> String {
        if line.columns.is_empty() {
            format!(
                "{} has no column {column}, nor any other; a folder of formulas alone names its columns in its view.yaml, as columns: [Value] does",
                line.name
            )
        } else {
            let cols: Vec<&str> = line.columns.iter().map(String::as_str).collect();
            format!(
                "{} has no column {column}; its columns are {}",
                line.name,
                Self::and_list(&cols)
            )
        }
    }

    pub(crate) fn and_list(names: &[&str]) -> String {
        match names.len() {
            0 => String::new(),
            1 => names[0].to_string(),
            _ => format!(
                "{} and {}",
                names[..names.len() - 1].join(", "),
                names[names.len() - 1]
            ),
        }
    }

    pub(crate) fn load_layout(
        &mut self,
        path: &Path,
        theme_areas: &IndexMap<String, Area>,
        theme_title: Option<&Placeholder>,
        theme_placeholders: &IndexMap<String, Placeholder>,
    ) -> Result<Layout, LoadError> {
        let doc = self.file(path).load("layouts")?;
        let mut map = doc.as_map()?;
        let mut origins = IndexMap::new();
        let id = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        let name = map.require("name")?.as_string()?;

        let mut background: Option<Color> = None;
        if let Some(bg_node) = map.take("background") {
            background = Some(self.read_color(&bg_node, false)?);
            origins.insert("background".to_string(), bg_node.origin());
        }

        let (areas, own_areas) = Self::read_areas(map.take("areas").as_ref(), theme_areas)?;
        let mut title: Option<Placeholder> = None;
        let mut title_removed = false;
        if let Some(title_node) = map.take("title") {
            origins.insert("title".to_string(), title_node.origin());
            if title_node.is_none() {
                title_removed = true;
            } else {
                let ph = self.read_placeholder(&title_node, &areas, false)?;
                if theme_title.is_none() {
                    Self::require_frame(&ph, &title_node)?;
                }
                title = Some(ph);
            }
        }
        let placeholders = self.read_placeholders(
            map.take("placeholders").as_ref(),
            &areas,
            Some(theme_placeholders),
        )?;
        let elements = self.read_elements(
            map.take("elements").as_ref(),
            &areas,
            path,
            "layout",
            None,
        )?;
        map.done()?;

        Ok(Layout {
            id,
            name,
            background,
            title,
            title_removed,
            placeholders,
            areas: own_areas,
            elements,
            origins,
        })
    }

    pub(crate) fn read_areas(
        node: Option<&Node>,
        inherited: &IndexMap<String, Area>,
    ) -> Result<(IndexMap<String, Area>, IndexMap<String, Area>), LoadError> {
        let mut combined = inherited.clone();
        let mut own = IndexMap::new();
        let Some(node) = node else {
            return Ok((combined, own));
        };
        for (key, value) in node.as_map()?.entries() {
            let area = Area {
                rect: Self::rect(&value)?,
                origin: value.origin(),
            };
            combined.insert(key.clone(), area.clone());
            own.insert(key, area);
        }
        Ok((combined, own))
    }

    fn rect(node: &Node) -> Result<Vec<f64>, LoadError> {
        let rect = node.as_numbers(4, "[x, y, w, h] in points")?;
        if rect[2] < 0.0 || rect[3] < 0.0 {
            return Err(node.error(
                format!("{} has a negative width or height", node.name()),
                None,
            ));
        }
        Ok(rect)
    }

    fn read_frame(node: &Node, areas: &IndexMap<String, Area>) -> Result<Frame, LoadError> {
        if node.is_scalar() {
            let area = node.as_string()?;
            let found = areas.get(&area).ok_or_else(|| {
                if areas.is_empty() {
                    node.error(format!("unknown area {area}; this theme has none"), None)
                } else {
                    let keys: Vec<&str> = areas.keys().map(String::as_str).collect();
                    node.error(
                        format!("unknown area {area}; areas here are {}", keys.join(", ")),
                        None,
                    )
                }
            })?;
            return Ok(Frame {
                rect: found.rect.clone(),
                area: Some(area),
            });
        }
        Ok(Frame {
            rect: Self::rect(node)?,
            area: None,
        })
    }

    pub(crate) fn read_placeholders(
        &self,
        node: Option<&Node>,
        areas: &IndexMap<String, Area>,
        inherited: Option<&IndexMap<String, Placeholder>>,
    ) -> Result<IndexMap<String, Placeholder>, LoadError> {
        let mut placeholders = IndexMap::new();
        let Some(node) = node else {
            return Ok(placeholders);
        };
        for (key, value) in node.as_map()?.entries() {
            if key == "title" {
                return Err(value.error(
                    "the title has its own key: write title: rather than a title placeholder",
                    None,
                ));
            }
            let ph = self.read_placeholder(&value, areas, false)?;
            if inherited
                .map(|m| !m.contains_key(&key))
                .unwrap_or(true)
            {
                Self::require_frame(&ph, &value)?;
            }
            placeholders.insert(key, ph);
        }
        Ok(placeholders)
    }

    pub(crate) fn require_frame(placeholder: &Placeholder, node: &Node) -> Result<(), LoadError> {
        if placeholder.frame.is_none() {
            return Err(node.error(format!("{} needs a frame", node.name()), None));
        }
        Ok(())
    }

    pub(crate) fn read_placeholder(
        &self,
        node: &Node,
        areas: &IndexMap<String, Area>,
        text: bool,
    ) -> Result<Placeholder, LoadError> {
        if text && node.is_scalar() {
            let context = self.markup();
            let runs = Markup::parse_plain(node, &*context.field_problem)?;
            return Ok(Placeholder {
                text: Some(runs),
                origin: node.origin(),
                ..Default::default()
            });
        }
        let mut map = node.as_map()?;
        let mut origins = IndexMap::new();
        let mut runs = None;
        if text {
            if let Some(text_node) = map.take("text") {
                let context = self.markup();
                runs = Some(Markup::parse_plain(&text_node, &*context.field_problem)?);
                origins.insert("text".to_string(), text_node.origin());
            }
        }
        let mut frame = None;
        if let Some(frame_node) = map.take("frame") {
            frame = Some(Self::read_frame(&frame_node, areas)?);
            origins.insert("frame".to_string(), frame_node.origin());
        }
        let mut style = None;
        if let Some(style_node) = map.take("style") {
            style = Some(self.read_style_name(&style_node)?);
            origins.insert("style".to_string(), style_node.origin());
        }
        let mut properties = TextProperties::default();
        self.read_text_properties(&mut map, &mut properties, &TextProperties::ALL)?;
        if !text && map.has("text") {
            let text_node = map.take("text").unwrap();
            return Err(text_node.error(
                "a layout's placeholder has no text; each slide writes its own",
                None,
            ));
        }
        map.done()?;
        Ok(Placeholder {
            frame,
            style,
            properties,
            text: runs,
            origin: node.origin(),
            origins,
        })
    }

    fn read_style_name(&self, node: &Node) -> Result<String, LoadError> {
        let style = node.as_string()?;
        if self.styles.styles.contains_key(&style) {
            Ok(style)
        } else {
            Err(node.error(format!("unknown style {style}"), Some("styles")))
        }
    }

    fn load_slide(
        &mut self,
        theme: &Theme,
        stem: &str,
        number: i32,
        section: Option<&str>,
        entry: &Node,
        pick: Option<&str>,
    ) -> Slide {
        let path = self.root.join("slides").join(format!("{stem}.yaml"));
        let display = self.file(&path).display;
        let origin = Origin::new(&display, 1, 1);
        let result = (|| -> Result<Slide, LoadError> {
            if !self.files.exists(&path) {
                return Err(entry.error(format!("no slide file slides/{stem}.yaml"), None));
            }
            let doc = self.file(&path).load("slides")?;
            self.read_slide(theme, &doc, stem, number, section, pick)
        })();
        match result {
            Ok(slide) => slide,
            Err(err) => Slide {
                id: stem.to_string(),
                number,
                section: section.map(str::to_string),
                pick: pick.map(str::to_string),
                error: Some(err),
                origin,
                ..Default::default()
            },
        }
    }

    fn read_slide(
        &mut self,
        theme: &Theme,
        document: &Node,
        stem: &str,
        number: i32,
        section: Option<&str>,
        pick: Option<&str>,
    ) -> Result<Slide, LoadError> {
        let mut map = document.as_map()?;
        let layout_node = map.require("layout")?;
        let layout_id = layout_node.as_string()?;
        let layout = theme.layouts.get(&layout_id).ok_or_else(|| {
            let names: Vec<&str> = theme.layouts.keys().map(String::as_str).collect();
            layout_node.error(
                format!(
                    "unknown layout {layout_id}; the theme's layouts are {}",
                    names.join(", ")
                ),
                Some("layouts"),
            )
        })?;
        let areas: IndexMap<String, Area> = theme
            .areas_of(layout)
            .into_iter()
            .map(|(name, area, _)| (name.to_string(), area.clone()))
            .collect();

        let mut background = None;
        let mut background_origin = None;
        if let Some(bg_node) = map.take("background") {
            background = Some(self.read_color(&bg_node, false)?);
            background_origin = Some(bg_node.origin());
        }

        let mut title = None;
        if let Some(title_node) = map.take("title") {
            if !theme.has_title(layout) {
                return Err(title_node.error(
                    format!("layout {layout_id} has no title"),
                    Some("layouts"),
                ));
            }
            title = Some(self.read_placeholder(&title_node, &areas, true)?);
        }

        let available_vec: Vec<&str> = theme.placeholder_names(layout);
        let available: HashSet<&str> = available_vec.iter().copied().collect();
        let mut placeholders = IndexMap::new();
        if let Some(placeholders_node) = map.take("placeholders") {
            for (key, value) in placeholders_node.as_map()?.entries() {
                if !available.contains(key.as_str()) {
                    return Err(value.error(
                        if available.is_empty() {
                            format!("unknown placeholder {key}; layout {layout_id} has none")
                        } else {
                            format!(
                                "unknown placeholder {key}; layout {layout_id} has {}",
                                available_vec.join(", ")
                            )
                        },
                        Some("layouts"),
                    ));
                }
                placeholders.insert(key, self.read_placeholder(&value, &areas, true)?);
            }
        }

        let mut named: Vec<(Node, usize)> = Vec::new();
        let doc_path = Path::new(&document.file.full_path);
        let elements = self.read_elements(
            map.take("elements").as_ref(),
            &areas,
            doc_path,
            "slide",
            Some(&mut named),
        )?;
        let mut written: Vec<String> = placeholders.keys().cloned().collect();
        if title.is_some() {
            written.insert(0, "title".to_string());
        }
        let mut stacked: Vec<Stacked> = Vec::new();
        for (entry, over) in named {
            let id = entry.as_string()?;
            if !written.contains(&id) {
                return Err(entry.error(
                    if written.is_empty() {
                        format!("{id} isn't the title or a placeholder, and this slide writes neither")
                    } else {
                        format!(
                            "{id} isn't the title or a placeholder this slide writes: {}",
                            written.join(", ")
                        )
                    },
                    Some("slides"),
                ));
            }
            if stacked.iter().any(|other| other.id == id) {
                return Err(entry.error(format!("{id} is placed twice"), Some("slides")));
            }
            stacked.push(Stacked { id, over });
        }
        let hide_node = map.take("hide");
        let rejected = match map.take("rejected") {
            Some(rejected_node) => Some(self.read_rejection(&rejected_node)?),
            None => None,
        };
        map.done()?;

        let mut hide = Vec::new();
        if let Some(hn) = hide_node {
            let drawn: Vec<&str> = layout.elements.iter().map(|e| e.id.as_str()).collect();
            for id_node in hn.as_list()? {
                let id = id_node.as_string()?;
                if !drawn.contains(&id.as_str()) {
                    return Err(id_node.error(
                        if drawn.is_empty() {
                            format!("unknown element {id}; layout {layout_id} draws no elements")
                        } else {
                            format!(
                                "unknown element {id}; layout {layout_id} draws {}",
                                drawn.join(", ")
                            )
                        },
                        None,
                    ));
                }
                hide.push(id);
            }
        }

        let mut owned: HashMap<String, String> = HashMap::new();
        for element in &layout.elements {
            owned.insert(element.id.clone(), format!("layout {layout_id}"));
        }
        if theme.has_title(layout) {
            owned.insert("title".to_string(), "the title".to_string());
        }
        for placeholder in &available_vec {
            owned.insert(
                (*placeholder).to_string(),
                format!("placeholder {placeholder}"),
            );
        }
        for element in &elements {
            if let Some(owner) = owned.get(&element.id) {
                return Err(LoadError::new(
                    format!("duplicate id {}, already used by {owner}", element.id),
                    element.origin.clone(),
                    "slides",
                ));
            }
        }

        Ok(Slide {
            id: stem.to_string(),
            number,
            section: section.map(str::to_string),
            layout: layout_id,
            background,
            background_origin,
            title,
            placeholders,
            elements,
            stacked,
            hide,
            pick: pick.map(str::to_string),
            rejected,
            error: None,
            origin: document.origin(),
        })
    }

    fn read_rejection(&mut self, node: &Node) -> Result<Rejection, LoadError> {
        let id = node.as_string()?;
        if self.resolved.is_none() {
            self.resolved = Some(PickFile::load_resolved(
                &self.root,
                &self.display_base,
                Some(Arc::clone(&self.files)),
            )?);
        }
        let pick = self
            .resolved
            .as_ref()
            .unwrap()
            .iter()
            .rev()
            .find(|each| each.id == id)
            .ok_or_else(|| {
                node.error(
                    format!(
                        "rejected names no pick resolved with {} in {}",
                        PickFile::NONE,
                        PickFile::RESOLVED_NAME
                    ),
                    Some("picks"),
                )
            })?;
        let res = pick.resolved.as_ref().unwrap();
        if res.chosen == PickFile::NONE {
            Ok(Rejection {
                pick: id,
                why: res.why.clone(),
            })
        } else {
            Err(node.error(
                format!(
                    "rejected names pick {id}, which kept {} rather than {}",
                    res.chosen,
                    PickFile::NONE
                ),
                Some("picks"),
            ))
        }
    }

    fn read_elements(
        &mut self,
        node: Option<&Node>,
        areas: &IndexMap<String, Area>,
        file: &Path,
        owner: &str,
        mut named: Option<&mut Vec<(Node, usize)>>,
    ) -> Result<Vec<Element>, LoadError> {
        let mut elements = Vec::new();
        let Some(node) = node else {
            return Ok(elements);
        };
        let mut ids: HashSet<String> = HashSet::new();
        let folder = file.parent().unwrap_or(Path::new("."));
        for entry in node.as_list()? {
            if let Some(named_list) = named.as_deref_mut() {
                if entry.is_scalar() {
                    named_list.push((entry, elements.len()));
                    continue;
                }
            }
            let element = self.read_element(&entry, areas, folder)?;
            if !ids.insert(element.id.clone()) {
                return Err(LoadError::new(
                    format!("duplicate id {} on the {owner}", element.id),
                    element.origin.clone(),
                    "slides",
                ));
            }
            elements.push(element);
        }
        Ok(elements)
    }

    fn read_element(
        &mut self,
        entry: &Node,
        areas: &IndexMap<String, Area>,
        folder: &Path,
    ) -> Result<Element, LoadError> {
        let mut probe = entry.with_topic("slides").as_map()?;
        let id_node = probe.require("id")?;
        let id = id_node.as_string()?;
        if id.is_empty() {
            return Err(id_node.error("id can't be empty", None));
        }
        let kind = KINDS
            .iter()
            .copied()
            .find(|&k| probe.has(k))
            .ok_or_else(|| {
                entry.error(
                    format!("element {id} needs one of text, shape, line, arc, picture, chart, or table"),
                    Some("slides"),
                )
            })?
            .to_string();
        let topic = match kind.as_str() {
            "shape" | "line" | "arc" | "picture" => "shapes",
            "chart" => "charts",
            "table" => "tables",
            _ => "slides",
        };
        let mut map = entry
            .with_path(format!("elements.{id}"))
            .with_topic(topic)
            .as_map()?;
        map.take("id");
        let mut origins = IndexMap::new();
        origins.insert("id".to_string(), id_node.origin());

        let frame = if kind == "line" {
            if map.has("frame") {
                return Err(map.take("frame").unwrap().error(
                    "a line has no frame: give it line: { from: [x, y], to: [x, y] }",
                    None,
                ));
            }
            None
        } else {
            let frame_node = map
                .take("frame")
                .ok_or_else(|| map.node().error(format!("element {id} needs a frame"), None))?;
            origins.insert("frame".to_string(), frame_node.origin());
            Some(Self::read_frame(&frame_node, areas)?)
        };

        let boxed = matches!(kind.as_str(), "text" | "shape" | "picture");
        let texted = matches!(kind.as_str(), "text" | "shape");

        let rotate = if boxed {
            match map.take("rotate") {
                Some(n) => {
                    origins.insert("rotate".to_string(), n.origin());
                    Some(n.as_number()?)
                }
                None => None,
            }
        } else {
            None
        };
        let flip = if boxed {
            match map.take("flip") {
                Some(n) => {
                    origins.insert("flip".to_string(), n.origin());
                    Some(n.as_choice(&["horizontal", "vertical"])?)
                }
                None => None,
            }
        } else {
            None
        };
        let opacity = if kind != "chart" && kind != "table" {
            match map.take("opacity") {
                Some(n) => {
                    origins.insert("opacity".to_string(), n.origin());
                    Some(Self::read_opacity(&n)?)
                }
                None => None,
            }
        } else {
            None
        };
        let decorative = if kind != "chart" && kind != "table" {
            match map.take("decorative") {
                Some(n) => {
                    origins.insert("decorative".to_string(), n.origin());
                    Some(n.as_boolean()?)
                }
                None => None,
            }
        } else {
            None
        };
        let style = if texted || kind == "picture" {
            match map.take("style") {
                Some(n) => {
                    origins.insert("style".to_string(), n.origin());
                    Some(self.read_style_name(&n)?)
                }
                None => None,
            }
        } else {
            None
        };
        let mut fill = if texted {
            match map.take("fill") {
                Some(n) => {
                    origins.insert("fill".to_string(), n.origin());
                    Some(self.read_color(&n, true)?)
                }
                None => None,
            }
        } else {
            None
        };
        let stroke = if kind != "chart" && kind != "table" {
            match map.take("stroke") {
                Some(n) => {
                    origins.insert("stroke".to_string(), n.origin());
                    Some(self.read_stroke(&n)?)
                }
                None => None,
            }
        } else {
            None
        };
        let shadow = if boxed {
            match map.take("shadow") {
                Some(n) => {
                    origins.insert("shadow".to_string(), n.origin());
                    Some(self.read_shadow(&n)?)
                }
                None => None,
            }
        } else {
            None
        };

        let mut properties = TextProperties::default();
        let mut text = None;
        if texted {
            self.read_text_properties(&mut map, &mut properties, &TextProperties::ALL)?;
            if let Some(text_node) = map.take("text") {
                origins.insert("text".to_string(), text_node.origin());
                let context = self.markup();
                text = Some(Markup::parse(&text_node.with_topic("text"), &context)?);
            }
        }

        let mut shape: Option<String> = None;
        let mut direction: Option<String> = None;
        let mut adjust: Option<IndexMap<String, f64>> = None;
        let mut tail: Option<Vec<f64>> = None;
        if kind == "shape" {
            let shape_node = map.take("shape").unwrap();
            origins.insert("shape".to_string(), shape_node.origin());
            let s = shape_node.as_string()?;
            if !Element::SHAPES.contains(&s.as_str()) {
                return Err(shape_node.error(
                    format!("unknown shape {s}; draw with the sixteen, or use a picture"),
                    None,
                ));
            }
            if let Some(dir_node) = map.take("direction") {
                origins.insert("direction".to_string(), dir_node.origin());
                if !Element::DIRECTIONAL_SHAPES.contains(&s.as_str()) {
                    return Err(dir_node.error(format!("a {s} has no direction"), None));
                }
                direction = Some(dir_node.as_choice(&["right", "left", "up", "down"])?);
            }
            if let Some(adj_node) = map.take("adjust") {
                origins.insert("adjust".to_string(), adj_node.origin());
                let allowed = adjustment_keys(&s);
                let mut adj_map = IndexMap::new();
                for (key, value) in adj_node.as_map()?.entries() {
                    if !allowed.contains(&key.as_str()) {
                        return Err(value.error(
                            if allowed.is_empty() {
                                format!("a {s} takes no adjustments")
                            } else {
                                format!("a {s} adjusts {}, not {key}", allowed.join(", "))
                            },
                            None,
                        ));
                    }
                    let length = value.as_number()?;
                    if length < 0.0 {
                        return Err(value.error(
                            "adjustments are lengths in points, 0 or more",
                            None,
                        ));
                    }
                    origins.insert(format!("adjust.{key}"), value.origin());
                    adj_map.insert(key, length);
                }
                adjust = Some(adj_map);
            }
            if let Some(tail_node) = map.take("tail") {
                origins.insert("tail".to_string(), tail_node.origin());
                if s != "callout" {
                    return Err(tail_node.error("only a callout has a tail", None));
                }
                tail = Some(tail_node.as_numbers(2, "[x, y], the point on the slide the tail reaches")?);
            } else if s == "callout" {
                return Err(map.node().error(
                    "a callout needs tail: [x, y], the point on the slide its tail reaches",
                    None,
                ));
            }
            shape = Some(s);
        }

        let mut from: Option<Vec<f64>> = None;
        let mut to: Option<Vec<f64>> = None;
        let mut start: Option<String> = None;
        let mut end: Option<String> = None;
        if kind == "line" {
            let line_node = map.take("line").unwrap();
            origins.insert("line".to_string(), line_node.origin());
            let mut line_map = line_node.as_map()?;
            let from_node = line_map.require("from")?;
            let to_node = line_map.require("to")?;
            from = Some(from_node.as_numbers(2, "[x, y] in points")?);
            to = Some(to_node.as_numbers(2, "[x, y] in points")?);
            origins.insert("from".to_string(), from_node.origin());
            origins.insert("to".to_string(), to_node.origin());
            line_map.done()?;
            if let Some(s) = map.take("start") {
                origins.insert("start".to_string(), s.origin());
                start = Some(s.as_choice(&Element::MARKERS)?);
            }
            if let Some(e) = map.take("end") {
                origins.insert("end".to_string(), e.origin());
                end = Some(e.as_choice(&Element::MARKERS)?);
            }
        }

        let mut arc: Option<Vec<f64>> = None;
        if kind == "arc" {
            let arc_node = map.take("arc").unwrap();
            origins.insert("arc".to_string(), arc_node.origin());
            let mut arc_map = arc_node.as_map()?;
            let mut read_angle = |key: &str| -> Result<f64, LoadError> {
                let n = arc_map.require(key)?;
                origins.insert(format!("arc.{key}"), n.origin());
                let angle = n.as_number()?;
                if !(0.0..360.0).contains(&angle) {
                    return Err(n.error(
                        "an arc's angles are degrees clockwise from the right, from 0 up to 360",
                        None,
                    ));
                }
                Ok(angle)
            };
            let a_from = read_angle("from")?;
            let a_to = read_angle("to")?;
            if a_from == a_to {
                return Err(arc_map
                    .node()
                    .error("an arc's from and to are different angles", None));
            }
            arc = Some(vec![a_from, a_to]);
            arc_map.done()?;
            if let Some(s) = map.take("start") {
                origins.insert("start".to_string(), s.origin());
                start = Some(s.as_choice(&Element::MARKERS)?);
            }
            if let Some(e) = map.take("end") {
                origins.insert("end".to_string(), e.origin());
                end = Some(e.as_choice(&Element::MARKERS)?);
            }
        }

        let mut picture: Option<String> = None;
        let mut picture_path: Option<String> = None;
        let mut fit: Option<String> = None;
        let mut crop: Option<Vec<f64>> = None;
        let mut alt: Option<String> = None;
        let mut link: Option<String> = None;
        if kind == "picture" {
            let pic_node = map.take("picture").unwrap();
            origins.insert("picture".to_string(), pic_node.origin());
            let pic = pic_node.as_string()?;
            let pic_full = full_path_from(Path::new(&pic), folder);
            if !self.files.exists(&pic_full) {
                return Err(pic_node.error(
                    format!("no picture at {pic}; paths are relative to the file naming them"),
                    None,
                ));
            }
            if pictures::content_type(&real_path(&pic_full)).is_none() {
                return Err(pic_node.error(
                    format!("{pic} isn't a picture; use a PNG, JPEG, GIF, SVG, or WebP file"),
                    None,
                ));
            }
            let shared = repository(&self.root)
                .or_else(|| self.root.parent().map(Path::to_path_buf))
                .unwrap_or_else(|| self.root.clone());
            let in_theme = self
                .theme_root
                .as_ref()
                .map(|tr| within(&pic_full, tr))
                .unwrap_or(false);
            if !within(&pic_full, &self.root) && !in_theme && !within(&pic_full, &shared) {
                return Err(pic_node.error(
                    format!(
                        "{pic} is outside the presentation's folder, its theme, and its repository; copy it into one of them"
                    ),
                    None,
                ));
            }
            let pic_full_str = pic_full.to_string_lossy().into_owned();
            if let Some(pic_fill) = map.take("fill") {
                origins.insert("fill".to_string(), pic_fill.origin());
                if !is_svg(&pic_full_str) {
                    return Err(pic_fill.error(
                        format!("fill recolors an SVG picture, and {pic} isn't one"),
                        None,
                    ));
                }
                fill = Some(self.read_color(&pic_fill, false)?);
                let svg_text = self.file(&pic_full).read_text("slides")?;
                if let Some(problem) = svg_paint::malformed(&svg_text) {
                    return Err(pic_fill.error(
                        format!("{pic} can't be recolored, since it isn't well-formed SVG: {problem}"),
                        None,
                    ));
                }
            }
            if let Some(fit_node) = map.take("fit") {
                origins.insert("fit".to_string(), fit_node.origin());
                fit = Some(fit_node.as_choice(&["contain", "cover", "stretch"])?);
            }
            if let Some(crop_node) = map.take("crop") {
                origins.insert("crop".to_string(), crop_node.origin());
                crop = Some(self.read_crop(&crop_node, &pic, &pic_full)?);
            }
            if let Some(alt_node) = map.take("alt") {
                origins.insert("alt".to_string(), alt_node.origin());
                alt = Some(alt_node.as_string()?);
            }
            if let Some(link_node) = map.take("link") {
                origins.insert("link".to_string(), link_node.origin());
                let raw = link_node.as_string()?;
                let trimmed = raw.trim().to_string();
                if !Markup::web_link(&trimmed) {
                    return Err(link_node.error(
                        format!("a link is http, https, or mailto, not {trimmed}"),
                        None,
                    ));
                }
                link = Some(trimmed);
            }
            picture = Some(pic);
            picture_path = Some(pic_full_str);
        }

        let mut chart: Option<String> = None;
        let mut table: Option<String> = None;
        if kind == "chart" || kind == "table" {
            let reference = map.take(&kind).unwrap();
            origins.insert(kind.clone(), reference.origin());
            let stem = reference.as_string()?;
            let folder_name = if kind == "chart" { "charts" } else { "tables" };
            if !is_slide_stem(&stem) {
                return Err(reference.error(
                    format!("name a {kind} by its file's stem in {folder_name}/, such as revenue"),
                    None,
                ));
            }
            if !self
                .files
                .exists(&self.root.join(folder_name).join(format!("{stem}.yaml")))
            {
                return Err(reference.error(
                    format!("no {kind} file {folder_name}/{stem}.yaml"),
                    None,
                ));
            }
            if kind == "chart" {
                chart = Some(stem.clone());
                self.load_chart(&stem)?;
            } else {
                table = Some(stem.clone());
                self.load_table(&stem)?;
            }
        }

        map.done()?;

        Ok(Element {
            id: id.clone(),
            kind,
            frame,
            rotate,
            flip,
            style,
            fill,
            stroke,
            shadow,
            opacity,
            decorative,
            properties,
            text,
            shape,
            direction,
            adjust,
            tail,
            from,
            to,
            arc,
            start,
            end,
            picture,
            fit,
            crop,
            alt,
            link,
            chart,
            table,
            picture_path,
            origin: entry.origin().at(format!("elements.{id}")),
            origins,
        })
    }

    fn read_crop(&self, node: &Node, picture: &str, path: &Path) -> Result<Vec<f64>, LoadError> {
        const SHAPE: &str = "[left, top, right, bottom] pixels from the image's edges, each 0 or more";
        let crop = node.as_numbers(4, &format!("the {SHAPE}"))?;
        if crop.iter().any(|&side| side < 0.0) {
            return Err(node.error(format!("crop trims {SHAPE}"), None));
        }
        if let Some(size) = pictures::intrinsic(path, Some(self.files.as_ref())) {
            let name = Path::new(picture)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(picture);
            for (axis, direction) in [(0usize, "across"), (1usize, "down")] {
                let trimmed = crop[axis] + crop[axis + 2];
                if trimmed >= size[axis] {
                    return Err(node.error(
                        format!(
                            "crop trims {} of {name}'s {} pixels {direction}, leaving nothing; it trims {SHAPE}",
                            format_num(trimmed),
                            format_num(size[axis])
                        ),
                        None,
                    ));
                }
            }
        }
        Ok(crop)
    }

    pub(crate) fn require_csv(node: &Node, data: &str, path: &Path) -> Result<(), LoadError> {
        let resolved = real_path(path);
        let is_csv = resolved
            .to_string_lossy()
            .to_ascii_lowercase()
            .ends_with(".csv");
        if !is_csv {
            return Err(node.error(
                format!("{data} isn't a CSV file; data is a .csv file, or lines or a view from a book"),
                None,
            ));
        }
        Ok(())
    }
}

fn format_num(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 9_007_199_254_740_992.0 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

fn resolve_reference(
    reference: &Reference,
    books: &IndexMap<String, Book>,
    formats: &IndexMap<String, NumberFormat>,
    book_lines: &HashMap<String, Result<IndexMap<String, BookLine>, String>>,
    references: &Mutex<IndexMap<String, BookValue>>,
) -> Option<String> {
    let name = reference.to_string();
    if references.lock().unwrap().contains_key(&name) {
        return None;
    }
    let Some(book) = books.get(&reference.book) else {
        return Some(if books.is_empty() {
            format!(
                "unknown book {}; include it under books in presentation.yaml",
                reference.book
            )
        } else {
            let names: Vec<&str> = books.keys().map(String::as_str).collect();
            format!(
                "unknown book {}; the presentation's books are {}",
                reference.book,
                PresentationLoader::and_list(&names)
            )
        });
    };
    let format = match reference.format.as_deref() {
        Some(format_name) => match formats.get(format_name) {
            Some(f) => Some(f),
            None => {
                let names: Vec<&str> = formats.keys().map(String::as_str).collect();
                return Some(format!(
                    "unknown format {format_name}; the theme's formats are {}",
                    PresentationLoader::and_list(&names)
                ));
            }
        },
        None => None,
    };
    let lines = match book_lines.get(&book.id) {
        Some(Ok(l)) => l,
        Some(Err(problem)) => return Some(problem.clone()),
        None => return Some(format!("book {} can't be read", book.id)),
    };
    let Some(line) = lines.get(&reference.line) else {
        return Some(format!(
            "no line {} in book {}; name it as libreta --lines lists it, from the book's folder",
            reference.line, book.id
        ));
    };
    let Some(col_idx) = line.columns.iter().position(|c| c == &reference.column) else {
        return Some(PresentationLoader::no_column(line, &reference.column));
    };
    let Some(exact) = line.exact.get(col_idx).and_then(|v| v.as_deref()) else {
        return Some(format!(
            "{} has no value in {}",
            reference.line, reference.column
        ));
    };
    if format.is_some_and(|f| f.date.is_some()) && pintura_model::model::iso_date(exact).is_none()
    {
        return Some(format!(
            "{} spells dates, and {} in {} is {exact}, not a date written as YYYY-MM-DD",
            reference.format.as_deref().unwrap_or(""),
            reference.line,
            reference.column
        ));
    }
    if format.is_some_and(|f| f.date.is_none()) && PlainNumber::try_parse(exact).is_none() {
        return Some(format!(
            "{} spells numbers, and {} in {} is {exact}",
            reference.format.as_deref().unwrap_or(""),
            reference.line,
            reference.column
        ));
    }
    let text = spell_reference(line, col_idx, format).unwrap_or_default();
    references.lock().unwrap().insert(
        name.clone(),
        BookValue {
            text,
            book: book.id.clone(),
            line: reference.line.clone(),
            column: reference.column.clone(),
            origin: book.origin.at(name),
        },
    );
    None
}
