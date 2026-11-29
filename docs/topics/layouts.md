# layouts

A layout is a file in the theme's `layouts/` (referenced by stem, e.g. `layout: cover` → `layouts/cover.yaml`).
It inherits the theme's `title`, `placeholders`, `areas`, and `background`, overrides any by name, and draws only the `elements` it lists (repeat shared logos/rules on each layout that draws them).

## Keys

| Key | Value |
| --- | --- |
| `name` | Display name in PowerPoint's layout gallery. |
| `background` | Color overriding the theme's. |
| `title` | Overrides theme title (`frame`, `style`, text keys), or `none` to remove it. |
| `placeholders` | Named text placeholders: `name: { frame, style, … }`. |
| `areas` | Areas added or replaced by name. |
| `elements` | Elements drawn behind slide elements on every slide using this layout (see `slides`, `shapes`). |

Only text is a placeholder (frame and style owned by layout, words supplied by slide); charts, tables, and pictures use an `area` as their `frame`.
Layout elements cannot be moved or edited from a slide; omit one on a slide with `hide`.
The simplest layout is `name: Blank` (theme unchanged, draws nothing).

## Example

```yaml
# layouts/cover.yaml
name: Cover
background: dark2
title: { frame: [60, 190, 840, 90], style: display, color: light1 }
placeholders:
  subtitle: { frame: [60, 290, 840, 40], style: subtitle, color: light2 }
elements:
  - { id: logo, picture: ../media/logo-white.svg, frame: [60, 60, 120, 40] }
```

```yaml
# layouts/content.yaml
name: Content
elements:
  - { id: logo, picture: ../media/logo.svg, frame: [856, 44, 64, 24] }
  - { id: rule, line: { from: [40, 88], to: [920, 88] }, stroke: { color: accent1, width: 1.5 } }
  - { id: page, text: "${slide}", style: caption, align: right, frame: [860, 508, 60, 22] }
```

```yaml
# layouts/comparison.yaml
name: Comparison
placeholders:
  left_heading: { frame: [40, 100, 430, 32], style: column_heading }
  right_heading: { frame: [490, 100, 430, 32], style: column_heading }
areas:
  left: [40, 140, 430, 340]
  right: [490, 140, 430, 340]
```

## Usual mistakes

- Making a chart or picture placeholder: define an `area` and use it as `frame`.
- Using dark text on a dark `background`: set `color` on title, placeholders, and elements.
- Wrong relative media paths: paths in `layouts/` are relative to `layouts/` (`../media/logo.svg`).
- Updating a shared logo/rule on one layout only: search all layouts for its `id`.
