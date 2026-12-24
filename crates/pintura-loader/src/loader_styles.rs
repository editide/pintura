use indexmap::IndexMap;
use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use pintura_model::colors::{Color, THEME_COLORS};
use pintura_model::model::{
    ChartProperties, Level, NumberFormat, Placeholder, Shadow, Stroke, StyleShape, StyleSheet,
    TableCell, TableColumn, TableFormatting, TableRow, TableStyle, TextProperties, Theme,
    ThemeChecks,
};
use pintura_model::theme_fonts;
use pintura_model::yaml::{LoadError, MapNode, Node, ScalarStyle, SourceFile, YamlNode};

use crate::loader::PresentationLoader;

impl<'a> PresentationLoader<'a> {
    pub(crate) fn load_theme(&mut self, theme_root: &Path) -> Result<Theme, LoadError> {
        let doc = self.file(&theme_root.join("theme.yaml")).load("themes")?;
        let mut map = doc.as_map()?;
        let mut origins = IndexMap::new();

        let name = map.require("name")?.as_string()?;
        let mut colors = IndexMap::new();
        let mut color_map = map.require("colors")?.as_map()?;
        for key in THEME_COLORS {
            let value = color_map.take(key).ok_or_else(|| {
                color_map.node().error(
                    format!("colors needs all twelve theme colors, and {key} is missing"),
                    Some("colors"),
                )
            })?;
            let color_str = value.as_string()?;
            let color =
                Color::parse(&color_str, |_| false, |p| value.error(p, Some("colors")))?;
            let Some(hex) = color.hex else {
                return Err(value.error(
                    format!("theme color {key} must be a hex value such as \"#1F4E79\""),
                    Some("colors"),
                ));
            };
            colors.insert(key.to_string(), hex);
            origins.insert(format!("colors.{key}"), value.origin());
        }
        color_map.done()?;

        if let Some(named_node) = map.take("named_colors") {
            for (key, value) in named_node.as_map()?.entries() {
                if THEME_COLORS.contains(&key.as_str()) || key == "none" {
                    return Err(value.error(format!("{key} is already a color name"), Some("colors")));
                }
                let val_str = value.as_string()?;
                let color =
                    Color::parse(&val_str, |_| false, |p| value.error(p, Some("colors")))?;
                if color.is_none() {
                    return Err(value.error(
                        format!("named color {key} can't be none"),
                        Some("colors"),
                    ));
                }
                self.named_colors.insert(key.clone(), color);
                origins.insert(format!("named_colors.{key}"), value.origin());
            }
        }

        let mut fonts = IndexMap::new();
        let mut font_map = map.require("fonts")?.as_map()?;
        for key in ["heading", "body"] {
            let value = font_map.require(key)?;
            fonts.insert(key.to_string(), value.as_string()?);
            origins.insert(format!("fonts.{key}"), value.origin());
        }
        font_map.done()?;

        self.styles = self.load_styles(&theme_root.join("styles.yaml"))?;

        let mut background = Color::theme("light1");
        if let Some(background_node) = map.take("background") {
            background = self.read_color(&background_node, false)?;
            origins.insert("background".to_string(), background_node.origin());
        }

        let (areas, _) = Self::read_areas(map.take("areas").as_ref(), &IndexMap::new())?;
        let mut title: Option<Placeholder> = None;
        if let Some(title_node) = map.take("title") {
            if title_node.is_none() {
                return Err(title_node.error(
                    "the theme's title can't be none; remove it on a layout with title: none",
                    None,
                ));
            }
            let ph = self.read_placeholder(&title_node, &areas, false)?;
            Self::require_frame(&ph, &title_node)?;
            title = Some(ph);
        }
        let placeholders =
            self.read_placeholders(map.take("placeholders").as_ref(), &areas, None)?;
        let checks = Self::read_checks(map.take("checks").as_ref())?;
        map.done()?;

        let mut layouts = IndexMap::new();
        let layout_folder = theme_root.join("layouts");
        let mut layout_paths = self.files.files(&layout_folder, "*.yaml");
        layout_paths.sort();
        for path in layout_paths {
            let layout =
                self.load_layout(Path::new(&path), &areas, title.as_ref(), &placeholders)?;
            layouts.insert(layout.id.clone(), layout);
        }

        let faces = theme_fonts::read(&theme_root.join("fonts"), Some(self.files.as_ref()));
        let display = SourceFile::for_path(
            theme_root,
            &self.display_base,
            Some(Arc::clone(&self.files)),
        )
        .display;

        Ok(Theme {
            name,
            colors,
            named_colors: self.named_colors.clone(),
            fonts,
            faces,
            background,
            title,
            placeholders,
            areas,
            styles: self.styles.clone(),
            layouts,
            checks,
            root: theme_root.to_string_lossy().into_owned(),
            display,
            origins,
        })
    }

