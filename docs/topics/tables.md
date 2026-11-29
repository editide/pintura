# tables

A table is a file in `tables/`, placed on a slide with `table: <stem>`, with its data in a CSV beside it.

## Keys

| Key | Value |
| --- | --- |
| `data` | CSV path (every row, header included, becomes a row) or a Libreta view (see `pintura --docs books`). |
| `style` | Table style name from `styles.yaml`. |
| `header_rows` | Number of leading header rows. |
| `columns` | List by column: `width`, `format`, `style`, `border_left`, `border_right`, and any text property. |
| `rows` | Map by 1-based row number: `style`, `height`, `format`, `fill`, `border_top`, `border_bottom`, and any text property. |
| `cells` | List of `{ row, column, … }` with `style`, `format`, `fill`, `border_top`, `border_bottom`, `border_left`, `border_right`, and any text property. |
| `merge` | List of `{ row, column, rows, columns }` merging from that cell (`rows` and `columns` default to 1). |

Rows and columns are 1-based, headers included.
Row `style` names a row style from the table style; column/cell `style` names a text style from `styles`.
Text properties include `insets` (not box-only `fit` or `columns`).
Layering: columns → table style's row style → rows → cells (last wins); table style `header` outranks column styling in header rows.
Rows grow to fit text (`height` is a minimum).
`frame` (or an area name) sets position, width, and available height: unsized columns split remaining width; widths exceeding the frame or rows growing past its bottom are `--check` errors.

Cells support text markup and book references (`pintura --docs books`).
Numeric cells use their `format` (unformatted cells print as written); header rows are never formatted and empty cells stay empty.
Every CSV row needs the same cell count; quote fields containing commas.
In a `merge`, only the first cell's text, formatting, and `align` show (works in headers too); the remaining cells must be empty in the CSV or loading errors.
A merge's outer borders come from its first/last row and first/last column.

Borders are `{ color, width, dash }` or `none`: `border_top`/`border_bottom` on rows, `border_left`/`border_right` on columns; cell borders merge key by key over row/column borders.
Adjacent cells share an edge, so draw a rule on one side only; use a narrow empty column to break a horizontal underline between columns.

## Table styles

A table style defines named row styles (text properties plus `fill`, `border_top`, `border_bottom`):
- `header`: default for header rows without another row style.
- `banded`: fill color for even body rows without a row style.
- `indent`: points per indent step for rows from a Libreta view.
- Any other name (e.g. `subtotal`, `total`): applied via `rows: { 6: { style: total } }`.

Row `border_top`/`border_bottom` merges key by key over its row style (`none` removes it).

```yaml
# styles.yaml
tables:
  plain:
    header: { bold: true, fill: light2 }
    subtotal: { bold: true, border_top: { color: dark1 lighter 50, width: 0.75 } }
    total: { bold: true, border_top: { color: dark1, width: 1 }, border_bottom: { color: dark1, width: 2 } }
    banded: light2 lighter 50
    indent: 12
```

## Example

```yaml
# slides/h1-results.yaml
elements:
  - id: results
    table: h1-results
    frame: content
```

```yaml
# tables/h1-results.yaml
data: h1-results.csv
style: plain
header_rows: 1
columns:
  - { width: 180, border_right: { color: dark1 lighter 50, width: 0.75 } }
  - { width: 220 }
  - { width: 160, align: right, format: millions_of_dollars }
  - { width: 160, align: right, format: percent }
rows:
  4: { style: total }
cells:
  - { row: 1, column: 1, border_right: none }
merge:
  - { row: 2, column: 1, rows: 3 }
```

```csv
measure,segment,H1 2026,Change
Revenue,Space,1581,-0.019
,Connectivity,7548,0.491
,Total,9129,0.342
```

## Usual mistakes

- Styling negative cells individually: give the column a format with `negative_style`.
- Numbering rows from the first body row: row 1 is the header.
- Writing `(439)` or `12,508` in the CSV: write `-439` and `12508` and use a format.
- Repeating a merged label on every spanned row: write it only in the merge's first cell.
- Giving all columns widths summing past the frame: omit `width` on the widest column to take the remainder.
