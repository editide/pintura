# shapes

Shapes, lines, arcs, and pictures are elements (see `slides`).

## Shapes

`rectangle`, `rounded_rectangle`, `ellipse`, `triangle`, `right_triangle`, `diamond`, `parallelogram`, `trapezoid`, `pentagon`, `hexagon`, `chevron`, `home_plate`, `arrow`, `brace`, `bracket`, `callout`.

| Key | Value |
| --- | --- |
| `shape` | Name from list above. |
| `frame` | `[x, y, w, h]` or area name. |
| `fill` | Color or `none` (see `colors`); style → `shape` base. |
| `stroke` | `{ color, width, dash }` or `none` (`solid`, `dash`, `dot`); style → `shape` base. |
| `shadow` | Drop shadow or `none` (see Shadows); style → `shape` base. |
| `direction` | `right`, `left`, `up`, `down` (`triangle`, `right_triangle`, `chevron`, `home_plate`, `arrow`, `brace`, `bracket`). |
| `adjust` | Points: `corner` (`rounded_rectangle`), `point` (`chevron`, `home_plate`, `arrow`), `slant` (`parallelogram`, `trapezoid`). |
| `tail` | For `callout`, target `[x, y]`; `frame` is the balloon, tail leaves nearest edge. |
| `text` | Text markup inside shape, aligned by `shape_text`. |

Shapes also take all text keys (see `slides`), e.g. `color` for inner text.
A `brace` or `bracket` opens away from its `direction`: `direction: right` opens left and points right.

## Lines

| Key | Value |
| --- | --- |
| `line` | `{ from: [x, y], to: [x, y] }` |
| `stroke` | `{ color, width, dash }`; defaults from theme `line` base. |
| `start`, `end` | Arrowheads: `arrow`, `triangle`, `stealth`, `diamond`, `oval`. |

## Arcs

An arc is a curved line along the ellipse in `frame`.

| Key | Value |
| --- | --- |
| `arc` | `{ from, to }` in degrees 0–360 clockwise from right (0 right, 90 bottom, 180 left, 270 top); runs clockwise `from` → `to`. |
| `frame` | Full ellipse `[x, y, w, h]`, regardless of arc length. |
| `stroke` | Same as line; defaults from theme `line` base. |
| `start`, `end` | Arrowheads as on lines; `end` points clockwise. |

To run counterclockwise, swap `from` and `to` and put the arrowhead on `start`.
Export draws PowerPoint's native arc; `--check` checks the drawn curve rather than the full ellipse frame.

## Pictures

| Key | Value |
| --- | --- |
| `picture` | Path to PNG, JPEG, GIF, WebP, or SVG relative to the file naming it, inside the presentation, its theme, its parent folder, or its git repo. |
| `fit` | `contain`, `cover`, or `stretch`; defaults from theme `picture` base. |
| `crop` | `[left, top, right, bottom]` pixels trimmed from each edge before fitting. |
| `alt` | Alternative text. |
| `link` | Click target (`http`, `https`, `mailto`): click when presenting or in shared HTML, Ctrl-click in preview; omitted on export. |
| `fill` | Recolors all non-`none` fills and strokes of a monochrome SVG (e.g. an icon). |
| `stroke` | `{ color, width, dash }`; defaults from picture's style. |
| `shadow` | Drop shadow or `none` (see Shadows); defaults from picture's style. |
| `style` | Named style supplying `fill`, `stroke`, `shadow`, and `opacity`. |

Save SVG icons (e.g. Lucide, Tabler, Material) in `media/` and apply `fill` or a style so they follow the theme; `--check` warns if `fill` flattens a multi-color SVG.
Export rasterizes SVGs as PNGs in their resolved fill.

## Shadows

Shapes, text boxes, and pictures take `shadow: { color, opacity, blur, distance, angle }` or `shadow: none` to clear a style/base shadow.

| Key | Value |
| --- | --- |
| `color` | Shadow color (see `colors`); omitted = no shadow. |
| `opacity` | 0–100 (default `100`). |
| `blur` | Blur radius in points (default `0`, hard edge). |
| `distance` | Offset in points (default `0`). |
| `angle` | Degrees clockwise from right (default `0`; 90 = straight down, 45 = down-right). |

Shadows follow a shape's outline, a text box's fill (or text if unfilled), or an image's opaque pixels, and keep their slide angle when rotated.
Style/base shadows merge key by key (`shadow: { distance: 8 }` overrides distance only).

## Example

```yaml
# styles.yaml
styles:
  card: { fill: light1, stroke: none, shadow: { color: dark1, opacity: 35, blur: 6, distance: 3, angle: 90 } }
  icon: { fill: accent1 }
```

```yaml
elements:
  - { id: step, shape: chevron, direction: right, adjust: { point: 16 }, frame: [40, 200, 180, 60], fill: accent1, stroke: none, color: light1, text: Launch }
  - { id: link, line: { from: [230, 230], to: [300, 230] }, stroke: { color: muted, width: 1.5 }, end: triangle }
  - { id: cycle, arc: { from: 290, to: 340 }, frame: [330, 120, 300, 300], end: triangle }
  - { id: note, shape: callout, frame: [320, 120, 200, 56], tail: [260, 210], text: Twelve launches }
  - { id: photo, picture: ../media/launch.jpg, frame: [560, 100, 360, 380], fit: cover, alt: Rocket on pad }
  - { id: icon, picture: ../media/rocket.svg, frame: [40, 300, 32, 32], style: icon }
```

## Usual mistakes

- Putting `frame` on a line: lines use `from` and `to`.
- Using `rotate: 90` on an arrow to point down: use `direction: down`.
- Giving `adjust` values as fractions (`corner: 0.1`): they are in points.
- Using shapes outside the list (`star`, `cloud`, `heart`): use the sixteen shapes or a picture.
- Setting `fill` on a PNG or JPEG: only SVGs can be recolored.
- Leaving shadow `opacity` at 100, which reads as a second shape: use 25–50.