    fn read_checks(node: Option<&Node>) -> Result<ThemeChecks, LoadError> {
        let Some(node) = node else {
            return Ok(ThemeChecks::default());
        };
        let mut map = node.with_topic("checks").as_map()?;
        let shrink = if let Some(shrink_node) = map.take("shrink") {
            let val = shrink_node.as_number()?;
            if val > 0.0 && val <= 100.0 {
                Some(val)
            } else {
                return Err(shrink_node.error("shrink is a percent, more than 0 and at most 100", None));
            }
        } else {
            None
        };
        map.done()?;
        Ok(ThemeChecks { shrink })
    }

    fn load_styles(&self, path: &Path) -> Result<StyleSheet, LoadError> {
        let doc = self.file(path).load("styles")?;
        let mut map = doc.as_map()?;
        let mut origins = IndexMap::new();

        let mut text = TextProperties::default();
        let mut levels: IndexMap<i32, Level> = IndexMap::new();
        let mut text_map = map.require("text")?.as_map()?;
        self.read_text_properties(&mut text_map, &mut text, &TextProperties::ALL)?;
        if let Some(levels_node) = text_map.take("levels") {
            for (key, value) in levels_node.as_map()?.entries() {
                let number = key.parse::<i32>().ok().filter(|&n| n == (levels.len() as i32) + 1);
                let Some(number) = number else {
                    return Err(
                        value.error("levels are numbered 1, 2, 3, and so on, in order", None)
                    );
                };
                levels.insert(number, self.read_level(&value, true)?);
            }
        }
        text_map.done()?;
        for required in ["font", "size", "color"] {
            if !text.origins.contains_key(required) {
                return Err(text_map.node().error(
                    format!("text needs {required}: every default is in the theme"),
                    None,
                ));
            }
        }

        let mut shape_text = TextProperties::default();
        if let Some(shape_text_node) = map.take("shape_text") {
            let mut shape_text_map = shape_text_node.as_map()?;
            self.read_text_properties(&mut shape_text_map, &mut shape_text, &TextProperties::ALL)?;
            shape_text_map.done()?;
        }

        let mut shape_fill: Option<Color> = None;
        let mut shape_stroke: Option<Stroke> = None;
        let mut shape_shadow: Option<Shadow> = None;
        if let Some(shape_node) = map.take("shape") {
            let mut shape_map = shape_node.as_map()?;
            if let Some(fill) = shape_map.take("fill") {
                shape_fill = Some(self.read_color(&fill, true)?);
                origins.insert("shape.fill".to_string(), fill.origin());
            }
            if let Some(stroke) = shape_map.take("stroke") {
                shape_stroke = Some(self.read_stroke(&stroke)?);
            }
            if let Some(shadow) = shape_map.take("shadow") {
                shape_shadow = Some(self.read_shadow(&shadow)?);
            }
            shape_map.done()?;
        }

        let mut picture_fit: Option<String> = None;
        if let Some(picture_node) = map.take("picture") {
            let mut picture_map = picture_node.as_map()?;
            if let Some(fit) = picture_map.take("fit") {
                picture_fit = Some(fit.as_choice(&["contain", "cover", "stretch"])?);
                origins.insert("picture.fit".to_string(), fit.origin());
            }
            picture_map.done()?;
        }

        let mut line_stroke: Option<Stroke> = None;
        if let Some(line_node) = map.take("line") {
            let mut line_map = line_node.as_map()?;
            if let Some(stroke) = line_map.take("stroke") {
                line_stroke = Some(self.read_stroke(&stroke)?);
            }
            line_map.done()?;
        }

        let mut named: IndexMap<String, TextProperties> = IndexMap::new();
        let mut style_levels: IndexMap<String, IndexMap<i32, Level>> = IndexMap::new();
        let mut style_shapes: IndexMap<String, StyleShape> = IndexMap::new();
        if let Some(styles_node) = map.take("styles") {
            for (key, value) in styles_node.as_map()?.entries() {
                let mut properties = TextProperties::default();
                let mut style_map = value.as_map()?;
                self.read_text_properties(&mut style_map, &mut properties, &TextProperties::NAMED)?;

                let mut shape_origins = IndexMap::new();
                let mut take_shape = |shape_key: &str| -> Option<Node> {
                    let found = style_map.take(shape_key);
                    if let Some(ref f) = found {
                        shape_origins.insert(shape_key.to_string(), f.origin());
                    }
                    found
                };
                let fill = match take_shape("fill") {
                    Some(n) => Some(self.read_color(&n, true)?),
                    None => None,
                };
                let stroke = match take_shape("stroke") {
                    Some(n) => Some(self.read_stroke(&n)?),
                    None => None,
                };
                let shadow = match take_shape("shadow") {
                    Some(n) => Some(self.read_shadow(&n)?),
                    None => None,
                };
                let opacity = match take_shape("opacity") {
                    Some(n) => Some(Self::read_opacity(&n)?),
                    None => None,
                };
                let look = StyleShape {
                    fill,
                    stroke,
                    shadow,
                    opacity,
                    origins: shape_origins,
                };
                if !look.origins.is_empty() {
                    style_shapes.insert(key.clone(), look);
                }

                if let Some(style_levels_node) = style_map.take("levels") {
                    let mut own = IndexMap::new();
                    for (number, level_node) in style_levels_node.as_map()?.entries() {
                        let level = number.parse::<i32>().ok().filter(|l| levels.contains_key(l));
                        let Some(level) = level else {
                            return Err(level_node.error(
                                if levels.is_empty() {
                                    "the theme's text has no levels for a style to change".to_string()
                                } else {
                                    format!("the theme's text has levels 1 to {}", levels.len())
                                },
                                None,
                            ));
                        };
                        own.insert(level, self.read_level(&level_node, false)?);
                    }
                    style_levels.insert(key.clone(), own);
                }
                style_map.done()?;
                named.insert(key.clone(), properties);
                origins.insert(format!("styles.{key}"), value.origin());
            }
        }

        let mut formats: IndexMap<String, NumberFormat> = IndexMap::new();
        if let Some(formats_node) = map.take("formats") {
            for (key, value) in formats_node.as_map()?.entries() {
                formats.insert(key.clone(), Self::read_format(&value, &named)?);
                origins.insert(format!("formats.{key}"), value.origin());
            }
        }

        let mut chart = ChartProperties::default();
        if let Some(chart_node) = map.take("chart") {
            let mut chart_map = chart_node.with_topic("charts").as_map()?;
            self.read_chart_properties(&mut chart_map, &mut chart, &formats)?;
            chart_map.done()?;
        }
        let mut chart_styles: IndexMap<String, ChartProperties> = IndexMap::new();
        if let Some(charts_node) = map.take("charts") {
            for (key, value) in charts_node.with_topic("charts").as_map()?.entries() {
                let mut style_map = value.as_map()?;
                let mut props = ChartProperties::default();
                self.read_chart_properties(&mut style_map, &mut props, &formats)?;
                style_map.done()?;
                chart_styles.insert(key.clone(), props);
                origins.insert(format!("charts.{key}"), value.origin());
            }
        }

        let mut table_styles: IndexMap<String, TableStyle> = IndexMap::new();
        if let Some(tables_node) = map.take("tables") {
            for (key, value) in tables_node.with_topic("tables").as_map()?.entries() {
                table_styles.insert(key.clone(), self.read_table_style(&value, &named)?);
                origins.insert(format!("tables.{key}"), value.origin());
            }
        }
        map.done()?;

        Ok(StyleSheet {
            text,
            levels,
            shape_text,
            shape_fill,
            shape_stroke,
            shape_shadow,
            picture_fit,
            line_stroke,
            styles: named,
            style_shapes,
            style_levels,
            formats,
            chart,
            charts: chart_styles,
            tables: table_styles,
            origins,
        })
    }

