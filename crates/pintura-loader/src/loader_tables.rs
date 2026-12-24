use indexmap::IndexMap;
use std::collections::HashSet;
use std::path::Path;

use pintura_model::csv::{self, CsvRow};
use pintura_model::files::full_path_from;
use pintura_model::markup::Markup;
use pintura_model::model::{
    Paragraph, Run, Table, TableCell, TableColumn, TableMerge, TableRow, TableStyle,
};
use pintura_model::yaml::{LoadError, Node, Origin, SourceFile};

use crate::books::BookRow;
use crate::loader::{PresentationLoader, UNRESOLVED};

struct ViewData {
    view: String,
    values: Vec<Vec<String>>,
    exact: Vec<Vec<Option<String>>>,
    sources: Vec<Vec<Option<(String, String)>>>,
    styles: Vec<Option<String>>,
    indents: Vec<i32>,
}

impl<'a> PresentationLoader<'a> {
    pub(crate) fn load_table(&mut self, stem: &str) -> Result<(), LoadError> {
        if self.tables.contains_key(stem) {
            return Ok(());
        }
        let path = self.root.join("tables").join(format!("{stem}.yaml"));
        let doc = self.file(&path).load("tables")?;
        let mut map = doc.as_map()?;
        let mut origins = IndexMap::new();

        let data_node = map.require("data")?;
        let data = if data_node.is_map() {
            String::new()
        } else {
            data_node.as_string()?
        };
        origins.insert("data".to_string(), data_node.origin());

        let mut view: Option<ViewData> = None;
        let mut csv_rows: Vec<CsvRow> = Vec::new();
        let mut csv_file: Option<SourceFile> = None;

        if data_node.is_map() {
            view = Some(self.read_view_data(&data_node)?);
        } else {
            let csv_path = full_path_from(Path::new(&data), path.parent().unwrap());
            if !self.files.exists(&csv_path) {
                return Err(data_node.error(
                    format!("no CSV at {data}; paths are relative to the file naming them"),
                    None,
                ));
            }
            Self::require_csv(&data_node, &data, &csv_path)?;
            let src = self.file(&csv_path);
            csv_rows = Self::read_table_data(&src)?;
            csv_file = Some(src);
        }

        let values: Vec<Vec<String>> = match &view {
            Some(v) => v.values.clone(),
            None => csv_rows.iter().map(|r| r.fields.clone()).collect(),
        };
        let row_count = values.len() as i32;
        let column_count = values[0].len() as i32;

        let mut style: Option<&TableStyle> = None;
        let mut style_name: Option<String> = None;
        if let Some(style_node) = map.take("style") {
            let s = style_node.as_string()?;
            let found = self.styles.tables.get(&s).ok_or_else(|| {
                style_node.error(
                    if self.styles.tables.is_empty() {
                        format!("unknown table style {s}; the theme has none")
                    } else {
                        let names: Vec<&str> =
                            self.styles.tables.keys().map(String::as_str).collect();
                        format!(
                            "unknown table style {s}; the theme's are {}",
                            names.join(", ")
                        )
                    },
                    None,
                )
            })?;
            origins.insert("style".to_string(), style_node.origin());
            style = Some(found);
            style_name = Some(s);
        }

        let mut header_rows = if view.is_none() { 0 } else { 1 };
        if let Some(header_node) = map.take("header_rows") {
            let count = header_node.as_whole_integer()?;
            if count < 0 || count > row_count {
                return Err(header_node.error(
                    format!("header_rows runs from 0 to the table's {row_count} rows"),
                    None,
                ));
            }
            header_rows = count;
            origins.insert("header_rows".to_string(), header_node.origin());
        }

        let mut columns: Vec<TableColumn> = Vec::new();
        if let Some(columns_node) = map.take("columns") {
            let entries = columns_node.as_list()?;
            if entries.len() as i32 > column_count {
                let source_name = view.as_ref().map(|v| v.view.as_str()).unwrap_or(&data);
                return Err(columns_node.error(
                    format!(
                        "columns lists {} columns, and {source_name} has {column_count}",
                        entries.len()
                    ),
                    None,
                ));
            }
            for entry in entries {
                let mut col = entry.as_map()?;
                let formatted = self.read_table_column(
                    &mut col,
                    &self.styles.styles,
                    &self.styles.formats,
                )?;
                col.done()?;
                columns.push(formatted);
            }
        }

        let mut table_rows: IndexMap<i32, TableRow> = IndexMap::new();
        if let Some(rows_node) = map.take("rows") {
            for (key, value) in rows_node.as_map()?.entries() {
                let number = if key.bytes().all(|b| b.is_ascii_digit()) {
                    key.parse::<i32>().ok().filter(|&n| n >= 1)
                } else {
                    None
                };
                let Some(number) = number else {
                    return Err(value.error(
                        format!(
                            "rows are keyed by row number, from 1 with the header; {key} isn't one"
                        ),
                        None,
                    ));
                };
                Self::row_in_range(&value, number, row_count)?;
                let mut row_map = value.as_map()?;
                let formatting = self.read_table_row(
                    &mut row_map,
                    &self.styles.styles,
                    &self.styles.formats,
                )?;
                row_map.done()?;
                if let Some(row_style) = formatting.formatting.style.as_deref() {
                    if !style
                        .map(|s| s.rows.contains_key(row_style))
                        .unwrap_or(false)
                    {
                        let at = formatting.formatting.origins["style"].clone();
                        return Err(LoadError::new(
                            match style {
                                None => format!(
                                    "row style {row_style} needs a table style; name one with style"
                                ),
                                Some(s) => {
                                    let keys: Vec<&str> =
                                        s.rows.keys().map(String::as_str).collect();
                                    format!(
                                        "unknown row style {row_style}; table style {} has {}",
                                        style_name.as_deref().unwrap_or(""),
                                        Self::and_list(&keys)
                                    )
                                }
                            },
                            at,
                            "tables",
                        ));
                    }
                }
                table_rows.insert(number, formatting);
            }
        }

        let mut cells: Vec<TableCell> = Vec::new();
        if let Some(cells_node) = map.take("cells") {
            let mut seen: HashSet<(i32, i32)> = HashSet::new();
            for entry in cells_node.as_list()? {
                let mut cell_map = entry.as_map()?;
                let formatting = self.read_table_cell(
                    &mut cell_map,
                    &self.styles.styles,
                    &self.styles.formats,
                )?;
                cell_map.done()?;
                Self::row_in_range(&entry, formatting.row, row_count)?;
                Self::column_in_range(&entry, formatting.column, column_count)?;
                if !seen.insert((formatting.row, formatting.column)) {
                    return Err(entry.error(
                        format!(
                            "row {}, column {} is listed more than once in cells",
                            formatting.row, formatting.column
                        ),
                        None,
                    ));
                }
                cells.push(formatting);
            }
        }

        let merges = match map.take("merge") {
            Some(merge_node) => Self::read_merges(&merge_node, &values)?,
            None => Vec::new(),
        };
        map.done()?;

        let paragraphs: Vec<Vec<Vec<Paragraph>>> = match &view {
            None => {
                let context = self.markup();
                let csv_display = csv_file.as_ref().unwrap().display.clone();
                let mut parsed_rows = Vec::with_capacity(csv_rows.len());
                for row in &csv_rows {
                    let mut parsed_cols = Vec::with_capacity(row.fields.len());
                    for field in &row.fields {
                        parsed_cols.push(Markup::parse_str(
                            field,
                            |_| Origin::new(&csv_display, row.line, 1),
                            &context,
                        )?);
                    }
                    parsed_rows.push(parsed_cols);
                }
                parsed_rows
            }
            Some(v) => {
                let origin = data_node.origin();
                let p_rows = values
                    .iter()
                    .map(|row| {
                        row.iter()
                            .map(|value| {
                                vec![Paragraph {
                                    runs: if value.is_empty() {
                                        Vec::new()
                                    } else {
                                        vec![Run {
                                            text: value.clone(),
                                            origin: origin.clone(),
                                            ..Default::default()
                                        }]
                                    },
                                    origin: origin.clone(),
                                    ..Default::default()
                                }]
                            })
                            .collect()
                    })
                    .collect();

                for (row_idx, role_opt) in v.styles.iter().enumerate() {
                    let Some(role) = role_opt.as_deref() else {
                        continue;
                    };
                    if !style.map(|s| s.rows.contains_key(role)).unwrap_or(false) {
                        continue;
                    }
                    let row_num = (row_idx + 1) as i32;
                    if let Some(written) = table_rows.get_mut(&row_num) {
                        if written.formatting.style.is_none() {
                            written.formatting.style = Some(role.to_string());
                            written
                                .formatting
                                .origins
                                .insert("style".to_string(), origin.clone());
                        }
                    } else {
                        let mut tr = TableRow::default();
                        tr.formatting.style = Some(role.to_string());
                        tr.formatting
                            .origins
                            .insert("style".to_string(), origin.clone());
                        table_rows.insert(row_num, tr);
                    }
                }
                p_rows
            }
        };

        let (view_name, exact, sources, indents) = match view {
            Some(v) => (Some(v.view), Some(v.exact), Some(v.sources), Some(v.indents)),
            None => (None, None, None, None),
        };

        self.tables.insert(
            stem.to_string(),
            Table {
                id: stem.to_string(),
                style: style_name,
                data,
                view: view_name,
                header_rows,
                columns,
                rows: table_rows,
                cells,
                merges,
                values,
                exact,
                sources,
                indents,
                paragraphs,
                origin: doc.origin(),
                origins,
            },
        );
        Ok(())
    }

