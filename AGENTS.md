# AGENTS.md

Pintura is slides in plain text: a presentation is a folder of YAML, rendered as a live preview in the browser.
It is Libreta's sibling, and borrows its stack, conventions and CLI wherever it can.

## Documents

Read [docs/principles.md](docs/principles.md) before proposing a design change, and judge the change against it.

- [docs/topics/](docs/topics/index.md): the format as `pintura --docs` prints it, one topic per file.
- [docs/architecture.md](docs/architecture.md): the object model, the pipeline, and the export's mapping onto editide's tools.
- [docs/running.md](docs/running.md): the server, discovery, and the headless commands.

## Vocabulary

Use the terms in the [README](README.md#vocabulary) precisely: presentation, theme, layout, placeholder, area, field, slide, element, style.
In particular, only text is a placeholder; charts, tables and pictures take an area as their frame.

## Layout

`themes/default`, `themes/acme`, and `themes/meridian` are the three themes, and `presentations/example` is a six-slide board update for Acme, a made-up company, on its own theme, written by hand.
`presentations/board-update` is a five-slide one on Meridian, a banker's theme in Arial with no callouts.
`presentations/default-theme` and `presentations/balance-sheet` are on the default theme, written by agents that read only `docs/topics`.
All four tell Acme's story, and are the fixtures the loader and renderer are built against, and must check clean.
`tests/fixtures/faults` seeds one fault per slide for the checks to find, and `tests/fixtures/charts` draws every chart type.

## Conventions

A slide names what a thing is, such as `style: caption`; the theme decides how it looks.

The engine knows no design: a KPI tile or a two-column comparison is a layout, area or style in a theme file, not a branch in the renderer.

Units are points, and every default lives in a theme file.

## Running it

```bash
cargo run -- presentations/example
```

Presentations and the page reload as you edit; Rust does not.
Launching a presentation that is already served reuses the old server, so stop it before running a rebuilt one.

Start a server only when the user asks to review something, since starting one opens a tab in their browser.
Before killing processes, check for an instance the user is already running with `pgrep -af pintura`, and match `pkill` patterns tightly enough to spare it.
Headless servers show up there as `--headless-server`; they are safe to kill, and a rebuild replaces them on the next command anyway.
`--list`, `--slide`, and `--element` answer most questions without a server.
When asked to go through the comments, run `--comments`, make each change, and mark each entry in `comments.yaml`, or its last reply when it has replies, `done:` with what changed or `skipped:` with why, leaving the reviewer to resolve or answer it.
Resolve only the comments the reviewer names, with `--resolve`, never by deleting them; asked to clear the comments, list those marked `done:` and leave them to the reviewer to resolve from their pins, since how each one is resolved is the record of whether it was accepted.

## Code

The stack mirrors Libreta's: Rust, axum, and vanilla JavaScript served from source with no build step.

`pintura-scene`'s `payload.rs` resolves the model into what the page draws, so change it and `interface/app.js` together.
Export and import draw every fixture as the preview does, except what the export's warnings list.
Gaps in editide's tools are fixed on editide's side; drop the exporter's workaround for each as it lands.
The exporter's notes on those workarounds go through `Workarounds`, which release builds leave out.
Test the Rust with `cargo test --workspace`, and the page with `node --test tests/interface/*.js`.
`recorded_output_tests.rs` compares what Pintura prints with recordings; when a change to it is meant, run that test with `PINTURA_RECORD=1` and review the recordings' diff.

## Style

- Markdown gets one sentence per line.
- Comments earn their place or do not appear.
  Write for someone reading the file cold, never narrating the edit — git already records what changed.

## Rust builds

- Use the default `target/` directory: don't set `CARGO_TARGET_DIR` or pass `--target-dir`.
- Don't change `RUSTFLAGS`, profiles or feature flags between runs, since each variation can leave another full set of build files.
- While iterating, test only the crate you changed with `cargo test -p <crate>`, and run the full workspace tests once at the end.
- Don't run `cargo clean` or delete `target/`.
  Oversized debug builds are cleared automatically, and installed commands may run from `target/release`.