    fn read_table_style(
        &self,
        node: &Node,
        named: &IndexMap<String, TextProperties>,
    ) -> Result<TableStyle, LoadError> {
        let mut rows = IndexMap::new();
        let mut banded: Option<Color> = None;
        let mut indent: Option<f64> = None;
        let mut origins = IndexMap::new();
        for (key, value) in node.as_map()?.entries() {
            if key == "banded" {
                banded = Some(self.read_color(&value, false)?);
                origins.insert("banded".to_string(), value.origin());
                continue;
            }
            if key == "indent" {
                let step = value.as_number()?;
                if step < 0.0 {
                    return Err(value.error(
                        "indent is how far in a view row's label sits per step, 0 or more",
                        None,
                    ));
                }
                indent = Some(step);
                origins.insert("indent".to_string(), value.origin());
                continue;
            }
            let mut map = value.as_map()?;
            rows.insert(
                key,
                self.read_table_formatting(&mut map, "row style", named, None)?,
            );
            map.done()?;
        }
        Ok(TableStyle {
            rows,
            banded,
            indent,
            origins,
        })
    }

    pub(crate) fn read_table_formatting(
        &self,
        map: &mut MapNode,
        what: &str,
        named: &IndexMap<String, TextProperties>,
        formats: Option<&IndexMap<String, NumberFormat>>,
    ) -> Result<TableFormatting, LoadError> {
        let mut origins = IndexMap::new();
        let mut style: Option<String> = None;
        if what != "row style" {
            if let Some(style_node) = map.take("style") {
                origins.insert("style".to_string(), style_node.origin());
                let s = style_node.as_string()?;
                if what != "row" && !named.contains_key(&s) {
                    return Err(style_node.error(format!("unknown style {s}"), Some("styles")));
                }
                style = Some(s);
            }
        }
        let mut format: Option<String> = None;
        if let Some(formats_map) = formats {
            if let Some(format_node) = map.take("format") {
                origins.insert("format".to_string(), format_node.origin());
                let f = format_node.as_string()?;
                if !formats_map.contains_key(&f) {
                    return Err(format_node.error(
                        if formats_map.is_empty() {
                            format!("unknown format {f}; the theme has none")
                        } else {
                            let names: Vec<&str> = formats_map.keys().map(String::as_str).collect();
                            format!(
                                "unknown format {f}; the theme's formats are {}",
                                names.join(", ")
                            )
                        },
                        Some("styles"),
                    ));
                }
                format = Some(f);
            }
        }
        let fill = if what != "column" {
            if let Some(fill_node) = map.take("fill") {
                origins.insert("fill".to_string(), fill_node.origin());
                Some(self.read_color(&fill_node, true)?)
            } else {
                None
            }
        } else {
            None
        };
        let across = what != "column";
        let down = what == "column" || what == "cell";
        let border_top = if across {
            if let Some(top_node) = map.take("border_top") {
                origins.insert("border_top".to_string(), top_node.origin());
                Some(self.read_stroke(&top_node)?)
            } else {
                None
            }
        } else {
            None
        };
        let border_bottom = if across {
            if let Some(bottom_node) = map.take("border_bottom") {
                origins.insert("border_bottom".to_string(), bottom_node.origin());
                Some(self.read_stroke(&bottom_node)?)
            } else {
                None
            }
        } else {
            None
        };
        let border_left = if down {
            if let Some(left_node) = map.take("border_left") {
                origins.insert("border_left".to_string(), left_node.origin());
                Some(self.read_stroke(&left_node)?)
            } else {
                None
            }
        } else {
            None
        };
        let border_right = if down {
            if let Some(right_node) = map.take("border_right") {
                origins.insert("border_right".to_string(), right_node.origin());
                Some(self.read_stroke(&right_node)?)
            } else {
                None
            }
        } else {
            None
        };
        let mut properties = TextProperties::default();
        self.read_text_properties(map, &mut properties, &TableFormatting::TEXT)?;
        Ok(TableFormatting {
            style,
            format,
            fill,
            border_top,
            border_bottom,
            border_left,
            border_right,
            properties,
            origin: map.origin(),
            origins,
        })
    }

