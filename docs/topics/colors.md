# colors

Colors use the same syntax everywhere (`fill`, `stroke`, `color`, `background`, styles):

| Write | Meaning |
| --- | --- |
| `accent1` | Theme color. |
| `accent1 lighter 40` | PowerPoint "Lighter 40%" (steps 1–99). |
| `accent1 darker 25` | PowerPoint "Darker 25%" (steps 1–99). |
| `positive` | Named color from `named_colors`. |
| `"#C0392B"` | Fixed hex color. |
| `none` | No fill or stroke. |

Twelve theme colors: `dark1`, `light1`, `dark2`, `light2`, `accent1`–`accent6`, `hyperlink`, `followed_hyperlink`.
Text defaults to `dark1` on `light1` via theme `text`; dark layouts set explicit text colors.
PowerPoint's standard palette steps are lighter `80`/`60`/`40` and darker `25`/`50` (finer for near-black/near-white).
`opacity` (0–100) is always a separate key beside the color, never inside it.

## Example

```yaml
fill: accent1 lighter 80
stroke: { color: accent1, width: 1 }
opacity: 60
```

## Usual mistakes

- Using hex instead of a theme color: hex won't retheme in PowerPoint.
- Writing `opacity` inside a color (`accent1 60%`): use a separate `opacity: 60` key.
- Unquoted hex: `#` starts a YAML comment.