    fn read_view_data(&self, node: &Node) -> Result<ViewData, LoadError> {
        let mut map = node.with_topic("books").as_map()?;
        let view_node = map.require("view")?;
        let text = view_node.as_string()?;
        let Some((id, view_id)) = text.split_once("::") else {
            return Err(view_node.error(
                format!("write the view after its book's id, such as acme::{text}"),
                None,
            ));
        };
        let book = self
            .find_book(id)
            .ok_or_else(|| view_node.error(self.unknown_book(id), None))?;
        let corner = match map.take("label") {
            Some(n) => n.as_string()?,
            None => String::new(),
        };
        let lines_node = map.take("lines");
        let columns_node = map.take("columns");
        map.done()?;

        let view = self.reader.view(&book.root, view_id).map_err(|err| {
            view_node.error(
                format!("view {view_id} can't be read from book {id}: {err}"),
                None,
            )
        })?;

        let is_git = self.files.git_tree().is_some();
        let mut columns: Vec<Option<usize>> = Vec::new();
        let mut headers: Vec<String> = Vec::new();
        if let Some(cols_node) = &columns_node {
            for entry in cols_node.as_list()? {
                let mut col_node = entry.clone();
                let mut label: Option<String> = None;
                if entry.is_map() {
                    let mut col_map = entry.as_map()?;
                    col_node = col_map.require("column")?;
                    label = Some(col_map.require("label")?.as_string()?);
                    col_map.done()?;
                }
                let name = col_node.as_string()?;
                let index = view
                    .columns
                    .iter()
                    .position(|c| c.name == name || c.label == name);
                if index.is_none() && !is_git {
                    let labels: Vec<&str> =
                        view.columns.iter().map(|c| c.label.as_str()).collect();
                    return Err(col_node.error(
                        format!(
                            "view {view_id} has no column {name}; its columns are {}",
                            Self::and_list(&labels)
                        ),
                        None,
                    ));
                }
                columns.push(index);
                headers.push(match label {
                    Some(l) => l,
                    None => match index {
                        Some(idx) => view.columns[idx].label.clone(),
                        None => name,
                    },
                });
            }
        } else {
            for (idx, col) in view.columns.iter().enumerate() {
                columns.push(Some(idx));
                headers.push(col.label.clone());
            }
        }

        let mut rows: Vec<BookRow> = Vec::new();
        if let Some(lines_n) = &lines_node {
            for entry in lines_n.as_list()? {
                let mut line_node = entry.clone();
                let mut label: Option<String> = None;
                if entry.is_map() {
                    let mut line_map = entry.as_map()?;
                    line_node = line_map.require("line")?;
                    label = Some(line_map.require("label")?.as_string()?);
                    line_map.done()?;
                }
                let name = line_node.as_string()?;
                let suffix = format!(".{name}");
                let mut seen_names = HashSet::new();
                let mut matches: Vec<BookRow> = Vec::new();
                for row in &view.rows {
                    let Some(row_name) = row.name.as_deref() else {
                        continue;
                    };
                    if (row_name == name || row_name.ends_with(&suffix))
                        && seen_names.insert(row_name)
                    {
                        matches.push(row.clone());
                    }
                }
                match matches.len() {
                    1 => {
                        let mut matched = matches.into_iter().next().unwrap();
                        if let Some(l) = label {
                            matched.label = Some(l);
                        }
                        rows.push(matched);
                    }
                    0 if is_git => {
                        rows.push(BookRow {
                            name: None,
                            label: Some(label.unwrap_or(name)),
                            kind: "fact".to_string(),
                            style: None,
                            indent: 0,
                            exact: None,
                            display: Some(vec![UNRESOLVED.to_string(); view.columns.len()]),
                            cells: None,
                        });
                    }
                    0 => {
                        return Err(line_node.error(
                            format!("view {view_id} shows no line {name}"),
                            None,
                        ));
                    }
                    _ => {
                        let names: Vec<&str> =
                            matches.iter().filter_map(|r| r.name.as_deref()).collect();
                        return Err(line_node.error(
                            format!(
                                "{name} is {} in view {view_id}; name the one you mean in full",
                                Self::and_list(&names)
                            ),
                            None,
                        ));
                    }
                }
            }
        } else {
            rows.extend(view.rows.iter().filter(|r| r.kind != "spacer").cloned());
        }

        let mut first_val_row = vec![corner];
        first_val_row.extend(headers);
        let mut values = vec![first_val_row];

        let mut first_exact = vec![None];
        first_exact.extend(std::iter::repeat_n(None, columns.len()));
        let mut exact = vec![first_exact];

        let mut first_sources = vec![None];
        first_sources.extend(std::iter::repeat_n(None, columns.len()));
        let mut sources = vec![first_sources];

        let mut roles: Vec<Option<String>> = vec![None];
        let mut indents: Vec<i32> = vec![0];

        for row in rows {
            let mut val_row = Vec::with_capacity(1 + columns.len());
            val_row.push(row.label.clone().unwrap_or_default());
            let mut ex_row = Vec::with_capacity(1 + columns.len());
            ex_row.push(None);
            let mut src_row = Vec::with_capacity(1 + columns.len());
            src_row.push(None);

            for &col_opt in &columns {
                match col_opt {
                    None => {
                        val_row.push(UNRESOLVED.to_string());
                        ex_row.push(None);
                        src_row.push(None);
                    }
                    Some(col) => {
                        let disp = row
                            .display
                            .as_ref()
                            .and_then(|d| d.get(col))
                            .cloned()
                            .unwrap_or_default();
                        val_row.push(disp);

                        let ex = row.exact.as_ref().and_then(|e| e.get(col)).cloned().flatten();
                        ex_row.push(ex);

                        let src = if let Some(cells) = &row.cells {
                            cells
                                .get(col)
                                .map(|c| (c.line.clone(), c.column.clone()))
                        } else {
                            row.name.as_ref().and_then(|rname| {
                                view.columns
                                    .get(col)
                                    .map(|vc| (rname.clone(), vc.name.clone()))
                            })
                        };
                        src_row.push(src);
                    }
                }
            }

            values.push(val_row);
            exact.push(ex_row);
            sources.push(src_row);
            roles.push(row.style);
            indents.push(row.indent);
        }

        Ok(ViewData {
            view: text,
            values,
            exact,
            sources,
            styles: roles,
            indents,
        })
    }