    pub(crate) fn read_table_column(
        &self,
        map: &mut MapNode,
        named: &IndexMap<String, TextProperties>,
        formats: &IndexMap<String, NumberFormat>,
    ) -> Result<TableColumn, LoadError> {
        let mut formatting = self.read_table_formatting(map, "column", named, Some(formats))?;
        let width = if let Some(w_node) = map.take("width") {
            formatting.origins.insert("width".to_string(), w_node.origin());
            Some(Self::positive(&w_node)?)
        } else {
            None
        };
        Ok(TableColumn { width, formatting })
    }

    pub(crate) fn read_table_row(
        &self,
        map: &mut MapNode,
        named: &IndexMap<String, TextProperties>,
        formats: &IndexMap<String, NumberFormat>,
    ) -> Result<TableRow, LoadError> {
        let mut formatting = self.read_table_formatting(map, "row", named, Some(formats))?;
        let height = if let Some(h_node) = map.take("height") {
            formatting.origins.insert("height".to_string(), h_node.origin());
            Some(Self::positive(&h_node)?)
        } else {
            None
        };
        Ok(TableRow { height, formatting })
    }

    pub(crate) fn read_table_cell(
        &self,
        map: &mut MapNode,
        named: &IndexMap<String, TextProperties>,
        formats: &IndexMap<String, NumberFormat>,
    ) -> Result<TableCell, LoadError> {
        let formatting = self.read_table_formatting(map, "cell", named, Some(formats))?;
        let row = map.require("row")?.as_whole_integer()?;
        let column = map.require("column")?.as_whole_integer()?;
        Ok(TableCell {
            row,
            column,
            formatting,
        })
    }

