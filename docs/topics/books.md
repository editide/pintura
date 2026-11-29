# books

A presentation can pull figures from a Libreta book: text reads a cell, charts read lines, and tables read views.
Requires `libreta` on `PATH` (or `PINTURA_LIBRETA`); git revision comparisons also use `libreta --at` and require the book inside the same repository.

## Including a book

```yaml
# presentation.yaml
books:
  - { id: acme, path: ../../../libreta/books/acme }
```

| Key | Value |
| --- | --- |
| `id` | Reference name: letters, digits, `_`, `-`, starting with a letter. |
| `path` | Folder holding `book.yaml`, relative to `presentation.yaml`. |

## Text

`${acme::historical.segments.connectivity_revenue["2025"]}` inserts one cell (`book::qualified.line["column"]`) using Libreta's display formatting, or add `| <format>` for a format from `styles.yaml` (including date formats):

```yaml
title: Connectivity revenue reached ${acme::historical.segments.connectivity_revenue["2025"] | billions_of_dollars}
```

Find qualified names and columns with `libreta <book> --lines [names]`.
References allow no arithmetic (add a formula to the book instead).
Works anywhere text works, including CSV cells with doubled quotes: `"Revenue ${acme::historical.revenue[""2025""]}"`.

## Charts

```yaml
# charts/revenue-by-segment.yaml
type: stacked_column
data:
  book: acme
  columns: ["2023", "2024", "2025"]
  series:
    - { line: historical.segments.space_revenue, label: Space }
    - { line: historical.segments.connectivity_revenue, label: Connectivity }
data_labels: { format: billions_of_dollars }
```

| Key | Value |
| --- | --- |
| `book` | Book `id`. |
| `columns` | Categories as book column names or `{ column, label }`; defaults to all columns of the first line. |
| `series` | `{ line, label }` per series; `label` defaults to the book's line label and is the key used under chart `series` (or the category with `series_in: columns`). |

Values are exact numbers in natural direction; missing cells are gaps.
`series_in: columns` transposes as in CSV (e.g., a single-year pie lists segments under `series` and the year under `columns`).

## Tables

```yaml
# tables/revenue.yaml
data:
  view: acme::historical/segments/revenue
  lines: [space_revenue, connectivity_revenue, { line: total_revenue, label: Total }]
  columns: ["2025", H1 2026]
style: financial
columns:
  - { width: 400 }
  - { align: right, format: millions_of_dollars }
  - { align: right, format: millions_of_dollars }
```

| Key | Value |
| --- | --- |
| `view` | `book::view_id` as listed by `libreta <book> --list`. |
| `label` | Top-left header above row labels (empty by default). |
| `lines` | Ordered lines by qualified or short name (optional `{ line, label }`); defaults to all non-spacer rows. |
| `columns` | Ordered columns by name or label (optional `{ column, label }`); defaults to all. |

Row 1 is column labels, column 1 is row labels, and `header_rows` defaults to 1.
Duplicate lines in a view share identical values so naming picks either; `sign: contra` keeps its negated sign under a `format`.
View row roles (`header`, `subtotal`, `total`) apply matching table row styles unless `rows` overrides; view indentation applies the table style's `indent` per step.
Cells show Libreta's formatted text unless a column/row/cell `format` formats the exact value; `columns`, `rows`, `cells`, and `merge` index the displayed table.

## Revisions and live updates

Slides redraw automatically when book files change.
When comparing against a git revision, a line missing at that commit draws as `#REF!` in text/tables and as a gap in charts rather than failing the slide.

## Usual mistakes

- Using a short line name in text: text requires qualified names (`historical.segments.ai_revenue`), not `ai_revenue`.
- Leaving column names unquoted: write `["2025"]`, not `[2025]`.
- Putting arithmetic in a reference: add a formula to the book.
- Hardcoding a figure the book already has: it drifts when facts are restated.