    fn read_table_data(file: &SourceFile) -> Result<Vec<CsvRow>, LoadError> {
        let error = |line: usize, problem: &str| {
            LoadError::new(problem, Origin::new(&file.display, line, 1), "tables")
        };
        let text = file.read_text("tables")?;
        let rows = csv::parse(&text, error)?;
        if rows.is_empty() {
            return Err(error(1, "a table's CSV needs at least one row"));
        }
        let width = rows[0].fields.len();
        for row in rows.iter().skip(1) {
            if row.fields.len() != width {
                return Err(error(
                    row.line,
                    &format!(
                        "the row has {} cells and the first row {width}; leave a cell empty rather than out",
                        row.fields.len()
                    ),
                ));
            }
        }
        Ok(rows)
    }

    fn read_merges(node: &Node, values: &[Vec<String>]) -> Result<Vec<TableMerge>, LoadError> {
        let mut merges: Vec<TableMerge> = Vec::new();
        for entry in node.as_list()? {
            let mut map = entry.as_map()?;
            let row = map.require("row")?.as_whole_integer()?;
            let column = map.require("column")?.as_whole_integer()?;
            let rows = match map.take("rows") {
                Some(n) => Self::at_least_one(&n)?,
                None => 1,
            };
            let columns = match map.take("columns") {
                Some(n) => Self::at_least_one(&n)?,
                None => 1,
            };
            map.done()?;

            Self::row_in_range(&entry, row + rows - 1, values.len() as i32)?;
            Self::column_in_range(&entry, column + columns - 1, values[0].len() as i32)?;

            let merge = TableMerge {
                row,
                column,
                rows,
                columns,
                origin: entry.origin(),
            };
            if let Some(overlapped) = merges.iter().find(|other| {
                other.row < row + rows
                    && row < other.row + other.rows
                    && other.column < column + columns
                    && column < other.column + other.columns
            }) {
                return Err(entry.error(
                    format!(
                        "this merge overlaps the one from row {}, column {}",
                        overlapped.row, overlapped.column
                    ),
                    None,
                ));
            }
            for covered in row..(row + rows) {
                for across in column..(column + columns) {
                    let value = &values[(covered - 1) as usize][(across - 1) as usize];
                    if (covered, across) != (row, column) && !value.is_empty() {
                        return Err(entry.error(
                            format!(
                                "the merge covers row {covered}, column {across}, which holds {value}; a merge shows its first cell, so leave the rest empty in the CSV"
                            ),
                            None,
                        ));
                    }
                }
            }
            merges.push(merge);
        }
        Ok(merges)
    }

    fn at_least_one(node: &Node) -> Result<i32, LoadError> {
        let count = node.as_whole_integer()?;
        if count >= 1 {
            Ok(count)
        } else {
            Err(node.error(format!("{} must be 1 or more", node.name()), None))
        }
    }

    fn row_in_range(node: &Node, row: i32, rows: i32) -> Result<(), LoadError> {
        if row < 1 || row > rows {
            return Err(node.error(
                format!(
                    "row {row} is past the table's {rows} rows; rows are numbered from 1, header included"
                ),
                None,
            ));
        }
        Ok(())
    }

    fn column_in_range(node: &Node, column: i32, columns: i32) -> Result<(), LoadError> {
        if column < 1 || column > columns {
            return Err(node.error(
                format!(
                    "column {column} is past the table's {columns} columns; columns are numbered from 1"
                ),
                None,
            ));
        }
        Ok(())
    }
}