    fn read_level(&self, node: &Node, text: bool) -> Result<Level, LoadError> {
        let mut map = node.as_map()?;
        let mut origins = IndexMap::new();
        let bullet = if let Some(n) = map.take("bullet") {
            origins.insert("bullet".to_string(), n.origin());
            Some(n.as_string()?)
        } else {
            None
        };
        let bullet_color = if let Some(n) = map.take("bullet_color") {
            origins.insert("bullet_color".to_string(), n.origin());
            Some(self.read_color(&n, false)?)
        } else {
            None
        };
        let bullet_size = if let Some(n) = map.take("bullet_size") {
            origins.insert("bullet_size".to_string(), n.origin());
            Some(Self::positive(&n)?)
        } else {
            None
        };
        let indent = if let Some(n) = map.take("indent") {
            origins.insert("indent".to_string(), n.origin());
            Some(n.as_number()?)
        } else {
            None
        };
        let hanging = if let Some(n) = map.take("hanging") {
            origins.insert("hanging".to_string(), n.origin());
            let val = n.as_number()?;
            if val < 0.0 {
                return Err(n.error(
                    "hanging is how far the bullet sits left of the text, 0 or more",
                    None,
                ));
            }
            Some(val)
        } else {
            None
        };
        let mut properties = TextProperties::default();
        if text {
            let mut allowed = Vec::with_capacity(
                TextProperties::CHARACTER.len() + TextProperties::PARAGRAPH.len(),
            );
            allowed.extend_from_slice(&TextProperties::CHARACTER);
            allowed.extend_from_slice(&TextProperties::PARAGRAPH);
            self.read_text_properties(&mut map, &mut properties, &allowed)?;
        }
        map.done()?;
        Ok(Level {
            bullet,
            bullet_color,
            bullet_size,
            indent,
            hanging,
            properties,
            origins,
        })
    }

