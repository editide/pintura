# presentations

A presentation is a folder holding `presentation.yaml` (`pintura --new <folder>` creates one with the default theme in `theme/` and a cover slide):

```text
q3-board-update/
  presentation.yaml
  comments.yaml  reviewers' comments (pintura --docs comments)
  picks.yaml     slide variants offered for review (pintura --docs picks)
  slides/        one YAML per slide
  charts/        chart YAML and CSV
  tables/        table YAML and CSV
  media/         pictures
```

Slides, charts, and tables are referenced by file stem (`revenue` → `slides/revenue.yaml`), and all paths are relative to the file naming them.
Comments and version history track slides by stem: rename a slide only when needed, update `slide` in `comments.yaml`, and commit the rename with the edit so git tracks history.

## Keys

| Key | Value |
| --- | --- |
| `name` | Presentation name. |
| `theme` | Path to theme folder. |
| `size` | `[width, height]` in points (`[960, 540]` = 16:9). |
| `fields` | Map of text fields shown anywhere as `${name}`. |
| `books` | Libreta books quoted by slides (`pintura --docs books`). |
| `slides` | Ordered list of slide stems, `section:` dividers, and `pick:` ids. |

## Example

```yaml
name: Q3 Board Update
theme: ../../themes/acme
size: [960, 540]
fields:
  footer: Confidential. Prepared for board discussion.
  date: September 30, 2026
slides:
  - cover
  - section: Financial performance
  - revenue
  - margins
  - section: Outlook
  - guidance
```

`section:` sets `${section}` for following slides until the next `section:` (empty before the first) and draws nothing itself — use an ordinary slide on a section layout with `title: ${section}` for a divider.
Built-in fields: `${slide}` (slide number) and `${section}`; define every other field the theme/layouts reference in `fields`.

## Usual mistakes

- Numbering file names (`01-cover.yaml`): `slides` controls order.
- Including folder or extension: write `revenue`, not `slides/revenue.yaml`.
- Removing a slide from `presentation.yaml` without deleting `slides/<stem>.yaml` (and any `charts/` or `tables/` files only it used): git holds the history, and `--check` warns on unreferenced files.
- Using an undefined `${field}`: causes an error, not empty text.
- Omitting a field used by the theme/layouts: search them for `${`.
