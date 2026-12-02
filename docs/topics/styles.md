# styles

`styles.yaml` in the theme holds every style; Pintura has no built-in style names.
Slides name what a thing is (`style: caption`, `[+12%]{.positive}`), and this file decides how it looks.

## Keys

| Key | Value |
| --- | --- |
| `text` | Base for every text box: text properties, `insets`, and bullet `levels`. |
| `shape_text` | Text properties layered over `text` for text inside shapes (usually `align`, `valign`). |
| `shape` | Base for every shape (`fill`, `stroke`, `shadow`). |
| `picture` | Base for every picture (usually `fit`). |
| `line` | Base for every line (usually `stroke`). |
| `chart` | Base for every chart (see `charts`). |
| `styles` | Named styles. |
| `tables` | Named table styles (see `tables`). |
| `charts` | Named chart styles, layered over `chart` (see `charts`). |
| `formats` | Named number and date formats. |

Text properties: `font` (`heading`, `body`, or family), `size`, `color`, `bold`, `italic`, `underline`, `align` (`left`, `center`, `right`, `justify`), `valign` (`top`, `middle`, `bottom`), `space_before`, `space_after`, `line_spacing` (multiple, e.g. `1.2`).

Bullet levels: level 1 is `- item`, with +2 spaces per deeper level; theme `text.levels` takes bullet keys plus any text property.

| Bullet key | Value |
| --- | --- |
| `bullet` | Character or `none`. |
| `bullet_color` | Bullet color (defaults to text color). |
| `bullet_size` | Multiple of text size (e.g. `1.5`). |
| `indent` | Text start from box's left inset. |
| `hanging` | Distance left of text for bullet (defaults to gap to parent level's `indent`). |

Named styles can also set:
- `levels`: bullet keys only, for levels defined in `text.levels`; merges key by key, paragraph style over box style.
- `insets`, `fill`, `stroke`, `shadow`, `opacity` (see `shapes`): layers over `shape` base, element wins (key by key for `stroke`/`shadow`); pictures take `stroke`, `shadow`, `opacity` (and `fill` for SVGs).

Scope: a box applies all properties; a paragraph applies all except `valign`, `insets`, `fill`, `stroke`, `shadow`, `opacity`; a run (`[text]{.name}`) applies only `font`, `size`, `color`, `bold`, `italic`, `underline`.

## Formats

Formats spell numbers in tables, charts, and book references (not literal text); name them for meaning (`millions_of_dollars`), not appearance.

| Key | Value |
| --- | --- |
| `scale` | Multiplier before display (`0.001` = millions → billions, `100` = ratio → percent). |
| `decimals` | Decimal places, 0–15. |
| `separator` | Thousands separator: `true` for `,`, `false` for none, or a character such as `"."` or `" "`. |
| `decimal` | Decimal mark (default `"."`, e.g. `","`). |
| `prefix`, `suffix` | Surrounding text (`$`, `%`); `"\n"` in double quotes breaks a data label. |
| `negative` | `parentheses` (`($19.6B)`) or `minus` (`-$19.6B`). |
| `negative_style` | Named style applied to negative numbers. |

Defaults: `scale: 1`, `decimals: 0`, `separator: true`, `decimal: "."`, no prefix/suffix, `negative: parentheses`.

A date format sets `date` only (no other keys): `YYYY`/`YY`, `MMMM` (`January`), `MMM` (`Jan`), `MM` (`01`), `M` (`1`), `DD`/`D`, other characters literal (e.g. `MMM-D-'YY` → `Jan-2-'26`).
Formats `YYYY-MM-DD` dates on chart category axes, table cells, and book date refs; non-dates print as written.

## Example

```yaml
text:
  font: body
  size: 16
  color: dark1
  align: left
  valign: top
  insets: [7.2, 3.6, 7.2, 3.6]      # left, top, right, bottom
  levels:
    1: { bullet: "•", indent: 18, space_before: 6 }
    2: { bullet: "–", size: 14, indent: 36, space_before: 3 }
shape_text: { align: center, valign: middle }
picture: { fit: contain }
shape: { fill: light2, stroke: { color: dark1 lighter 50, width: 1 } }
line: { stroke: { color: dark1, width: 1 } }
styles:
  title: { font: heading, size: 28 }
  pros: { levels: { 1: { bullet: "+", bullet_color: positive } } }
  negative: { color: negative }
formats:
  millions_of_dollars: { decimals: 0, separator: true, negative: parentheses, negative_style: negative }
  billions_of_dollars: { scale: 0.001, decimals: 1, prefix: "$", suffix: B }
  percent: { scale: 100, suffix: "%", negative: minus, negative_style: negative }
  trading_day: { date: "MMM-D-'YY" }
```

## Usual mistakes

- Repeating one-off formatting on several elements, even on one slide: name a style, even one only that slide uses (`--check` warns).
- Expecting paragraph properties (`align`, `space_before`) on a run: runs take character properties only.
- Unquoted bullets like `-` or `*`: quote them (`bullet: "–"`).
- Putting text properties like `size` in a named style's `levels`: `levels` takes bullet keys only; set text properties on the style itself.