    fn read_format(
        node: &Node,
        named: &IndexMap<String, TextProperties>,
    ) -> Result<NumberFormat, LoadError> {
        let mut map = node.as_map()?;
        if let Some(date) = map.take("date") {
            let pattern = date.as_string()?;
            if !pattern.chars().any(|c| matches!(c, 'Y' | 'M' | 'D')) {
                return Err(date.error(
                    "a date pattern spells a date with YYYY, YY, MMMM, MMM, MM, M, DD, or D",
                    None,
                ));
            }
            for (other, other_node) in map.entries() {
                if other != "date" {
                    return Err(other_node.error(
                        format!("a date format takes only date, not {other}"),
                        None,
                    ));
                }
            }
            return Ok(NumberFormat {
                date: Some(pattern),
                ..Default::default()
            });
        }
        let negative_style = match map.take("negative_style") {
            Some(n) => Some(n.as_string()?),
            None => None,
        };
        if let Some(ref style) = negative_style {
            if !named.contains_key(style) {
                return Err(map.node().error(format!("unknown style {style}"), None));
            }
        }
        let scale = match map.take("scale") {
            Some(n) => Some(n.as_number()?),
            None => None,
        };
        let decimals = match map.take("decimals") {
            Some(n) => Some(n.as_integer(0, 15)?),
            None => None,
        };
        let separator = match map.take("separator") {
            Some(n) => Some(Self::read_separator(&n)?),
            None => None,
        };
        let decimal = match map.take("decimal") {
            Some(n) => Some(n.as_string()?),
            None => None,
        };
        let prefix = match map.take("prefix") {
            Some(n) => Some(n.as_string()?),
            None => None,
        };
        let suffix = match map.take("suffix") {
            Some(n) => Some(n.as_string()?),
            None => None,
        };
        let negative = match map.take("negative") {
            Some(n) => Some(n.as_choice(&["parentheses", "minus"])?),
            None => None,
        };
        map.done()?;
        Ok(NumberFormat {
            scale,
            decimals,
            separator,
            decimal,
            prefix,
            suffix,
            negative,
            negative_style,
            date: None,
        })
    }

    fn read_separator(node: &Node) -> Result<String, LoadError> {
        if let YamlNode::Scalar {
            value,
            style: ScalarStyle::Plain,
            ..
        } = &node.yaml
        {
            if value == "true" {
                return Ok(",".to_string());
            }
            if value == "false" {
                return Ok(String::new());
            }
        }
        node.as_string()
    }

    pub(crate) fn read_opacity(node: &Node) -> Result<f64, LoadError> {
        let val = node.as_number()?;
        if (0.0..=100.0).contains(&val) {
            Ok(val)
        } else {
            Err(node.error("opacity runs from 0 to 100", Some("colors")))
        }
    }

    pub(crate) fn read_stroke(&self, node: &Node) -> Result<Stroke, LoadError> {
        let mut stroke = Stroke::default();
        if node.is_none() {
            stroke.none = Some(true);
            stroke.origins.insert("none".to_string(), node.origin());
            return Ok(stroke);
        }
        let mut map = node.as_map()?;
        if let Some(color) = map.take("color") {
            stroke.color = Some(self.read_color(&color, false)?);
            stroke.origins.insert("color".to_string(), color.origin());
        }
        if let Some(width) = map.take("width") {
            let points = width.as_number()?;
            if points < 0.0 {
                return Err(width.error(format!("{} must be 0 or more", width.name()), None));
            }
            stroke.width = Some(points);
            stroke.origins.insert("width".to_string(), width.origin());
        }
        if let Some(dash) = map.take("dash") {
            stroke.dash = Some(dash.as_choice(&["solid", "dash", "dot"])?);
            stroke.origins.insert("dash".to_string(), dash.origin());
        }
        map.done()?;
        Ok(stroke)
    }

