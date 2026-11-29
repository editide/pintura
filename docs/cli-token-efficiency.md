# CLI Token Efficiency Plan

Audit of Pintura's CLI and `docs/topics/` against 144 Claude Code sessions across `gta` and `izzy` (1,280 Bash calls invoking `pintura`, ~3.54M chars / ~885k tokens of tool output).
Each numbered item is scoped for one session and one commit on the `cli-token-efficiency` branch.
After finishing an item, mark its checkbox done, run `dotnet test src/Pintura.Tests` (and `node --test src/Pintura.Tests/*.js` if any JS changed), and commit the changes with the updated checklist.

## Checklist

- [x] #1 Stop dumping `--help` on errors and tighten `PrintUsage`
- [x] #2 Filter `--comments` and `--comments --resolved`
- [x] #3 Stop printing findings on `--screenshot` and deck-level noise on `--check --slides`
- [x] #4 Slim down `--element` and switch CLI `--json` to compact serialization
- [x] #5 Tighten `docs/topics/` (part 1: `charts`, `shapes`, `tables`, `styles`)
- [x] #6 Tighten `docs/topics/` (part 2: `picks`, `comments`, `slides`, `books`, `checks`, and remaining topics)
- [x] #7 Add section lookup to `--docs`

---

## #1 Stop dumping `--help` on errors and tighten `PrintUsage`

**Problem:**
`pintura --help` is 4,423 bytes (~1,100 tokens) of prose parentheticals, called 51 times explicitly (~56k tokens) and piped to `head`/`grep` 20 times.
Every `ArgumentException` and missing-presentation error also dumps the full 4.4 KB usage text onto stderr.

**Files:**
- `src/Pintura/Program.cs` (`ArgumentException` handler and `found.Count == 0` branch)
- `src/Pintura/CommandLine.cs` (`PrintUsage`)
- `src/Pintura.Tests/` (update any usage/error output assertions)

**Changes:**
1. Remove `CommandLineOptions.PrintUsage(Console.Error)` from error paths in `Program.cs`, replacing it with a one-line pointer: `run pintura --help for usage.`
2. Rewrite `CommandLineOptions.PrintUsage` as a compact command-and-flag cheat sheet (~1–1.5 KB instead of 4.4 KB).
3. Keep each command to one line with a short phrase; leave full explanations to `docs/running.md` and `pintura --docs`.
4. Verify tests pass and check `pintura --help | wc -c`.

---

## #2 Filter `--comments` and `--comments --resolved`

**Problem:**
Across 63 `--comments` calls, 51.8% of printed comments (233 of 450) were already `done` or `skipped`, printed with their full threads every round.
The two-line `"Act on each open one..."` footer prints even when `open == 0`.
`--comments --resolved` grew to 30 KB (~7,500 tokens) in `gta`, was piped through `tail`/`grep`/`python3` on 53 of 64 calls (83%), and rejects `--slides`.

**Files:**
- `src/Pintura/CommandLine.cs` (`Parse` validation for `--slides`, `--all`, `--last`)
- `src/Pintura/Comments.cs` (`CommentList.Write`, `CommentList.WriteResolved`)
- `docs/running.md` and `docs/topics/comments.md`
- `src/Pintura.Tests/`

**Changes:**
1. Allow `--slides <list>` on `--comments --resolved` (matching `comment.Slide` against the selected slide ids; note that resolved comments may reference renamed/deleted slides, so also match raw slide stems passed in `--slides` if needed, or resolve via presentation when possible).
2. Add `--last <n>` (or equivalent) to `--comments --resolved` so an agent can inspect recent resolutions without dumping the whole archive.
3. On `--comments`, default to showing only open comments (with a one-line summary that still reports `N open, M done, K skipped`), and add `--all` to include already-marked `done`/`skipped` threads.
4. Omit the `"Act on each open one..."` instruction line when `open == 0`.
5. Update `PrintUsage`, `docs/running.md`, `docs/topics/comments.md`, and tests.

---

## #3 Stop printing findings on `--screenshot` and deck-level noise on `--check --slides`

**Problem:**
`--screenshot <slide>` runs `Checks.All` and prints every finding on that slide plus every deck-level (`finding.Slide is null`) finding.
Agents routinely run `--check --slides <x>` and `--screenshot <x>` back to back, receiving duplicate findings, and 287 of 599 `--screenshot` calls were multi-slide loops that repeated deck-level warnings on every slide.
The single most repeated finding line across all logs (89 times) was `warning  picks  picks.yaml isn't in git...`, causing Claude to pipe `--check --slides` into `grep -v picks` 38 times.

**Files:**
- `src/Pintura/BrowserCommands.cs` (`Screenshot`, `Named`)
- `docs/running.md` and `docs/topics/checks.md`
- `src/Pintura.Tests/`

