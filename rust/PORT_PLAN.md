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
  - `rust/crates/pintura-server` — preview server, file watching, comparison, instance registry, headless server.
  - `rust/crates/pintura-browser` — Chromium discovery, DevTools Protocol client, measurement, screenshots, PDF.
  - `rust/crates/pintura-export` — HTML export, picture encoding, the export model, the PowerPoint exporter, and the editide client and account.
  - `rust/crates/pintura-import` — PowerPoint and JSON import, and the diff against a deck.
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

### Milestone 3 — Axum Preview Server (Done)
- `pintura-server` on `axum` + `tokio`, serving `src/Pintura/wwwroot/` directly from disk with no build step.
- File watching + SSE reload, the read and mutation endpoints, the instance registry (`~/.cache/pintura/instances/`), port discovery, `--url`, and browser launch (`--no-open`).
- **Verified**: `server_tests.rs`, `server_edit_tests.rs`, `server_compare_save_tests.rs`, and `server_instance_tests.rs`. The Node tests exercise the page's scripts alone, so they never touch the Rust server.

### Milestone 4 — Headless Chromium over Direct CDP (Done)
- `pintura-browser`: a DevTools Protocol client over WebSocket (no Playwright driver), browser discovery, and measurement.
- Idle headless server lifecycle (`--headless-server`), `--screenshot`, PDF printing through `/api/export/pdf`, full measured `--check`, and `--check --diff`.
- **Verified**: `browser_tests.rs`, `discovery_tests.rs`, `ws_tests.rs`, `browser_command_tests.rs`, and `headless_lifecycle_tests.rs`.

### Milestone 5 — Exports, editide Client, and PowerPoint Import

#### 5a — HTML Export and `--new` (Done)
- New crate `pintura-export`: `HtmlExport`, `PictureCache`, and WebP encoding (`webp.rs`, libwebp with Skia's settings).
- `--export-html`, `POST /api/export/html`, and `--new` (`pintura-cli/src/starter.rs`).
- **Verified**: `html_export_tests.rs`, `picture_cache_tests.rs`, `starter_tests.rs`, and an oracle diff of `--export-html` on the repo's decks, the `charts` and `faults` fixtures, and the three real decks.
- Known harmless differences from C#: WebP bytes come from a different libwebp build, and a recolored SVG closes empty elements with `/>` rather than ` />`.

#### 5b — Export Model and `--export-json` (Done)
- `ExportBuilder` and the `ExportDeck` types in `pintura-export/src/model.rs` (`ExportGaps` is already in `pintura-edit`), with properties as the typed `ExportValue`.
- **Verified**: `export_model_tests.rs`, and an oracle diff of `--export-json` on the repo's decks, the `charts` and `faults` fixtures, and the three real decks.
- Known harmless differences from C#: .NET escapes some characters, such as a no-break space, as `\u00A0` where Rust writes them as they are, and writes small numbers as `1E-06` where Rust writes `1e-6`.

#### 5c — PowerPoint Exporter against a Fake Tool Host (Done)
- `Exporter` in `pintura-export/src/exporter/`, `ExportManifest`, the package edits in `package.rs`, and `ExportCommand::pptx`.
- `dotnet_json` spells the model as .NET does, so slide and design hashes match and a deck the C# build exported isn't billed again.
- **Verified**: `ExporterTests`, `IncrementalExportTests`, and the exporter cases of `PictureTests` ported, and an oracle of every tool call on the repo's decks, the `charts` and `faults` fixtures, and the three real decks: a first export, an export over the other build's deck, and an incremental update.
- Known harmless difference from C#: a recolored SVG is equivalent XML spelled differently, so its cached PNG has another name.
- Deliberate difference from C#: resuming a partial export deletes only layouts the design doesn't name, where C# compares names with ids and so could delete Pintura's own.

#### 5d — editide Client and Accounts (Done)
- `EditideTools` (`pintura-export/src/editide.rs`) on `ureq` with `rustls`, `aws-lc-rs`, and the operating system's certificates; `Account` and `AccountCommands` (`account.rs`) for `--login`, `--logout`, and `--whoami`; `--export`; and `POST /api/export/pptx`.
- **Verified**: `EditideTests` and `AccountTests` ported against a fake editide on a local socket (`fake_editide.rs`), and every request of an export compared with C#'s on the repo's decks, the fixtures, and the three real decks.
- **Verified on staging**: the four repo decks and the `charts` fixture exported, then diffed and imported back by both builds with the same results, and re-exported by C# with nothing billed.
- Deliberate difference from C#: a redirect is refused rather than followed, since the key would go along.
- **Not verified**: the key's encryption on Windows, which type-checks but hasn't run there.

#### 5e — PowerPoint Import (Done)
- New crate `pintura-import`: `Importer` in `src/importer/`, `PowerPointMapping` in `src/power_point/`, `ImportCommand`, and `DeckDiffCommand` for `--diff <file.pptx>`.
- **Verified**: `ImportTests`, `PowerPointImportTests`, and `PowerPointImportChartTableTests` ported, and an oracle diff of `--import` from JSON, with and without `--theme`, on the repo's decks, the `charts` and `faults` fixtures, and the three real decks, byte for byte.
- Known harmless differences from C#: invalid JSON is reported in different words, and `border_bottom` lines within one table can come in another order in a deck's diff.
- Deliberate difference from C#: an element that doesn't load is found by the id in its error, where C# searches by reloading the deck without each element in turn and can report one element under another's error.
- Known difference on malformed reads: a fractional number where an integer belongs, or a cell outside its table's grid, throws in C# where Rust carries on.