    pub(crate) fn read_shadow(&self, node: &Node) -> Result<Shadow, LoadError> {
        let mut shadow = Shadow::default();
        if node.is_none() {
            shadow.none = Some(true);
            shadow.origins.insert("none".to_string(), node.origin());
            return Ok(shadow);
        }
        let mut map = node.as_map()?;
        if let Some(color) = map.take("color") {
            shadow.color = Some(self.read_color(&color, false)?);
            shadow.origins.insert("color".to_string(), color.origin());
        }
        if let Some(opacity) = map.take("opacity") {
            shadow.opacity = Some(Self::read_opacity(&opacity)?);
            shadow.origins.insert("opacity".to_string(), opacity.origin());
        }
        for key in ["blur", "distance"] {
            if let Some(points) = map.take(key) {
                shadow.origins.insert(key.to_string(), points.origin());
                let value = points.as_number()?;
                if value < 0.0 {
                    return Err(points.error(format!("{} must be 0 or more", points.name()), None));
                }
                if key == "blur" {
                    shadow.blur = Some(value);
                } else {
                    shadow.distance = Some(value);
                }
            }
        }
        if let Some(angle) = map.take("angle") {
            let degrees = angle.as_number()?;
            if !(0.0..360.0).contains(&degrees) {
                return Err(angle.error(
                    format!("{} must be 0 or more and under 360", angle.name()),
                    None,
                ));
            }
            shadow.angle = Some(degrees);
            shadow.origins.insert("angle".to_string(), angle.origin());
        }
        map.done()?;
        Ok(shadow)
    }

    pub(crate) fn read_text_properties(
        &self,
        map: &mut MapNode,
        target: &mut TextProperties,
        allowed: &[&str],
    ) -> Result<(), LoadError> {
        let allowed_set: HashSet<&str> = allowed.iter().copied().collect();
        for key in allowed {
            let _ = &allowed_set;
            let Some(node) = map.take(key) else {
                continue;
            };
            match *key {
                "font" => target.font = Some(node.as_string()?),
                "size" => target.size = Some(Self::positive(&node)?),
                "color" => target.color = Some(self.read_color(&node, false)?),
                "bold" => target.bold = Some(node.as_boolean()?),
                "italic" => target.italic = Some(node.as_boolean()?),
                "underline" => target.underline = Some(node.as_boolean()?),
                "align" => {
                    target.align = Some(node.as_choice(&["left", "center", "right", "justify"])?)
                }
                "valign" => target.valign = Some(node.as_choice(&["top", "middle", "bottom"])?),
                "space_before" => target.space_before = Some(node.as_number()?),
                "space_after" => target.space_after = Some(node.as_number()?),
                "line_spacing" => target.line_spacing = Some(Self::positive(&node)?),
                "insets" => {
                    target.insets =
                        Some(node.as_numbers(4, "[left, top, right, bottom] in points")?)
                }
                "fit" => target.fit = Some(node.as_choice(&["none", "grow", "shrink"])?),
                "wrap" => target.wrap = Some(node.as_boolean()?),
                "columns" => {
                    let cols = node.as_whole_integer()?;
                    if cols < 1 {
                        return Err(node.error("columns must be 1 or more", None));
                    }
                    target.columns = Some(cols);
                }
                _ => {}
            }
            target.origins.insert((*key).to_string(), node.origin());
        }
        Ok(())
    }

    pub(crate) fn positive(node: &Node) -> Result<f64, LoadError> {
        let value = node.as_number()?;
        if value > 0.0 {
            Ok(value)
        } else {
            Err(node.error(format!("{} must be more than 0", node.name()), None))
        }
    }
}
