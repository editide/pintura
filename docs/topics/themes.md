# themes

A theme is a folder containing `theme.yaml`, `styles.yaml` (see `styles`), `layouts/` (see `layouts`), and optionally `media/` and `fonts/`.
Themes hold every default (Pintura has no built-ins) and draw nothing themselves — logos, rules, and slide numbers belong in layouts.

## Keys

| Key | Value |
| --- | --- |
| `name` | Theme name. |
| `colors` | All twelve required theme colors as hex values (see `colors`). |
| `named_colors` | Theme-named colors (e.g. `positive`) as theme colors with steps or hex. |
| `fonts` | `heading` and `body` font families. |
| `background` | Background color. |
| `title` | Title `frame`, `style`, and any text key. |
| `placeholders` | Additional text placeholders (see `layouts`). |
| `areas` | Named rectangles (`name: [x, y, w, h]`) usable as `frame`. |
| `checks` | `--check` thresholds, e.g. `{ shrink: 70 }` (see `checks`). |

## Example

```yaml
name: Acme
colors:
  dark1: "#1B1B1B"
  light1: "#FFFFFF"
  dark2: "#1F3A5F"
  light2: "#E9EDF2"
  accent1: "#1F4E79"
  accent2: "#2E86AB"
  accent3: "#F2A541"
  accent4: "#6C757D"
  accent5: "#A23B72"
  accent6: "#3B8F5A"
  hyperlink: "#0563C1"
  followed_hyperlink: "#954F72"
named_colors: { positive: accent6, negative: "#C0392B", muted: dark1 lighter 50 }
fonts: { heading: Georgia, body: Arial }
background: light1
title: { frame: [40, 36, 800, 44], style: title }
areas:
  content: [40, 100, 880, 380]
  left: [40, 100, 430, 380]
  right: [490, 100, 430, 380]
```

## Fonts

`.ttf` and `.otf` files in `fonts/` render in preview, screenshots, checks, PDF, and HTML export without being installed, matching both their family/weight and Windows/PowerPoint subfamily names (e.g. `IBM Plex Sans Medm`).
Unshipped fonts (except universal system fonts like Arial and Georgia) are listed by `--export-html`; `.pptx` does not embed fonts, so PowerPoint still requires them installed.

## Usual mistakes

- Omitting a theme color: all twelve are required.
- Unquoted hex values: `#` starts a YAML comment, so quote `"#1F4E79"`.
- Writing a literal font family in a style instead of `heading`/`body`: breaks PowerPoint retheming.