**Changes:**
1. Remove the `Checks.All` / `Measure` / `Write` block from `BrowserCommands.Screenshot` so `--screenshot` writes the PNG and prints only its path.
2. In `BrowserCommands.Named` (used by `--check --slides <list>`), exclude deck-level housekeeping warnings (`finding.Slide is null`, or specifically untracked `picks.yaml`/`comments.yaml` and non-slide warnings) so scoped slide checks report only findings on the named slides; unscoped `--check` continues to report everything.
3. Update `docs/running.md` (which currently states `--screenshot` prints the slide's findings), `docs/topics/checks.md`, and tests.

---

## #4 Slim down `--element` and switch CLI `--json` to compact serialization

**Problem:**
`pintura presentations/example --element revenue takeaway --json` outputs 425 lines / 11,207 bytes (~2,800 tokens) for one text box.
Because `PropertyEntry` is shared with the browser inspector API, CLI `--element --json` emits up to four redundant representations per property: `value`, `display`, `origin`, `source` (`{file, line, key}` duplicating `origin`), and `shown` (browser UI swatches and `"Yes"`/`"No"` labels).
In text mode, `Inspection.WriteProperties` pads keys to `properties.Max(p => p.Key.Length)` with no cap, causing a single long `series.*.points.*.markers.shape` key to add 60–80 spaces of padding to every line.
Every `--json` CLI command uses `PayloadJson.Indented`, expanding short arrays like `[490, 100, 430, 170]` into six lines and adding ~30–50% whitespace overhead.

**Files:**
- `src/Pintura/Inspection.cs` (`PropertyEntry`, `Element`, `WriteProperties`, `List`, `Slide`, `Export`)
- `src/Pintura/Outline.cs`, `src/Pintura/Diff.cs`, `src/Pintura/Picks.cs`, `src/Pintura/Comments.cs`, `src/Pintura/BrowserCommands.cs` (all `PayloadJson.Indented` call sites)
- `src/Pintura.Tests/`

**Changes:**
1. Strip UI-only fields (`shown`, `source`, and `display` when identical to `value`) from CLI `--element --json`, while preserving them on the HTTP inspector endpoint (`Server.cs` / `Inspection.Detail` for the page).
2. Cap `keyWidth` in `Inspection.WriteProperties` (e.g., `Math.Min(32, ...)`), matching the existing 40-char cap on `valueWidth`.
3. Switch CLI `--json` outputs from `PayloadJson.Indented` to compact `PayloadJson.Options` (verify whether `--export-json` or any test expects indentation).
4. Update tests and compare byte counts before and after on `presentations/example`.

---

## #5 Tighten `docs/topics/` (part 1: `charts`, `shapes`, `tables`, `styles`)

**Problem:**
`docs/topics/` totals 76.7 KB (~19.2k tokens); `charts.md` alone is 14.6 KB (~3,660 tokens), `shapes.md` is 6.8 KB, `styles.md` is 6.1 KB, and `tables.md` is 5.8 KB.
`--docs` was called 177 times and piped through `head`/`grep`/`sed` 117 times.
These four files carry dense narrative paragraphs, repeated defaults, and overlapping YAML examples (e.g., `charts.md` has six separate series YAML snippets plus a full `## Example` section).

**Files:**
- `docs/topics/charts.md`
- `docs/topics/shapes.md`
- `docs/topics/tables.md`
- `docs/topics/styles.md`

**Changes:**
1. Cut narrative filler, repeated defaults, and redundant examples while preserving every key, valid value, constraint, and usual mistake.
2. Prefer tight tables and compact combined examples over prose paragraphs.
3. Keep one sentence per line per `AGENTS.md`, and keep every topic cross-reference and vocabulary term accurate.
4. Target ~35–50% byte reduction on `charts.md` and ~25–40% on `shapes.md`, `tables.md`, and `styles.md`.
5. Run `dotnet test src/Pintura.Tests` to ensure any docs tests still pass.

---

## #6 Tighten `docs/topics/` (part 2: `picks`, `comments`, `slides`, `books`, `checks`, and remaining topics)

**Problem:**
`picks.md` (6.8 KB) and `comments.md` (6.1 KB) include browser-UI interaction prose (clicking variants to enlarge, mouse wheel, Save/Undo dialogs) that belongs in `docs/running.md` rather than the agent format reference.
`slides.md` (5.3 KB), `books.md` (5.7 KB), `checks.md` (5.4 KB), and the smaller topic files also have room to trim prose without losing facts.

**Files:**
- `docs/topics/picks.md`
- `docs/topics/comments.md`
- `docs/topics/slides.md`
- `docs/topics/books.md`
- `docs/topics/checks.md`
- `docs/topics/index.md`, `docs/topics/presentations.md`, `docs/topics/themes.md`, `docs/topics/layouts.md`, `docs/topics/text.md`, `docs/topics/colors.md`
- `docs/running.md` (only if a browser-UI detail moved out of `docs/topics/` is not already covered there)

**Changes:**
1. Remove browser-UI interaction details from `picks.md` and `comments.md` after confirming `docs/running.md` already covers them.
2. Tighten prose, defaults, and examples across all remaining topic files without dropping any key, rule, or usual mistake.
3. Keep one sentence per line per `AGENTS.md`, and run `dotnet test src/Pintura.Tests`.

---

## #7 Add section lookup to `--docs`

**Problem:**
Even after tightening `docs/topics/`, an agent looking up `data_labels` or `waterfalls` in `charts.md` has to pull the whole topic file and pipe it through `grep`/`sed` (117 times in the logs).

**Files:**
- `src/Pintura/CommandLine.cs` (parse optional second argument to `--docs <topic> [<section>]`)
- `src/Pintura/Documentation.cs` (extract a `## ` section by case-insensitive heading match, listing available sections if not found)
- `docs/topics/index.md` and `docs/running.md`
- `src/Pintura.Tests/`

**Changes:**
1. Allow `pintura --docs <topic> <section>` to print only the matching `## ` section (case-insensitive substring or slug match, e.g., `pintura --docs charts waterfalls` or `pintura --docs charts series`).
2. If `<section>` doesn't match, fail with a one-line error listing the topic's available sections.
3. Mention the syntax briefly in `CommandLineOptions.PrintUsage`, `docs/topics/index.md`, and `docs/running.md`, and add unit tests.
