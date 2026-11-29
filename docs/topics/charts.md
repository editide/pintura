# charts

A chart is a file in `charts/`, placed on a slide with `chart: <stem>`, with its data in a CSV beside it.

Types: `clustered_column`, `stacked_column`, `percent_stacked_column`, `clustered_bar`, `stacked_bar`, `percent_stacked_bar`, `line`, `stacked_line`, `percent_stacked_line`, `pie`, `doughnut`, `waterfall`.

## Keys

| Key | Value |
| --- | --- |
| `type` | One of the twelve types above. |
| `style` | Named chart style in `styles.yaml`; without one, uses `chart` base only. |
| `data` | CSV path or book lines (`pintura --docs books`). |
| `series_in` | `rows` (default) or `columns`. |
| `totals` | Waterfall total categories (chart file only; see Waterfalls). |
| `title` | Title text, bold at 1.2× chart text size (off by default). |
| `legend` | `bottom`, `top`, `left`, `right`, or `none` (default). |
| `data_labels` | `{ show, format, position, color, bold }`; `show`: `value`, `percent` (pie/doughnut), `none` (default); `color` defaults to text color, overridden by format `negative_style`. |
| `value_axis` | `{ visible, min, max, step, format, gridlines, reverse }`; `reverse: true` runs top-down (right-to-left on bars). |
| `secondary_axis` | `{ visible, min, max, step, format, reverse }`, right axis for `axis: secondary` lines; no gridlines. |
| `category_axis` | `{ visible, labels, format, step, stroke }`; `stroke`: `{ color, width }` (default: text `lighter 75`, 0.75pt); `labels: false` keeps axis line only; `format` (date format) makes a time line with `step` (`7 days`, `1 month`, `2 years`). |
| `series` | Per-series overrides by CSV name (chart file only; see Series). |
| `series_colors` | Colors in series order (default: `accent1`–`accent6`). |
| `gap_width`, `overlap` | Bar spacing in % (defaults `150`, `0`; stacked always 100%). |
| `first_slice_angle` | Whole degrees 0–360 clockwise from 12 o'clock for pie/doughnut first slice (default `0`). |
| `connector_lines` | `true` (default) or `false` for waterfall connectors. |
| `plot` | `{ insets: [left, top, right, bottom] }` pt between frame and plot/axis labels; omitted on export. |
| `markers` | `{ shape, size, fill }` on line points; `shape`: `circle`, `square`, `diamond`, `triangle`, `none` (default); `size`: 2–72 whole points (default `5`); `fill` defaults to line color (outlined in line color/width; `fill: light1` is hollow). |
| `text` | `{ size, color, font }` for all labels; unset keys inherit base `text`. |

`data_labels.position`: `center`, `inside`, `inside_base` (columns/bars); `outside` (clustered, waterfall, pie; past bar end, below/left for negative/decrease); `above`, `below`, `left`, `right`, `center` (lines).
Pie `inside` sits near rim with half-font-size margin; doughnut sits on ring (no `position`).
Defaults: both axes visible; gridlines, legend, title, labels, markers off; `position` defaults to `outside` (clustered, waterfall), `center` (stacked), `above` (line), `inside` (pie).
A series with `none` fill and no outline (or a pie slice) gets no legend entry.
Unformatted numbers print as written; percents (percent stacked axis, `show: percent`) print as whole percents.

Auto axis scale (unset `min`/`max`/`step`): spans 0 and every stack end (excl. totals) + 5%, step 1/2/5 × 10ⁿ (5–10 steps), ends rounded to whole steps; percent stacks end at 100%; `--element` shows resolved scale and export fixes it.
Category labels sit at plot edge clear of negative bars and wrap to category width (`\n` in quotes forces a break).
Plot narrows to fit first/last axis labels inside frame and overflowing data labels shift inside; PowerPoint can't narrow, so `--check --export` warns of clipped axis labels.

Layering: `chart` base → named style → chart file (last wins, maps merge key by key); base/styles take all keys except `type`, `data`, `series_in`, `totals`.

## Series

Under `series`, keyed by the series name in the CSV:

| Key | Value |
| --- | --- |
| `type` | `line` (over columns) or `total` (stack total on stacked column/bar). |
| `axis` | `secondary` for a line on `secondary_axis`; at least one series stays on the value axis. |
| `dash` | `solid` (default), `dash`, or `dot` (lines). |
| `outline` | `{ color, width, dash }` or `none` (columns/bars; defaults: text color, 0.75pt, `solid`; also outlines its legend entry). |
| `data_labels` | Merges over chart's `data_labels` key by key. |
| `markers` | Merges over chart's `markers` key by key (lines). |
| `points` | By category: columns/bars take `{ color, outline, data_labels }` (`color: none` for hollow; `outline` merges over series or `none`); lines take `{ color, markers, data_labels }` (`color` outlines and fills unless `markers.fill` is set; `markers` merges over series); totals take only `data_labels` without `position`. |

