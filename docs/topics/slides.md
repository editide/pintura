# slides

A slide is a file in `slides/` that picks a layout, sets its title and placeholders, and places elements.

## Keys

| Key | Value |
| --- | --- |
| `layout` | Layout file stem. |
| `background` | Color overriding the layout's. |
| `title` | Title text, or map overriding layout: `{ text, frame, … }`. |
| `placeholders` | Map of placeholder names (defined in layout) to text or override maps (see `layouts`). |
| `elements` | Elements back to front, drawn in front of title/placeholders unless named here. |
| `hide` | Layout element ids to omit on this slide (e.g. `[page]`). |
| `rejected` | Pick id when reviewer chose none; remove when redoing the slide (see `picks`). |

Title and placeholders take one paragraph of plain text in the layout's style: `${field}` works, markup does not, `$` without `{` is literal, and `\n` (or `|-`) breaks lines.

## Elements

The kind key carries the element's content or reference:

| Key | Kind | Value |
| --- | --- | --- |
| `text` | text box | Text markup (see `text`). |
| `shape` | shape | Shape name; may also carry `text` (see `shapes`). |
| `line` | line | `{ from: [x, y], to: [x, y] }` (see `shapes`). |
| `arc` | arc | `{ from, to }` degrees (see `shapes`). |
| `picture` | picture | Media path (see `shapes`). |
| `chart` | chart | File stem in `charts/` (see `charts`). |
| `table` | table | File stem in `tables/` (see `tables`). |

Every element needs a unique `id` on its slide (used by `--check` and `--element`) and, except lines, a `frame`: `[x, y, w, h]` in points from top-left or an area name.

Title and placeholders draw behind `elements`; to layer one in front of earlier elements, include `- title` or `- <placeholder>` at that position in `elements`.

- Shared keys: `id`, `frame`, `rotate` (degrees clockwise), `flip` (`horizontal`, `vertical`), `style`, `fill`, `stroke`, `shadow`, `opacity`, `decorative` (`true` excludes from geometry checks; disallowed on charts/tables). Lines, arcs, charts, and tables take no `shadow`.
- Shape keys: `direction`, `adjust`, `tail` (see `shapes`).
- Line/arc keys: `start`, `end` (see `shapes`).
- Text keys: `insets` (`[left, top, right, bottom]`), `fit` (`none`, `grow`, `shrink`), `wrap`, `columns`, and any text property as a one-off (see `styles`).

Defaults come from theme `text` (`shape_text` for shapes); title and placeholders accept text keys including `fit`.
`fit: none` (default) allows text into insets and errors in `--check` on overflow; `grow` expands height (including shape outline); `shrink` scales text down to fit.
`wrap: false` breaks only on explicit newlines; with `fit: grow`, width also grows to the longest line (rightward if left-aligned, leftward if right-aligned, centered if centered, following paragraph 1).

## Example

```yaml
layout: content
title: Connectivity revenue nearly tripled in two years

elements:
  - { id: bg, picture: ../media/bg.png, frame: [0, 0, 960, 540], fit: cover, decorative: true }
  - title
  - { id: chart, chart: revenue-by-segment, frame: left }
  - id: takeaway
    shape: rounded_rectangle
    adjust: { corner: 8 }
    frame: [490, 100, 430, 170]
    fill: accent1 lighter 80
    stroke: none
    align: left
    valign: top
    text: |
      {.lead}
      2025 revenue by segment
      - Connectivity: [$11.4B]{.emphasis}
      - Space: $4.1B
  - { id: source, text: "Source: Acme S-1/A", style: source, frame: [40, 484, 430, 14] }
```

## Usual mistakes

- Using pixels, inches, or `%`: all lengths are points.
- Writing `x`, `y`, `width`, `height`, or `position`: use `frame: [x, y, w, h]`.
- Putting `frame` on a line: lines use `from` and `to`.
- Creating a custom layout just to put a picture behind the title: list `- title` after the picture in `elements`.
- Unquoted YAML numbers/booleans (`2025`, `1.5`, `yes`, `no`): quote them (`text: "2025"`).
- Using markup in a title: titles are plain text styled by the layout.
- Unquoted text with `: ` or starting with `[`, `{`, `*`, or `#`: quote it or use `|`.
