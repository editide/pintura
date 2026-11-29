# Pintura

A presentation is a folder of YAML rendered as slides; run `pintura --docs <topic> [<section>]` for keys, examples, and usual mistakes.

- `presentations`: `presentation.yaml`, folder layout, slide order, sections, fields.
- `themes`: `theme.yaml`, colors, fonts, background, title, areas.
- `styles`: `styles.yaml`, base styles, bullet levels, named styles, number/date formats.
- `colors`: theme colors, lighter/darker steps, named colors, hex, opacity.
- `layouts`: theme variations — title, placeholders, areas, elements, background.
- `slides`: layout selection, title, placeholders, elements, fitting.
- `text`: markup for paragraphs, lists, bold, italic, links, spans, fields.
- `shapes`: 16 shapes, lines, arcs, arrowheads, pictures, fill, stroke, shadow.
- `charts`: chart files, CSV/book data, chart types, series, waterfalls, styles.
- `tables`: table files, CSV/book data, table styles, columns, rows, cells, merges.
- `books`: Libreta book links in text, charts, and tables.
- `checks`: `pintura --check` findings and thresholds.
- `comments`: `comments.yaml` and `pintura --comments` / `--resolve`.
- `picks`: `picks.yaml` slide variants and `pintura --picks`.

Units are points everywhere; default slide size is 960 × 540; unknown keys are errors.
Topic examples use the default theme's style names.

## Working beside others

Other agents and the preview reviewer may edit the presentation concurrently.
Pass `--slides` to `--comments`, `--check`, and `--diff` to scope to your assigned slides.
Commit only your own files by name (`git add slides/revenue.yaml comments.yaml`), never `git add -A`, `git add .`, or `git commit -a`.
Never stage, revert, or tidy edits you didn't make.
Commit theme or `presentation.yaml` changes immediately once done so another agent committing that file doesn't pull in unrelated edits.
The reviewer's Save commits only preview edits, never your unfinished work.
