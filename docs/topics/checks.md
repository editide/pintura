# checks

`pintura --check` reports visual and structural issues; add `--export` for PowerPoint export limitations, `--json` for JSON, `--slides 3,revenue` to scope to named slides, and `--diff` for findings introduced since the last commit.
Exits 1 on errors, 0 on warnings only.

| Kind | Finding | Level |
| --- | --- | --- |
| Structure | Load errors: unknown layouts, placeholders, areas, styles, colors, fields, or keys; duplicate ids; missing media. | error |
| Structure | `fill` flattening a multi-color SVG; unreferenced files in `slides/`, `charts/`, or `tables/`. | warning |
| Text | Text overflowing frame (or insets under `fit: shrink`); table rows exceeding frame bottom. | error |
| Text | `fit: shrink` below `checks.shrink` %; wrapped text overflowing if 1% wider; orphan last line of 1–2 words (or 1 word in a table cell) shorter than prior line; fonts that aren't installed; contrast below 1.8:1 against painted background (unmeasured over pictures/gradients). | warning |
| Geometry | Table columns wider than frame. | error |
| Geometry | Off-slide elements; partial box overlap (containment = layering); text crossing chart axis/data/legend labels; data label pushed over its bar or axis labels; line/arc crossing an element's interior (unfilled/unstroked text checked on text bounds only; endpoints inside count as pointing); edge within 3pt of another element/area's same side without meeting (unless sharing a center line); picture with >5% built-in empty margins (unless SVG icon with `fill`); 3+ side-by-side items inside a shape with gaps >2pt unequal or center >2pt off shape center; chart axis labels within 3pt of text or other axis labels. Unfilled/unstroked text aligns only on its anchored edges; straight line ends align along the line and runs only against lines; arcs have no alignable edges; pictures use drawn image bounds. Excludes `decorative: true`. | warning |
| Consistency | Title/placeholder moved from layout frame; text size differing from rest of deck for its style and level; same one-off formatting on 3+ slides or 3+ elements; stack or waterfall total mismatching sum of bars. | warning |
| Comments | Comment targeting a missing slide/element, or untracked comments file in git. | warning |
| Picks | Pick with <2 variants. | error |
| Picks | Open pick; `rejected` slide (noting if changed since rejection commit); untracked picks file in git. | warning |
| Export | With `--export`: picture crops, callout tails, text columns, clipped chart axis labels, plot insets, and other unexportable features. | warning |

Findings name `slide/element` (structure errors also give file, line, and topic); theme/layout findings report once under their first slide.

## Keys

`theme.yaml` sets thresholds (omitted = check off):

```yaml
checks: { shrink: 70 }      # warn if fit: shrink scales below 70%
```

## Looking at a presentation

- `--list`: slides with layouts and titles.
- `--outline`: reading-order text, chart values, and table cells.
- `--slide <stem>`: elements with effective frames.
- `--element <slide> <id>`: effective properties with file/line origins (and cells for tables).
- `--screenshot <slide>`: PNG by id or number (`all` for contact sheet, `theme` for theme view).

## Usual mistakes

- Shrinking one box's font to fix overflow: shorten text, enlarge the box, or set `fit: shrink`.
- Nudging a near-miss 1pt further away: align it exactly or to an area.
- Adjusting a picture's frame around built-in margins: crop/trim the image file.
- Spacing logos by frames under `fit: contain`: space by drawn image bounds.
- Marking content `decorative: true` to silence warnings: reserve for true decoration.
- Repeating one-off formatting on several elements, such as numbered markers that each set `fill`, `stroke`, `size`, and `bold`: name a style in `styles.yaml`, one per variant.
