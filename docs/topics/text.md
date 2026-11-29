# text

Text elements, shapes, and table cells use a Markdown subset (use `text: |` for multiline text).

| Write | Result |
| --- | --- |
| A line | Paragraph. |
| `- item` | Level-1 bullet (+2 spaces per deeper level). |
| `1. item` | Numbered paragraph. |
| `**bold**`, `*italic*` | Bold, italic. |
| `[text](https://…)` | Link (`http`, `https`, `mailto`). |
| `[text]{.emphasis}` | Run in a named style. |
| `[text]{size=40 font=heading color=accent2}` | Run with one-off character properties. |
| `{.lead}` on its own line | Named style for the next paragraph. |
| `${footer}`, `${slide}`, `${section}` | Field. |
| `${acme::historical.segments.ai_revenue["2025"]}` | Libreta book cell (`pintura --docs books`). |

Spans follow Pandoc syntax: mix styles and properties (`[text]{.negative size=24}`, properties win; multiple styles layer left to right).
Quote attribute values containing spaces (`[text]{color="accent1 darker 25"}`).
Bold and italic use `**` and `*` only, never span attributes: `**[$28.5B]{size=40}**`.

`$` without `{` is literal (`$4.7B`); escape literal `${` as `\${`, list markers as `1\.` or `\-`, and `{.note}` as `\{.note}`.
Blank lines create empty paragraphs; use style `space_before`/`space_after` for spacing instead.

## Example

```yaml
text: |
  {.lead}
  [$4.4B]{.positive} operating income in 2025, from $0.5B in 2023
  - Revenue up from $3.9B to $11.4B
  - Adjusted EBITDA margin of 63%
    - 62% in H1 2026
  1. Hold Space spending flat
  2. Fund AI from Connectivity
  See the [filing](https://www.sec.gov/) for details.
```

## Usual mistakes

- Starting a single-line value with `[` or `{`: quote it (`text: "[$4.4B]{.positive}"`) or use `|`.
- Using HTML (`<b>`, `<br>`): unsupported.
- Using `#` headings: apply a paragraph style (`{.lead}`).
- Indenting bullets with tabs or 4 spaces: use 2 spaces per level.
