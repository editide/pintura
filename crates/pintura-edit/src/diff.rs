use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::Path;
use std::sync::OnceLock;

use indexmap::IndexMap;
use pintura_loader::{load_at_revision, load_presentation};
use pintura_model::files::Revisions;
use pintura_model::model::{Presentation, Slide, TextProperties, Theme};
use pintura_model::slide_selection::SlideSelection;
use pintura_scene::{
    PropertyEntry, Resolved, SceneBuilder, SceneItem, SceneParagraph, SceneValue, SlideScene,
    element_detail, format_g3, property_entry,
};
use regex::Regex;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeckDiff {
    pub slides: Vec<SlideDiff>,
    pub causes: Vec<CauseDiff>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub renamed: Option<IndexMap<String, String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlideDiff {
    pub id: String,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<i32>,
    #[serde(default)]
    pub moved: bool,
    pub changes: Vec<ChangeEntry>,
    pub items: Vec<ItemDiff>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemDiff {
    pub id: String,
    pub owner: String,
    pub kind: String,
    pub status: String,
    pub changes: Vec<ChangeEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeTarget {
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub series: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeEntry {
    pub key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before_origin: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after_origin: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<ChangeTarget>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CauseDiff {
    pub origin: String,
    pub key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    pub items: usize,
    pub slides: Vec<String>,
}

pub struct Differ;

impl Differ {
    pub fn compare(
        before: &Presentation,
        after: &Presentation,
        by_position: bool,
        renamed: Option<&HashMap<String, String>>,
    ) -> DeckDiff {
        let identity = |slide: &Slide| -> String {
            if by_position {
                slide.number.to_string()
            } else {
                slide.id.clone()
            }
        };
        let offered: Vec<&Slide> = if by_position {
            before.slides.iter().collect()
        } else {
            before.offered()
        };
        let mut earlier: HashMap<String, &Slide> = HashMap::new();
        for s in &offered {
            earlier.insert(identity(s), *s);
        }
        let mut later: HashMap<String, &Slide> = HashMap::new();
        for s in &after.slides {
            later.insert(identity(s), s);
        }

        let mut names: IndexMap<String, String> = IndexMap::new();
        if !by_position {
            if let Some(map) = renamed {
                let mut pairs: Vec<(&String, &String)> = map.iter().collect();
                pairs.sort_by(|a, b| a.0.cmp(b.0));
                for (k, v) in pairs {
                    if later.contains_key(k)
                        && !earlier.contains_key(k)
                        && earlier.contains_key(v)
                        && !later.contains_key(v)
                    {
                        names.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        let was = |slide: &Slide| -> String {
            let id = identity(slide);
            names.get(&id).cloned().unwrap_or(id)
        };
        let continued: HashSet<String> = after.slides.iter().map(&was).collect();
        let before_seq: Vec<String> = offered
            .iter()
            .map(|s| identity(s))
            .filter(|id| continued.contains(id))
            .collect();
        let after_seq: Vec<String> = after
            .slides
            .iter()
            .map(&was)
            .filter(|id| earlier.contains_key(id))
            .collect();
        let kept = Self::kept(&before_seq, &after_seq);

        let mut slides = Vec::new();
        for slide in &after.slides {
            let w = was(slide);
            let Some(&previous) = earlier.get(&w) else {
                slides.push(SlideDiff {
                    id: slide.id.clone(),
                    status: "added".to_string(),
                    after: Some(slide.number),
                    ..Default::default()
                });
                continue;
            };
            let mut diff = Self::compare_slide(before, previous, after, slide, by_position);
            diff.id = if by_position {
                previous.id.clone()
            } else {
                slide.id.clone()
            };
            diff.moved = !kept.contains(&w);
            if !diff.changes.is_empty() || !diff.items.is_empty() {
                diff.status = "changed".to_string();
                slides.push(diff);
            } else if diff.moved {
                diff.status = "moved".to_string();
                slides.push(diff);
            }
        }
        for slide in &before.slides {
            if !continued.contains(&identity(slide)) {
                slides.push(SlideDiff {
                    id: slide.id.clone(),
                    status: "removed".to_string(),
                    before: Some(slide.number),
                    ..Default::default()
                });
            }
        }
        let causes = Self::causes(&slides);
        DeckDiff {
            slides,
            causes,
            renamed: if names.is_empty() { None } else { Some(names) },
        }
    }

    fn kept(before: &[String], after: &[String]) -> HashSet<String> {
        let m = before.len();
        let n = after.len();
        let mut lengths = vec![vec![0usize; n + 1]; m + 1];
        for i in (0..m).rev() {
            for j in (0..n).rev() {
                lengths[i][j] = if before[i] == after[j] {
                    lengths[i + 1][j + 1] + 1
                } else {
                    lengths[i + 1][j].max(lengths[i][j + 1])
                };
            }
        }
        let mut kept = HashSet::new();
        let (mut x, mut y) = (0usize, 0usize);
        while x < m && y < n {
            if before[x] == after[y] {
                kept.insert(before[x].clone());
                x += 1;
                y += 1;
            } else if lengths[x + 1][y] >= lengths[x][y + 1] {
                x += 1;
            } else {
                y += 1;
            }
        }
        kept
    }

    fn compare_slide(
        before: &Presentation,
        earlier: &Slide,
        after: &Presentation,
        later: &Slide,
        by_position: bool,
    ) -> SlideDiff {
        let mut diff = SlideDiff {
            id: earlier.id.clone(),
            before: Some(earlier.number),
            after: Some(later.number),
            ..Default::default()
        };
        if earlier.error.is_some() || later.error.is_some() {
            let e1 = earlier.error.as_ref().map(|e| e.to_string());
            let e2 = later.error.as_ref().map(|e| e.to_string());
            if e1 != e2 {
                diff.changes.push(ChangeEntry {
                    key: "error".to_string(),
                    before: e1,
                    after: e2,
                    before_origin: None,
                    after_origin: None,
                    cause: None,
                    target: None,
                });
            }
            return diff;
        }
        let Ok(first) = SceneBuilder::build(before, earlier) else {
            return diff;
        };
        let Ok(second) = SceneBuilder::build(after, later) else {
            return diff;
        };
        Self::compare_values(
            &Self::slide_values(before, earlier, &first),
            &Self::slide_values(after, later, &second),
            &mut diff.changes,
            before,
            after,
        );

        let pairs = Self::pairs(&first.items, &second.items, by_position);
        let mut matched: HashSet<usize> = HashSet::new();
        for (later_idx, item) in second.items.iter().enumerate() {
            let Some(&prev_idx) = pairs.get(&later_idx) else {
                let drawn = if by_position {
                    Self::item_values(after, later, item, true)
                        .into_iter()
                        .filter(|(k, _)| {
                            k != "kind"
                                && (!k.starts_with("paragraph ")
                                    || k.contains(" run ")
                                    || k.ends_with(".align"))
                        })
                        .map(|(k, (val, _))| ChangeEntry {
                            key: k,
                            before: None,
                            after: Some(val),
                            before_origin: None,
                            after_origin: None,
                            cause: None,
                            target: None,
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                diff.items.push(ItemDiff {
                    id: item.id.clone(),
                    owner: item.owner.clone(),
                    kind: item.kind.clone(),
                    status: "added".to_string(),
                    changes: drawn,
                });
                continue;
            };
            matched.insert(prev_idx);
            let previous = &first.items[prev_idx];
            let mut changes = Vec::new();
            let mut was = Self::item_values(before, earlier, previous, by_position);
            let mut now = Self::item_values(after, later, item, by_position);
            if by_position {
                Self::contained(&mut was, &mut now);
                Self::boxed(&mut was, &mut now);
                Self::near(&was, &mut now);
            }
            Self::compare_values(&was, &now, &mut changes, before, after);
            if !changes.is_empty() {
                diff.items.push(ItemDiff {
                    id: previous.id.clone(),
                    owner: item.owner.clone(),
                    kind: item.kind.clone(),
                    status: "changed".to_string(),
                    changes,
                });
            }
        }
        for (idx, item) in first.items.iter().enumerate() {
            if !matched.contains(&idx) {
                diff.items.push(ItemDiff {
                    id: item.id.clone(),
                    owner: item.owner.clone(),
                    kind: item.kind.clone(),
                    status: "removed".to_string(),
                    changes: Vec::new(),
                });
            }
        }
        diff
    }

    fn pairs(
        earlier: &[SceneItem],
        later: &[SceneItem],
        by_position: bool,
    ) -> HashMap<usize, usize> {
        let mut pairs = HashMap::new();
        if !by_position {
            let mut keyed: HashMap<String, usize> = HashMap::new();
            for (idx, item) in earlier.iter().enumerate() {
                keyed.insert(format!("{}/{}", item.owner, item.id), idx);
            }
            for (idx, item) in later.iter().enumerate() {
                if let Some(&prev) = keyed.get(&format!("{}/{}", item.owner, item.id)) {
                    pairs.insert(idx, prev);
                }
            }
            return pairs;
        }
        let mut left: Vec<usize> = (0..earlier.len()).collect();
        let key_fns: Vec<fn(&SceneItem) -> Option<String>> = vec![
            |item| Some(item.id.clone()),
            |item| match item.properties.get("frame").map(|r| &r.value) {
                Some(SceneValue::Frame(f)) => Some(
                    f.rect
                        .iter()
                        .map(|v| format!("{}", v.round_ties_even() as i64))
                        .collect::<Vec<_>>()
                        .join(","),
                ),
                _ => None,
            },
            |item| item.paragraphs.as_deref().map(Self::text),
            |_| Some(String::new()),
        ];
        for key_fn in key_fns {
            for (l_idx, item) in later.iter().enumerate() {
                if pairs.contains_key(&l_idx) {
                    continue;
                }
                let Some(target_key) = key_fn(item) else {
                    continue;
                };
                if let Some(pos) = left.iter().position(|&e_idx| {
                    let cand = &earlier[e_idx];
                    Self::item_kind(cand) == Self::item_kind(item)
                        && key_fn(cand).as_deref() == Some(target_key.as_str())
                }) {
                    let prev_idx = left.remove(pos);
                    pairs.insert(l_idx, prev_idx);
                }
            }
        }
        pairs
    }

    fn item_kind(item: &SceneItem) -> &str {
        if item.role.as_deref() == Some("title") {
            "title"
        } else if item.kind == "text" {
            "shape"
        } else {
            &item.kind
        }
    }

    fn compare_values(
        before: &IndexMap<String, (String, Option<String>)>,
        after: &IndexMap<String, (String, Option<String>)>,
        changes: &mut Vec<ChangeEntry>,
        earlier: &Presentation,
        later: &Presentation,
    ) {
        let mut keys: Vec<&String> = after.keys().collect();
        for k in before.keys() {
            if !after.contains_key(k) {
                keys.push(k);
            }
        }
        for key in keys {
            let old = before.get(key);
            let current = after.get(key);
            if let (Some(o), Some(c)) = (old, current) {
                if o.0 == c.0 {
                    continue;
                }
            }
            let first = old.and_then(|o| Self::cause(o.1.as_deref(), &earlier.theme));
            let second = current.and_then(|c| Self::cause(c.1.as_deref(), &later.theme));
            let shared = match (old.is_some(), current.is_some()) {
                (true, true) => {
                    if first == second {
                        second
                    } else {
                        None
                    }
                }
                _ => first.or(second),
            };
            let cause = shared.map(|s| format!("{}/{s}", later.theme.display));
            changes.push(ChangeEntry {
                key: key.clone(),
                before: old.map(|o| o.0.clone()),
                after: current.map(|c| c.0.clone()),
                before_origin: old.and_then(|o| o.1.clone()),
                after_origin: current.and_then(|c| c.1.clone()),
                cause,
                target: Self::target_for(key),
            });
        }
    }

    fn target_for(key: &str) -> Option<ChangeTarget> {
        static CELL_RE: OnceLock<Regex> = OnceLock::new();
        static POINT_RE: OnceLock<Regex> = OnceLock::new();
        static SERIES_RE: OnceLock<Regex> = OnceLock::new();

        let cell_re = CELL_RE.get_or_init(|| Regex::new(r"^cell (\d+),(\d+)([. ]|$)").unwrap());
        if let Some(cap) = cell_re.captures(key) {
            return Some(ChangeTarget {
                kind: "cell".to_string(),
                part: None,
                series: None,
                point: None,
                row: cap[1].parse().ok(),
                column: cap[2].parse().ok(),
            });
        }
        let point_re = POINT_RE.get_or_init(|| {
            Regex::new(r"^series\.(.+?)\.points\.(.+?)\.(data_labels|markers|color)(\.|$)").unwrap()
        });
        if let Some(cap) = point_re.captures(key) {
            return Some(ChangeTarget {
                kind: "chart".to_string(),
                part: Some(cap[3].to_string()),
                series: Some(cap[1].to_string()),
                point: Some(cap[2].to_string()),
                row: None,
                column: None,
            });
        }
        let series_re = SERIES_RE
            .get_or_init(|| Regex::new(r"^series\.(.+?)\.(data_labels|markers|type|axis)(\.|$)").unwrap());
        if let Some(cap) = series_re.captures(key) {
            return Some(ChangeTarget {
                kind: "chart".to_string(),
                part: Some(cap[2].to_string()),
                series: Some(cap[1].to_string()),
                point: None,
                row: None,
                column: None,
            });
        }
        if let Some(series) = key.strip_prefix("series ") {
            return Some(ChangeTarget {
                kind: "chart".to_string(),
                part: Some("values".to_string()),
                series: Some(series.to_string()),
                point: None,
                row: None,
                column: None,
            });
        }
        if matches!(key, "title" | "legend" | "categories" | "series_colors") {
            return Some(ChangeTarget {
                kind: "chart".to_string(),
                part: Some(key.to_string()),
                series: None,
                point: None,
                row: None,
                column: None,
            });
        }
        let part = if key.starts_with("data_labels.") {
            Some("data_labels")
        } else if key.starts_with("markers.") {
            Some("markers")
        } else if key == "value_axis.format" || key == "value_axis.visible" {
            Some("value_axis")
        } else if key == "value_axis.gridlines" {
            Some("gridline")
        } else if key.starts_with("value_axis.") {
            Some("value_axis_and_gridline")
        } else if key.starts_with("secondary_axis.") {
            Some("secondary_axis")
        } else if key.starts_with("category_axis.") {
            Some("category_axis")
        } else {
            None
        };
        part.map(|p| ChangeTarget {
            kind: "chart".to_string(),
            part: Some(p.to_string()),
            series: None,
            point: None,
            row: None,
            column: None,
        })
    }

    fn cause(origin: Option<&str>, theme: &Theme) -> Option<String> {
        static ORIGIN_RE: OnceLock<Regex> = OnceLock::new();
        let origin = origin?;
        let re = ORIGIN_RE
            .get_or_init(|| Regex::new(r"^(?P<file>.*?):\d+(?: (?P<path>\S.*))?$").unwrap());
        let cap = re.captures(origin)?;
        let file = cap.name("file")?.as_str();
        let prefix = format!("{}/", theme.display);
        if let Some(rest) = file.strip_prefix(&prefix) {
            let path = cap.name("path").map(|m| m.as_str()).unwrap_or("");
            Some(format!("{rest} {path}").trim_end().to_string())
        } else {
            None
        }
    }

    fn slide_values(
        presentation: &Presentation,
        slide: &Slide,
        scene: &SlideScene,
    ) -> IndexMap<String, (String, Option<String>)> {
        let mut values = IndexMap::new();
        values.insert("layout".to_string(), (slide.layout.clone(), None));
        let bg = property_entry("background", &scene.background, &presentation.theme);
        values.insert("background".to_string(), (bg.display, bg.origin));
        values
    }

    fn item_values(
        presentation: &Presentation,
        slide: &Slide,
        item: &SceneItem,
        as_drawn: bool,
    ) -> IndexMap<String, (String, Option<String>)> {
        let mut values = IndexMap::new();
        values.insert("kind".to_string(), (item.kind.clone(), None));
        let detail = element_detail(&presentation.theme, slide, item);
        let is_text_key = |k: &str| {
            TextProperties::CHARACTER.contains(&k) || TextProperties::PARAGRAPH.contains(&k)
        };
        if as_drawn {
            Self::add_props(
                &mut values,
                "",
                detail.properties.iter().filter(|p| !is_text_key(&p.key)),
            );
            if let Some(paragraphs) = &item.paragraphs {
                values.insert("text".to_string(), (Self::text(paragraphs), None));
                Self::add_paragraphs(&mut values, "", paragraphs, &presentation.theme);
            }
            if let Some(table) = &item.table {
                for cell in &table.cells {
                    let name = format!("cell {},{}", cell.row, cell.column);
                    values.insert(name.clone(), (Self::text(&cell.paragraphs), None));
                    let cell_props: Vec<PropertyEntry> = cell
                        .properties
                        .iter()
                        .filter(|(k, _)| !is_text_key(k))
                        .map(|(k, v)| property_entry(k, v, &presentation.theme))
                        .collect();
                    Self::add_props(&mut values, &format!("{name}."), cell_props.iter());
                    Self::add_paragraphs(
                        &mut values,
                        &format!("{name} "),
                        &cell.paragraphs,
                        &presentation.theme,
                    );
                }
            }
        } else {
            Self::add_props(&mut values, "", detail.properties.iter());
            if let Some(paragraphs) = &item.paragraphs {
                values.insert("text".to_string(), (Self::text(paragraphs), None));
                if let Some(detail_paras) = &detail.paragraphs {
                    for p in detail_paras {
                        Self::add_props(
                            &mut values,
                            &format!("paragraph {}.", p.number),
                            p.properties.iter(),
                        );
                        for (idx, run) in p.runs.iter().enumerate() {
                            Self::add_props(
                                &mut values,
                                &format!("paragraph {} run {}.", p.number, idx + 1),
                                run.properties.iter(),
                            );
                        }
                    }
                }
            }
            if let Some(cells) = &detail.cells {
                for cell in cells {
                    let name = format!("cell {},{}", cell.row, cell.column);
                    values.insert(name.clone(), (cell.text.clone(), None));
                    Self::add_props(&mut values, &format!("{name}."), cell.properties.iter());
                }
            }
        }
        if let Some(chart) = &item.chart {
            if as_drawn {
                if let Some((display, origin)) = values.get("series_colors").cloned() {
                    let mut colored = chart.series.len();
                    while colored > 1
                        && chart
                            .series_options
                            .get(&chart.series[colored - 1].name)
                            .and_then(|o| o.series_type.as_deref())
                            == Some("total")
                    {
                        colored -= 1;
                    }
                    let trimmed = display.trim_matches(|c| c == '[' || c == ']');
                    let joined: String = trimmed
                        .split(", ")
                        .take(colored)
                        .collect::<Vec<_>>()
                        .join(", ");
                    values.insert("series_colors".to_string(), (joined, origin));
                }
            }
            let data = chart.origins.get("data").map(|o| o.to_string());
            values.insert(
                "categories".to_string(),
                (chart.categories.join(", "), data.clone()),
            );
            for series in &chart.series {
                let vals: Vec<String> = series.values.iter().map(|v| Self::number(*v)).collect();
                values.insert(
                    format!("series {}", series.name),
                    (vals.join(", "), data.clone()),
                );
            }
        }
        if as_drawn && item.paragraphs.is_some() {
            values
                .entry("fit".to_string())
                .or_insert_with(|| ("none".to_string(), None));
        }
        if as_drawn && item.kind == "table" {
            if let Some((display, origin)) = values.get("frame").cloned() {
                let nums: Vec<String> = Self::numbers(&display)
                    .into_iter()
                    .take(3)
                    .map(format_g3)
                    .collect();
                values.insert("frame".to_string(), (nums.join(", "), origin));
            }
        }
        if as_drawn && item.chart.is_some() {
            Self::labels(&mut values);
        }
        if as_drawn && item.table.is_some() {
            Self::shared(&mut values);
            values.shift_remove("valign");
            values.shift_remove("insets");
        }
        if as_drawn {
            Self::drawn(values)
        } else {
            values
        }
    }

    fn shared(values: &mut IndexMap<String, (String, Option<String>)>) {
        static CELL_RE: OnceLock<Regex> = OnceLock::new();
        let cell_re =
            CELL_RE.get_or_init(|| Regex::new(r"^cell (?P<row>\d+),(?P<column>\d+)").unwrap());
        let keys: Vec<String> = values
            .keys()
            .filter(|k| k.starts_with("cell ") && k.contains(".border_top"))
            .cloned()
            .collect();
        for key in keys {
            let Some(cap) = cell_re.captures(&key) else {
                continue;
            };
            let row: i32 = cap["row"].parse().unwrap_or(0);
            if row <= 1 {
                continue;
            }
            let full_len = cap.get(0).unwrap().end();
            let above = format!(
                "cell {},{}{}",
                row - 1,
                &cap["column"],
                key[full_len..].replace(".border_top", ".border_bottom")
            );
            let cur = values.get(&key).cloned().unwrap();
            if !values.contains_key(&above) {
                values.insert(above.clone(), cur.clone());
            }
            if values.get(&above).is_some_and(|a| a.0 == cur.0) {
                values.shift_remove(&key);
            }
        }
    }

    fn labels(values: &mut IndexMap<String, (String, Option<String>)>) {
        let mut prefixes: Vec<String> = Vec::new();
        for k in values.keys() {
            if let Some(pos) = k.find("data_labels.") {
                let p = k[..pos].to_string();
                if !prefixes.contains(&p) {
                    prefixes.push(p);
                }
            }
        }
        for prefix in prefixes {
            let shown = values
                .get(&format!("{prefix}data_labels.show"))
                .or_else(|| {
                    if !prefix.is_empty() {
                        values.get("data_labels.show")
                    } else {
                        None
                    }
                })
                .map(|v| v.0.clone());
            if matches!(shown.as_deref(), None | Some("none")) {
                let target_prefix = format!("{prefix}data_labels.");
                let to_remove: Vec<String> = values
                    .keys()
                    .filter(|k| k.starts_with(&target_prefix))
                    .cloned()
                    .collect();
                for k in to_remove {
                    values.shift_remove(&k);
                }
            } else if let Some(color) = values.get("text.color").cloned() {
                values
                    .entry(format!("{prefix}data_labels.color"))
                    .or_insert(color);
            }
        }
    }

    fn contained(
        before: &mut IndexMap<String, (String, Option<String>)>,
        after: &mut IndexMap<String, (String, Option<String>)>,
    ) {
        let fit_before = before.get("fit").map(|v| v.0.as_str());
        let fit_after = after.get("fit").map(|v| v.0.as_str());
        if before.get("kind").map(|v| v.0.as_str()) != Some("picture")
            || after.get("kind").map(|v| v.0.as_str()) != Some("picture")
            || fit_before == fit_after
        {
            return;
        }
        let (Some(outer), Some(inner)) = (before.get("frame"), after.get("frame")) else {
            return;
        };
        let (room, drawn) = if fit_before == Some("contain") {
            (Self::numbers(&outer.0), Self::numbers(&inner.0))
        } else {
            (Self::numbers(&inner.0), Self::numbers(&outer.0))
        };
        if room.len() == 4 && drawn.len() == 4 {
            let centred = (room[0] + room[2] / 2.0 - drawn[0] - drawn[2] / 2.0).abs() < 0.5
                && (room[1] + room[3] / 2.0 - drawn[1] - drawn[3] / 2.0).abs() < 0.5;
            if centred && ((room[2] - drawn[2]).abs() < 0.5 || (room[3] - drawn[3]).abs() < 0.5) {
                for key in ["frame", "fit"] {
                    before.shift_remove(key);
                    after.shift_remove(key);
                }
            }
        }
    }

    fn boxed(
        before: &mut IndexMap<String, (String, Option<String>)>,
        after: &mut IndexMap<String, (String, Option<String>)>,
    ) {
        let k0 = before.get("kind").map(|v| v.0.as_str()).unwrap_or("");
        let k1 = after.get("kind").map(|v| v.0.as_str()).unwrap_or("");
        let mut kinds = [k0, k1];
        kinds.sort();
        if kinds == ["shape", "text"] {
            let shape = if k0 == "shape" { &*before } else { &*after };
            let is_rect = shape
                .get("shape")
                .is_none_or(|d| d.0 == "rectangle");
            if is_rect {
                for key in ["kind", "shape"] {
                    before.shift_remove(key);
                    after.shift_remove(key);
                }
            }
        }
    }

    fn near(
        before: &IndexMap<String, (String, Option<String>)>,
        after: &mut IndexMap<String, (String, Option<String>)>,
    ) {
        if let (Some(was), Some(now)) = (before.get("frame"), after.get("frame")) {
            let first = Self::numbers(&was.0);
            let second = Self::numbers(&now.0);
            if first.len() == second.len()
                && first
                    .iter()
                    .zip(second.iter())
                    .all(|(a, b)| (a - b).abs() < 1.0)
            {
                after.insert("frame".to_string(), was.clone());
            }
        }
    }

    fn numbers(display: &str) -> Vec<f64> {
        static NUM_RE: OnceLock<Regex> = OnceLock::new();
        let re = NUM_RE.get_or_init(|| Regex::new(r"-?\d+(?:\.\d+)?").unwrap());
        re.find_iter(display)
            .filter_map(|m| m.as_str().parse::<f64>().ok())
            .collect()
    }

    fn drawn(
        values: IndexMap<String, (String, Option<String>)>,
    ) -> IndexMap<String, (String, Option<String>)> {
        let mut out = IndexMap::new();
        for (key, (display, origin)) in values {
            let last = match key.rfind('.') {
                Some(pos) => &key[pos + 1..],
                None => &key,
            };
            if matches!(
                last,
                "style"
                    | "row_style"
                    | "column_style"
                    | "format"
                    | "chart"
                    | "table"
                    | "data"
                    | "picture"
                    | "series_in"
            ) {
                continue;
            }
            let value = Self::hex(&display);
            if (matches!(last, "fill" | "stroke" | "shadow" | "legend" | "show" | "fit")
                && value == "none")
                || (last == "gridlines" && value == "false")
            {
                continue;
            }
            let final_val = if last == "frame" {
                match value.find('[') {
                    Some(pos) if pos > 0 => value[pos..].to_string(),
                    _ => value,
                }
            } else {
                value
            };
            out.insert(key, (final_val, origin));
        }
        out
    }

    fn unset_default(key: &str) -> &'static str {
        match key {
            "space_before" | "space_after" => "0",
            "line_spacing" | "bullet_size" => "1",
            "bold" | "italic" | "underline" => "false",
            _ => "",
        }
    }

    fn add_paragraphs(
        values: &mut IndexMap<String, (String, Option<String>)>,
        prefix: &str,
        paragraphs: &[SceneParagraph],
        theme: &Theme,
    ) {
        let show = |key: &str, resolved: Option<&Resolved>| -> String {
            match resolved {
                None => Self::unset_default(key).to_string(),
                Some(r) => Self::hex(&property_entry(key, r, theme).display),
            }
        };
        if paragraphs
            .iter()
            .all(|p| p.runs.iter().all(|r| r.text.is_empty() && r.field.is_none()))
        {
            return;
        }
        for (index, paragraph) in paragraphs.iter().enumerate() {
            let name = format!("{prefix}paragraph {}", index + 1);
            let bullet_color_resolved = paragraph.bullet_color.as_ref().or_else(|| {
                if paragraph.bullet.is_none() {
                    None
                } else {
                    paragraph
                        .runs
                        .first()
                        .and_then(|r| r.properties.get("color"))
                }
            });
            let bullet_color = show("bullet_color", bullet_color_resolved);
            let glyph = show("bullet", paragraph.bullet.as_ref());
            let size = show("bullet_size", paragraph.bullet_size.as_ref());
            let mut bullet = vec![if glyph.is_empty() || glyph == "none" {
                "none".to_string()
            } else if size == "1" {
                format!("{glyph} {bullet_color}")
            } else {
                format!("{glyph} {bullet_color} ×{size}")
            }];
            for (k, v) in [
                ("indent", paragraph.indent.as_ref()),
                ("hanging", paragraph.hanging.as_ref()),
            ] {
                let shown = show(k, v);
                if !shown.is_empty() && shown != "0" {
                    bullet.push(format!("{k} {shown}"));
                }
            }
            values.insert(format!("{name}.bullet"), (bullet.join(", "), None));
            for &key in TextProperties::PARAGRAPH.iter() {
                values.insert(
                    format!("{name}.{key}"),
                    (show(key, paragraph.properties.get(key)), None),
                );
            }
            let mut runs: Vec<(String, String)> = Vec::new();
            for run in &paragraph.runs {
                let look = TextProperties::CHARACTER
                    .iter()
                    .map(|&k| format!("{k}={}", show(k, run.properties.get(k))))
                    .collect::<Vec<_>>()
                    .join(" ");
                if let Some(last) = runs.last_mut() {
                    if last.1 == look {
                        last.0.push_str(&run.text);
                        continue;
                    }
                }
                runs.push((run.text.clone(), look));
            }
            for (number, (text, look)) in runs.into_iter().enumerate() {
                values.insert(
                    format!("{name} run {}", number + 1),
                    (format!("{text} {{{look}}}"), None),
                );
            }
        }
    }

    fn hex(display: &str) -> String {
        static HEX_RE: OnceLock<Regex> = OnceLock::new();
        let re = HEX_RE.get_or_init(|| {
            Regex::new(r"[A-Za-z_0-9]+(?: (?:lighter|darker) \d+)? \((#[0-9A-Fa-f]{6,8})\)")
                .unwrap()
        });
        re.replace_all(display, "$1").into_owned()
    }

    fn add_props<'a, I>(
        values: &mut IndexMap<String, (String, Option<String>)>,
        prefix: &str,
        properties: I,
    ) where
        I: Iterator<Item = &'a PropertyEntry>,
    {
        for p in properties {
            values.insert(format!("{prefix}{}", p.key), (p.display.clone(), p.origin.clone()));
        }
    }

    fn text(paragraphs: &[SceneParagraph]) -> String {
        paragraphs
            .iter()
            .map(|p| {
                p.runs
                    .iter()
                    .map(|r| {
                        if r.field.as_deref() == Some("slide") {
                            "${slide}"
                        } else {
                            &r.text
                        }
                    })
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn number(value: Option<f64>) -> String {
        match value {
            Some(v) => format_g3(v),
            None => "–".to_string(),
        }
    }

    fn causes(slides: &[SlideDiff]) -> Vec<CauseDiff> {
        let mut groups: IndexMap<String, (ChangeEntry, Vec<String>, Vec<String>)> = IndexMap::new();
        for slide in slides {
            for item in &slide.items {
                let item_key = format!("{}/{}/{}", slide.id, item.owner, item.id);
                for change in &item.changes {
                    let Some(cause) = &change.cause else {
                        continue;
                    };
                    let entry = groups
                        .entry(cause.clone())
                        .or_insert_with(|| (change.clone(), Vec::new(), Vec::new()));
                    if !entry.1.contains(&item_key) {
                        entry.1.push(item_key.clone());
                    }
                    if !entry.2.contains(&slide.id) {
                        entry.2.push(slide.id.clone());
                    }
                }
            }
        }
        groups
            .into_iter()
            .map(|(origin, (first, items, slide_ids))| CauseDiff {
                origin,
                key: first.key,
                before: first.before,
                after: first.after,
                items: items.len(),
                slides: slide_ids,
            })
            .collect()
    }
}

pub struct DiffCommand;

impl DiffCommand {
    pub const EXPORT_GAPS: [&'static str; 3] = ["tail", "alt", "decorative"];

    pub fn is_deck(revision: &str) -> bool {
        let lower = revision.to_ascii_lowercase();
        lower.ends_with(".pptx") || lower.ends_with(".potx")
    }

    pub fn run(
        root: &Path,
        revision: &str,
        as_json: bool,
        output: &mut dyn Write,
        only: Option<&SlideSelection>,
    ) -> Result<i32, String> {
        if Self::is_deck(revision) {
            return Err("comparing against a PowerPoint deck isn't implemented yet".to_string());
        }
        let mut parts = revision.splitn(2, "..");
        let first_raw = parts.next().unwrap_or("");
        let second_raw = parts.next();
        let first = if first_raw.is_empty() { "HEAD" } else { first_raw };
        let before = Self::load_revision(root, first)?;
        let after = match second_raw {
            None => load_presentation(root, None, None, None).map_err(|e| e.to_string())?,
            Some(rev) => Self::load_revision(root, rev)?,
        };
        let renamed = Revisions::renamed(root, first, second_raw.unwrap_or("HEAD"))
            .map_err(|e| e.to_string())?;
        let mut diff = Differ::compare(&before, &after, false, Some(&renamed));
        if let Some(sel) = only {
            let picked: HashSet<String> = after
                .named(sel)
                .map_err(|e| e.to_string())?
                .into_iter()
                .map(|s| s.id.clone())
                .collect();
            diff.slides.retain(|s| picked.contains(&s.id));
            diff.causes
                .retain(|c| c.slides.iter().any(|s| picked.contains(s)));
        }
        if as_json {
            let json = serde_json::to_string(&diff).map_err(|e| e.to_string())?;
            writeln!(output, "{json}").map_err(|e| e.to_string())?;
            return Ok(0);
        }
        let name = |rev: &str| -> Result<String, String> {
            let commit = Revisions::commit(root, rev).map_err(|e| e.to_string())?;
            let short = &commit[..commit.len().min(7)];
            Ok(format!("{rev} ({short})"))
        };
        let heading = match second_raw {
            None => format!("{} → the working tree", name(first)?),
            Some(rev) => format!("{} → {}", name(first)?, name(rev)?),
        };
        Self::write(&diff, &heading, output).map_err(|e| e.to_string())?;
        Ok(0)
    }

    pub fn load_revision(root: &Path, revision: &str) -> Result<Presentation, String> {
        load_at_revision(root, revision, None, None).map_err(|e| e.to_string())
    }

    pub fn only(diff: &DeckDiff, presentation: &Presentation, only: &SlideSelection) -> Result<DeckDiff, String> {
        let numbers: HashSet<i32> = presentation
            .named(only)
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|s| s.number)
            .collect();
        let slides = diff
            .slides
            .iter()
            .filter(|s| numbers.contains(&s.before.or(s.after).unwrap_or(0)))
            .cloned()
            .collect();
        Ok(DeckDiff {
            slides,
            causes: Vec::new(),
            renamed: None,
        })
    }

    pub fn overview(diff: &DeckDiff, heading: &str, output: &mut dyn Write) -> std::io::Result<()> {
        writeln!(output, "{heading}")?;
        writeln!(output)?;
        if diff.slides.is_empty() {
            writeln!(output, "no changes")?;
            return Ok(());
        }
        let width = diff.slides.iter().map(|s| s.id.len()).max().unwrap_or(0);
        for slide in &diff.slides {
            let number = slide
                .after
                .or(slide.before)
                .map(|n| n.to_string())
                .unwrap_or_else(|| "–".to_string());
            let mut counts: IndexMap<&str, usize> = IndexMap::from([
                ("reworded", 0),
                ("moved", 0),
                ("restyled", 0),
                ("added", 0),
                ("removed", 0),
            ]);
            for item in &slide.items {
                if item.status != "changed" {
                    if let Some(c) = counts.get_mut(item.status.as_str()) {
                        *c += 1;
                    }
                    continue;
                }
                let (reworded, moved, restyled) = Self::kinds(&item.changes);
                if reworded {
                    *counts.get_mut("reworded").unwrap() += 1;
                }
                if moved {
                    *counts.get_mut("moved").unwrap() += 1;
                }
                if restyled {
                    *counts.get_mut("restyled").unwrap() += 1;
                }
            }
            let mut parts: Vec<String> = slide
                .changes
                .iter()
                .map(|c| format!("{} changed", c.key))
                .collect();
            for (k, v) in counts {
                if v > 0 {
                    parts.push(format!("{v} {k}"));
                }
            }
            let status = if matches!(slide.status.as_str(), "added" | "removed" | "moved") {
                slide.status.clone()
            } else {
                parts.join(", ")
            };
            writeln!(output, "{number:>2} {:<width$}  {status}", slide.id)?;
        }
        Ok(())
    }

    pub fn kinds(changes: &[ChangeEntry]) -> (bool, bool, bool) {
        let cell_re = cell_text_re();
        let reworded = changes
            .iter()
            .any(|c| c.key == "text" || cell_re.is_match(&c.key));
        let moved = changes
            .iter()
            .any(|c| matches!(c.key.as_str(), "frame" | "from" | "to"));
        let restyled = changes.iter().any(|c| {
            !matches!(c.key.as_str(), "text" | "frame" | "from" | "to")
                && !cell_re.is_match(&c.key)
                && !(reworded && c.key.contains(" run "))
        });
        (reworded, moved, restyled)
    }

    pub fn without(diff: &DeckDiff, keys: &[&str]) -> DeckDiff {
        let mut slides = Vec::new();
        for slide in &diff.slides {
            let changes: Vec<ChangeEntry> = slide
                .changes
                .iter()
                .filter(|c| !keys.contains(&c.key.as_str()))
                .cloned()
                .collect();
            let items: Vec<ItemDiff> = slide
                .items
                .iter()
                .map(|item| ItemDiff {
                    changes: item
                        .changes
                        .iter()
                        .filter(|c| !keys.contains(&c.key.as_str()))
                        .cloned()
                        .collect(),
                    ..item.clone()
                })
                .filter(|item| item.status != "changed" || !item.changes.is_empty())
                .collect();
            if slide.status != "changed" || !changes.is_empty() || !items.is_empty() {
                slides.push(SlideDiff {
                    changes,
                    items,
                    ..slide.clone()
                });
            } else if slide.moved {
                slides.push(SlideDiff {
                    status: "moved".to_string(),
                    changes,
                    items,
                    ..slide.clone()
                });
            }
        }
        let causes = diff
            .causes
            .iter()
            .filter(|c| !keys.contains(&c.key.as_str()))
            .cloned()
            .collect();
        DeckDiff {
            slides,
            causes,
            renamed: diff.renamed.clone(),
        }
    }

    fn slide_name(diff: &DeckDiff, slide: &SlideDiff) -> String {
        if let Some(was) = diff.renamed.as_ref().and_then(|r| r.get(&slide.id)) {
            format!("{} (was {was})", slide.id)
        } else {
            slide.id.clone()
        }
    }

    pub fn write(diff: &DeckDiff, heading: &str, output: &mut dyn Write) -> std::io::Result<()> {
        writeln!(output, "{heading}")?;
        writeln!(output)?;
        if diff.slides.is_empty() {
            writeln!(output, "no changes")?;
            return Ok(());
        }
        let width = diff
            .slides
            .iter()
            .map(|s| Self::slide_name(diff, s).chars().count())
            .max()
            .unwrap_or(0);
        for slide in &diff.slides {
            let number = slide
                .after
                .map(|n| n.to_string())
                .unwrap_or_else(|| "–".to_string());
            let status = match slide.status.as_str() {
                "removed" => format!("removed, was {}", slide.before.unwrap_or(0)),
                "moved" => format!("moved from {}", slide.before.unwrap_or(0)),
                "changed" if slide.moved => {
                    format!("changed, moved from {}", slide.before.unwrap_or(0))
                }
                other => other.to_string(),
            };
            let name = Self::slide_name(diff, slide);
            writeln!(output, "{number:>2} {:<width$}  {status}", name)?;
            Self::write_changes(&slide.changes, "    ", output)?;
            let mut restyled = 0usize;
            for item in &slide.items {
                let own: Vec<ChangeEntry> = item
                    .changes
                    .iter()
                    .filter(|c| c.cause.is_none())
                    .cloned()
                    .collect();
                if item.status == "changed" && own.is_empty() {
                    restyled += 1;
                    continue;
                }
                let mark = match item.status.as_str() {
                    "added" => "+",
                    "removed" => "-",
                    _ => "~",
                };
                if item.status == "changed" {
                    writeln!(output, "    {mark} {}", item.id)?;
                } else {
                    writeln!(output, "    {mark} {}  {}", item.id, item.kind)?;
                }
                if item.status == "added" {
                    let keys = own.iter().map(|c| c.key.len()).max().unwrap_or(0);
                    for change in &own {
                        writeln!(
                            output,
                            "        {:<keys$}  {}",
                            change.key,
                            Self::value(change.after.as_deref())
                        )?;
                    }
                    continue;
                }
                Self::write_changes(&own, "        ", output)?;
            }
            if restyled > 0 {
                writeln!(
                    output,
                    "    restyled by the theme: {}",
                    Self::count(restyled, "element")
                )?;
            }
        }
        if !diff.causes.is_empty() {
            writeln!(output)?;
        }
        for cause in &diff.causes {
            writeln!(
                output,
                "{}: {} → {} on {} across {}",
                cause.origin,
                Self::value(cause.before.as_deref()),
                Self::value(cause.after.as_deref()),
                Self::count(cause.items, "element"),
                Self::count(cause.slides.len(), "slide")
            )?;
        }
        Ok(())
    }

    fn write_changes(
        changes: &[ChangeEntry],
        indent: &str,
        output: &mut dyn Write,
    ) -> std::io::Result<()> {
        let changes = Self::collapsed(changes);
        let width = changes.iter().map(|c| c.key.len()).max().unwrap_or(0);
        let para_re = paragraph_key_re();
        for change in &changes {
            let probe = format!("{}.", change.key);
            let is_whole_para = change.before.is_none()
                && para_re
                    .captures(&probe)
                    .and_then(|c| c.name("paragraph"))
                    .is_some_and(|m| m.as_str() == change.key);
            if is_whole_para {
                writeln!(
                    output,
                    "{indent}{:<width$}  {}",
                    change.key,
                    change.after.as_deref().unwrap_or("")
                )?;
                continue;
            }
            let (before, after) = match (&change.before, &change.after) {
                (Some(b), Some(a)) if b.chars().count().max(a.chars().count()) > 60 => {
                    let (eb, ea) = Self::excerpts(b, a);
                    (Some(eb), Some(ea))
                }
                (b, a) => (b.clone(), a.clone()),
            };
            writeln!(
                output,
                "{indent}{:<width$}  {} → {}",
                change.key,
                Self::value(before.as_deref()),
                Self::value(after.as_deref())
            )?;
        }
        Ok(())
    }

    fn collapsed(changes: &[ChangeEntry]) -> Vec<ChangeEntry> {
        let cell_re = cell_text_re();
        let para_re = paragraph_key_re();
        let look_re = look_re();
        let reworded = changes
            .iter()
            .any(|c| c.key == "text" || cell_re.is_match(&c.key));
        let mut by_para: IndexMap<String, Vec<&ChangeEntry>> = IndexMap::new();
        for c in changes {
            if let Some(cap) = para_re.captures(&c.key) {
                let p = cap["paragraph"].to_string();
                by_para.entry(p).or_default().push(c);
            }
        }
        let mut whole: HashMap<String, String> = HashMap::new();
        for (p, group) in by_para {
            let words: String = group
                .iter()
                .filter(|c| c.key.contains(" run "))
                .map(|c| {
                    let src = c.before.as_deref().or(c.after.as_deref()).unwrap_or("");
                    look_re.replace(src, "").into_owned()
                })
                .collect();
            if group.iter().all(|c| c.after.is_none()) {
                whole.insert(p, format!("removed: {words}").trim_end().to_string());
            } else if group.iter().all(|c| c.before.is_none()) {
                whole.insert(p, format!("added: {words}").trim_end().to_string());
            }
        }
        let mut collapsed = Vec::new();
        let mut listed = HashSet::new();
        for change in changes {
            let para = para_re
                .captures(&change.key)
                .map(|c| c["paragraph"].to_string());
            if let Some(p) = para {
                if let Some(line) = whole.get(&p) {
                    if listed.insert(p.clone()) {
                        collapsed.push(ChangeEntry {
                            key: p,
                            before: None,
                            after: Some(line.clone()),
                            before_origin: None,
                            after_origin: None,
                            cause: None,
                            target: None,
                        });
                    }
                    continue;
                }
            }
            let reword_only = reworded
                && change.key.contains(" run ")
                && change.before.is_some()
                && change.after.is_some()
                && look_re
                    .find(change.before.as_deref().unwrap())
                    .map(|m| m.as_str())
                    == look_re
                        .find(change.after.as_deref().unwrap())
                        .map(|m| m.as_str());
            if !reword_only {
                collapsed.push(change.clone());
            }
        }
        collapsed
    }

    fn excerpts(before: &str, after: &str) -> (String, String) {
        static WORDS_RE: OnceLock<Regex> = OnceLock::new();
        let re = WORDS_RE.get_or_init(|| Regex::new(r"\s+|\S+").unwrap());
        let first: Vec<&str> = re.find_iter(before).map(|m| m.as_str()).collect();
        let second: Vec<&str> = re.find_iter(after).map(|m| m.as_str()).collect();
        let mut prefix = 0usize;
        while prefix < first.len() && prefix < second.len() && first[prefix] == second[prefix] {
            prefix += 1;
        }
        let mut suffix = 0usize;
        while suffix < first.len() - prefix
            && suffix < second.len() - prefix
            && first[first.len() - 1 - suffix] == second[second.len() - 1 - suffix]
        {
            suffix += 1;
        }
        let lead = prefix.saturating_sub(4);
        let excerpt = |words: &[&str]| -> String {
            let end = words.len().min(words.len() - suffix + 4);
            let mut out = String::new();
            if lead > 0 {
                out.push('…');
            }
            for w in &words[lead..end] {
                out.push_str(w);
            }
            if end < words.len() {
                out.push('…');
            }
            out
        };
        (excerpt(&first), excerpt(&second))
    }

    fn value(value: Option<&str>) -> String {
        let Some(v) = value else {
            return "(unset)".to_string();
        };
        let line = v.replace('\n', " / ");
        if line.chars().count() <= 60 {
            line
        } else {
            let truncated: String = line.chars().take(59).collect();
            format!("{truncated}…")
        }
    }

    fn count(count: usize, noun: &str) -> String {
        format!("{count} {noun}{}", if count == 1 { "" } else { "s" })
    }
}

fn cell_text_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^cell \d+,\d+$").unwrap())
}

fn paragraph_key_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^(?P<paragraph>(?:cell \d+,\d+ )?paragraph \d+)(?:\.| run )").unwrap())
}

fn look_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r" ?\{[^{}]*\}$").unwrap())
}
