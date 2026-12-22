# Pintura Rust Port Plan

Side-by-side Rust port of Pintura in `rust/`, keeping `src/Pintura/` and `src/Pintura/wwwroot/` untouched.
The existing C# binary (`/home/daniel/.local/bin/pintura`) and C# test suite (`src/Pintura.Tests/`) serve as the live oracle for exact JSON, CLI, YAML patch, and export/import parity.

## Workspace & Environment Notes

- **Cargo binary**: `/home/daniel/.cargo/bin/cargo` (use `--offline --manifest-path rust/Cargo.toml` in sandboxed shells).
- **C# oracle**: `/home/daniel/.local/bin/pintura`, Libreta at `/home/daniel/.local/bin/libreta`, .NET SDK at `/home/daniel/.dotnet/dotnet`.
- **Real decks for oracle testing**: `~/projects/decks/{anthropic-s-1,core-weave,gta}/presentation` (ignore `man-city`).
- **Offline cargo cache**: has `saphyr-parser 0.0.6`, `serde`, `serde_json`, `indexmap`, `regex`, `quick-xml`, `sha2`, `chrono` (`default-features = false, features = ["std", "clock"]`), `thiserror`, `axum`, `tokio`, `notify`, `image`, `webp`, `zip`, `rand`. Does **not** have `sha1` or `tempfile` (inline RFC 3174 SHA-1 is in `pintura-edit/src/edits.rs`; tests use `std::env::temp_dir()`).
- **Crate layout**:
  - `rust/crates/pintura-model` — span-preserving YAML (`saphyr-parser`), `YamlWriter`, domain model, markup, colors, axis scale, pictures, SVG paint, `GitTree` & `Revisions`, `SlideSelection`.
  - `rust/crates/pintura-loader` — presentation/theme/layout/slide/chart/table loader, Libreta book bridge (`~/.cache/pintura/answers/`), `CommentFile` & `PickFile` readers, `load_at_revision`.
  - `rust/crates/pintura-scene` — `SceneBuilder`, `PayloadBuilder` (for `wwwroot/app.js`), `inspect` (`element_detail`, `property_entry`).
  - `rust/crates/pintura-edit` — `FileTransaction`, `Patcher`, `EntryList`, `CommentEditor`/`CommentList`, `PickEditor`/`PickList`, `PageEdits`, `Saves`, `Differ`/`DiffCommand`.
  - `rust/crates/pintura-cli` — CLI parser, `--docs`, `--list`, `--outline`, `--slide`, `--element`, static `--check`, `--comments`, `--resolve`, `--picks`, `--diff`.

## Milestones

### Milestone 1 — Read-Only Core & CLI Parity (Done)
- Span-preserving YAML loader (`saphyr-parser`), model, markup, colors, axis scale, Libreta book bridge, scene/payloads, static checks, and read-only CLI (`--docs`, `--list`, `--outline`, `--slide`, `--element`, static `--check`, `--json`).
- **Verified**: 345/345 Rust tests passing, 121/121 CLI oracle diffs matching C# on repo fixtures, 21/21 semantically identical JSON matches on real decks, ~8.3x warm load speedup (`53–55 ms` vs `440–466 ms`).

### Milestone 2 — Editing, Comments, Picks, Saves, Revisions, and Diff (Done)
- `YamlWriter` (`pintura-model/src/yaml_writer.rs` + `yaml_writer_tests.rs`).
- `FileTransaction` & `Patcher` (`pintura-edit/src/transaction.rs`, `patcher.rs` + `patcher_tests.rs` 52/52 + `patcher_fuzz_tests.rs` 600/600).
- `EntryList`, `CommentEditor`/`CommentList`, `PickEditor`/`PickList` (`entry_list.rs`, `comments.rs`, `picks.rs` + `comment_tests.rs` 31/31 + `comment_archive_tests.rs` 13/13 + `pick_tests.rs` 19/19).
- `Revisions` extensions (`pintura-model/src/files.rs`: `DeckVersion`, `VersionScope`, `scope`, `versions`, `count`, `changed_files`, `renamed`, `describe`, `tree` + `revision_tests.rs` 11/11).
- `PageEdits` & `Saves` (`edits.rs`, `saves.rs` + `save_tests.rs` 22/22).
- `Differ` & `DiffCommand` (`diff.rs` + `diff_tests.rs` 19/19), with shared `pintura-scene/src/inspect.rs`.
- CLI wiring in `pintura-cli/src/main.rs` for `--comments` (`--resolved`, `--all`, `--last`, `--slides`, `--json`), `--resolve`, `--picks` (`--resolved`, `--json`), and `--diff` (`--slides`, `--json`).
- **Verified**: 514/514 Rust workspace tests passing with 0 warnings; 17/17 byte-for-byte C# vs Rust CLI oracle diffs passing (`--comments`, `--comments --all/--resolved/--last/--slides/--json`, `--picks`, `--picks --resolved/--json`, `--diff HEAD [--slides] [--json]`, and `--resolve` including resulting `comments.yaml` and `comments-resolved.yaml`). Note: full measured `--check --diff` lands in Milestone 4.

### Milestone 3 — Axum Preview Server (Next)
- New crate `pintura-server` (or module in workspace) built on `axum` + `tokio` serving `src/Pintura/wwwroot/` directly from disk with no build step.
- File watching + SSE reload (`/api/events`).
- Read endpoints: `/api/presentation`, `/api/element`, `/api/media/*`, `/api/theme`, `/api/versions`, `/api/compare`.
- Mutation endpoints: `/api/edit`, `/api/move`, `/api/comments`, `/api/picks`, `/api/save` (recording `PageEdits::wrote` and returning undo payloads).
- Instance registry (`~/.cache/pintura/instances/`), port discovery, `--url`, and browser launch (`--no-open`).
- **Verification**: Port C# `ServerTests`, `ServerEditTests`, `ServerCompareSaveTests`, `ServerInstanceTests` + run non-headless Node JS tests (`node --test src/Pintura.Tests/*.js`) against the Rust server.

### Milestone 4 — Headless Chromium over Direct CDP
- Direct Chrome DevTools Protocol client over WebSocket (no Playwright Node driver).
- Browser discovery (Edge/Chrome/Chromium on Linux/WSL/macOS/Windows) and idle headless server lifecycle (`--headless-server`).
- Measurement pipeline (`Measurement`, `BoxMeasure`, `ChartMeasure`, `PictureMeasure`, `ContrastMeasure`, font availability).
- `--screenshot` (single slide, `all` contact sheet, `theme`, and `--diff` side-by-side) and `--pdf` / full measured `--check` + `--check --diff`.
- **Verification**: `HeadlessTests.js`, `MeasureTests.js`, and `BrowserCommandTests` parity against C#.

### Milestone 5 — Exports, editide Client, and PowerPoint Import
- HTML export (`--export-html`, `HtmlExportTests`).
- editide API client & account commands (`--login`, `--logout`, `--whoami`, Windows DPAPI behind `#[cfg(windows)]`, `AccountTests`, `EditideTests`).
- PPTX exporter (`--export`, `--export-json`) + incremental export manifest (`ExportTests`, `ExporterTests`, `IncrementalExportTests`).
- PowerPoint importer (`--import`, `--diff <file.pptx>`, `ImportTests`, `PowerPointImportTests`, `PowerPointImportChartTableTests`, `DeckReadsTests`).
- `--new` starter scaffold (`StarterTests`).
- **Verification**: Oracle-diff export tool-call transcripts and imported fixtures against C#, full C# test suite parity.