A line over columns inherits chart labels with default position `above`.
A `total` draws no bar or legend entry, labels its stack's end in chart format/boldness and text color, scales the axis to it, and triggers a `--check` warning if its CSV value disagrees with the stack sum beyond displayed precision.
Every series keeps its `series_colors` slot (a total's goes unused); point color/outline does not change the legend entry.
On a line, `points.<cat>.markers: { shape: none }` hides that marker, while giving a `shape` adds one to a markerless line.
Point `data_labels` merges over the series' as written, so `show: value` on a `show: none` series inherits its format, position, and color.

```yaml
type: stacked_column
data: ownership.csv
data_labels: { show: value, format: billions_of_dollars, color: light1 }
series:
  Options: { points: { "Fully diluted": { color: none, outline: { dash: dash } } } }
  Total: { type: total, data_labels: { bold: true } }
```

```yaml
type: clustered_column
data: league.csv
value_axis: { format: billions_of_dollars }
secondary_axis: { min: 1, max: 4, step: 1, reverse: true }
series:
  Position:
    type: line
    axis: secondary
    data_labels: { show: none, format: percent }
    markers: { shape: circle, size: 6, fill: light1 }
    points: { "2025": { color: accent3, markers: { shape: diamond, size: 9 }, data_labels: { show: value, bold: true } } }
```

## Waterfalls

A waterfall draws one series stepping from each bar's end (the first from 0); categories in `totals` stand from 0 to their value, and subsequent bars step from there.
An empty cell draws and moves nothing.
`series_colors` colors increases, decreases, and totals in that order (`points.<cat>.color` still wins).
The axis reaches every bar level; its series takes `data_labels` and `points` only (no `type`, `axis`, `markers`), and categories take no date format.
Write every bar including totals in the CSV; `--check` warns if a total disagrees with the preceding steps within displayed precision (a leading total sets the level).
Export uses PowerPoint's native waterfall, where per-point label color/boldness falls back to the series' (`--check --export` warns).

```csv
bridge,2024,Space,Connectivity,AI,2025
Adjusted EBITDA,5350,-501,3319,-1584,6584
```

```yaml
type: waterfall
data: ebitda-bridge.csv
totals: ["2024", "2025"]
value_axis: { format: billions_of_dollars }
data_labels: { show: value, format: billions_of_dollars }
```

## Data

By default (`series_in: rows`), each row is a series and each column a category; column 1 names the series and header cell 1 is ignored (`series_in: columns` transposes).
Quote fields containing commas.
Bar charts list categories top to bottom in CSV order; empty cells are gaps (no bar, line break).
A pie draws one series; a doughnut draws one ring per series, the first innermost.
Write plain numbers only (no separators, currency symbols, or `%`); formats spell them.

```csv
segment,2023,2024,2025
Space,3557,3796,4086
Connectivity,3869,7599,11387
```

A date axis reads `YYYY-MM-DD` categories onto a time line: one slot per day, or per month/year when every date is the 1st (so weekends in daily data are gaps).
Without `step`, labels auto-pick the finest interval that fits from day, 2 days, week, 2 weeks, month, quarter, half year, or year starting at the first date.

```yaml
type: line
data: index-performance.csv
category_axis: { format: trading_day, step: 7 days }
```

## Example

```yaml
# styles.yaml
chart: { series_colors: [accent1, accent2, accent3, accent4, accent5, accent6], text: { size: 11, color: dark1 }, gap_width: 80, legend: bottom }
charts:
  minimal: { series_colors: [accent4 lighter 40, accent1, accent3], text: { size: 10, color: muted }, value_axis: { visible: false }, data_labels: { show: value, color: light1 } }
```

```yaml
# charts/revenue-by-segment.yaml
type: stacked_column
style: minimal
data: segment-revenue.csv
data_labels: { format: billions_of_dollars }
```

## Usual mistakes

- Computing a total or growth rate in the chart: add it to the CSV.
- Faking a total with a `none` series and fixed `max`: use `type: total`.
- Putting a line on a bar chart or a column on `axis: secondary`: only lines go over columns and take `secondary_axis`.
- Putting `"$11.4B"` in the CSV: write `11387` and apply a format.
- Writing `Jan-2-26` or `1/2/2026` as a category: write `2026-01-02` and set a date format on `category_axis`.
- Omitting a waterfall total from `totals` or leaving its CSV cell empty: list it in `totals` and write its value in the CSV.
- Building a bridge as a stacked column with an invisible base series: use `type: waterfall`.
- Using an unsupported type (`scatter`, `area`): stick to the twelve listed above.
