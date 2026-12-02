# Plan: Fix checker false positives on diagram-heavy decks

## Goal

Eliminate false-positive `--check` warnings exposed by `/home/daniel/projects/izzy/proposal` (181 warnings, ~135 from four swimlane slides) using deterministic geometry and measurement heuristics rather than generic suppression flags.
Keep genuine warnings intact across the built-in fixtures and the four real-world regression decks.

## Principles check

Every change here must stay aligned with [docs/principles.md](../../docs/principles.md):

- **Checks are the feedback loop (Principle 7):** Noisy false positives train agents to ignore `--check`, while generic `ignore:` flags let agents silence real bugs.
- **One way to write each thing (Principle 8):** Fix the algorithms without introducing new YAML suppression syntax.
- **The engine knows no design (Principle 11):** Infer backdrop/container/grid roles from geometry and z-order, never from style names or element IDs.

## Regression corpus

Baseline `--check` outputs were captured on branch `checks-diagram-heuristics` from `main` before any code changes.

| Deck | Path | Git repo | Baseline commit | Baseline warnings | Saved output |
|---|---|---|---|---:|---|
| `proposal` | `/home/daniel/projects/izzy/proposal` | `/home/daniel/projects/izzy/proposal` | `3b510e3d87e91d53f9b0574b217626d6bb82f4c2` | 181 | [proposal.txt](baselines/proposal.txt) |
| `gta` | `/home/daniel/projects/decks/gta/presentation` | `/home/daniel/projects/decks/gta` | `cdd7b607ef154d5a7ff46b08c103e7cfa9ae7b68` | 25 | [gta.txt](baselines/gta.txt) |
| `core-weave` | `/home/daniel/projects/decks/core-weave/presentation` | `/home/daniel/projects/decks/core-weave` | `3d6a7f537ec11ed86d0c882a27d9239f5748bc6c` | 35 | [core-weave.txt](baselines/core-weave.txt) |
| `anthropic-s-1` | `/home/daniel/projects/decks/anthropic-s-1/presentation` | `/home/daniel/projects/decks/anthropic-s-1` | `1c3e447469e19bb963edc3d4239edee815a40b43` | 7 | [anthropic-s-1.txt](baselines/anthropic-s-1.txt) |

If `proposal` (or any other deck) has been edited since capture, check out the exact baseline snapshot in a temporary worktree to compare apples-to-apples:

```bash
git -C /home/daniel/projects/izzy/proposal worktree add /tmp/proposal-baseline 3b510e3d87e91d53f9b0574b217626d6bb82f4c2
dotnet run --project src/Pintura -- /tmp/proposal-baseline --check | diff -u plans/checks-diagram-heuristics/baselines/proposal.txt -
git -C /home/daniel/projects/izzy/proposal worktree remove /tmp/proposal-baseline
```

After each item, also run:

```bash
dotnet test src/Pintura.Tests
node --test src/Pintura.Tests/*.js
```

And verify that all four built-in fixture presentations (`presentations/example`, `presentations/board-update`, `presentations/default-theme`, `presentations/balance-sheet`) still check clean and `src/Pintura.Tests/fixtures/faults` still catches every seeded fault.

---

## Work items (tackle one per session)

### 1. Width-aware runt detection (`src/Pintura/wwwroot/render.js`)

**Problem:**
`shortLastLine()` in `src/Pintura/wwwroot/render.js` only compares word counts (`last <= 2` and any earlier line has more words).
In narrow diagram cards (~68pt wide), a single long word like `"publicación"` fills 70–85% of the card while an earlier line fits two short words (`"el brief"`), producing 60 false positives in `proposal`.

**Proposed fix:**
- Measure each line's rendered width in `runt()` using the `Range.getBoundingClientRect()` rects we already compute, alongside the box's inner content width.
- Flag a wrapped paragraph's last line as a runt only when its rendered width is genuinely short relative to the available line width (e.g., `< 30%` of content width, or `< 35%` of the widest line above it) in addition to the word-count check (`<= 2` words, and earlier lines hold more words).
- Tune the threshold against both `proposal` (narrow swimlane cards should clear) and the real prose runts in `gta` (`launch/notes`, `stock-history/notes`, `stock/label-launch`), `core-weave` (`business/power_note`, `customers/who_note`, `customers/how_note`, `growth/deliver_note`), and `anthropic-s-1` (`revenue/drivers`).

**Tests:**
- Update/add unit tests in `src/Pintura.Tests/*.js` covering narrow cards with long words vs. wide prose boxes with genuine 1–2 word runts.
- Diff `--check` output against all four baselines.

---

### 2. Real shape geometry for non-rectangular overlaps (`src/Pintura/Checks.cs`)

**Problem:**
`Overlaps()` checks axis-aligned bounding boxes only.
In `proposal` slide 3 (`flujo`), `phase_0` (`home_plate`, `adjust: { point: 9 }`) and `phase_1`..`phase_9` (`chevron`, `adjust: { point: 9 }`) interlock with a 7pt gap between their actual polygons, yet trigger 9 overlap warnings (`2 × 46pt`).

**Proposed fix:**
- When two elements' bounding boxes overlap and either element is a non-rectangular shape (`chevron`, `home_plate`, `diamond`, `ellipse`, `parallelogram`, `triangle`, etc.), test intersection of their actual rendered polygons/geometry (reusing the same `adjust` math as `Exporter` / `render.js`).
- Keep bounding-box overlap for plain rectangles so the fast path stays cheap.

**Tests:**
- Add C# unit tests in `src/Pintura.Tests` for interlocking `home_plate` + `chevron` (no overlap), genuinely overlapping chevrons (reported), and other non-rectangular shapes.
- Verify all 9 `flujo/phase_*` warnings disappear on `proposal` without losing real overlaps in `gta` (`cost/gta_vi_box`, `section-gta-v/title_art`) or `core-weave` (`layers/notes_text`).

---

### 3. Container and backdrop shapes in `Crossings`, `Overlaps`, and `UnevenRows` (`src/Pintura/Checks.cs`)

**Problem:**
Swimlane background bands (`lane_sys`, `lane_izzy`, `lane_cliente`, `lane_creador`, `lane_prov`) and matrix frames (`prioridades/frame_box`) are textless background shapes that hold foreground elements, yet the checker treats them as solid foreground nodes:
- `Crossings` fires 20 times when vertical connectors cross swimlane bands, and 2 times when quadrant dividers (`mid_v`, `mid_h`) sit inside `frame_box` with endpoints on its border.
- `Overlaps` fires 10 times when shared-responsibility cards (`kickoff`, `send`, `check`, `results`) intentionally straddle two adjacent swimlane bands.
- `UnevenRows` fires 13 times on swimlane bands whose cards are aligned to vertical phase columns rather than evenly distributed across the lane, plus 1 time on `stack/outreach_groups` (3 left-aligned logos).

**Proposed fix:**
- **Internal dividers (`Crossings`):** Treat a line whose endpoints both lie on or inside a box (within `Meets`) as internal to that box, not "running through" it.
- **Backdrop/container detection:** Identify a textless shape that sits behind other elements and contains at least one other element as a backdrop/container.
  - In `Crossings`, do not flag a line passing across a backdrop/container shape (connectors should still be flagged for crossing foreground nodes or text).
  - In `Overlaps`, do not flag a foreground element straddling two adjacent backdrop/container shapes (foreground-on-foreground overlaps like `deliv_1` over `lane_deliv_label` stay flagged).
- **Column-aligned and left-aligned rows (`UnevenRows`):**
  - Skip a container's row when its items are column-aligned (matching left or centre `x` within `Meets`) with elements outside the container, since they follow a multi-row grid rather than a self-contained row.
  - Do not flag a row as "off the box's centre line" when its gaps are equal and its left edge aligns with the box's content inset or a left-aligned sibling (e.g., a heading) inside the box.

**Tests:**
- Add C# unit tests for swimlane-style backdrops, internal matrix dividers, column-aligned rows, and left-aligned logo groups.
- Verify that genuine `UnevenRows` warnings in `gta` (`take-two/two_k_box`, `take-two/rockstar_box`) and `core-weave` (`players/lenders_box`, `layers/lenders_box`) remain caught.

---

### 4. `NearMisses` against unused areas and regular stacks (`src/Pintura/Checks.cs`)

**Problem:**
- `NearMisses()` compares every element against every area defined on the layout and theme, even areas nothing on the slide uses (e.g., `section-operacion/logo` against theme `foot` area; `flujo/phase_5` against `wide`; `flujo/*_8` against `foot`; `flujo-creadores/phase_4_rule` against `side`; `gta` `cover/logo` against `content`).
- Middle items in a regular evenly-spaced vertical/horizontal stack (like `key_1..key_18` on `prioridades`) coincide within 2pt of unrelated elements in another column (`key_16`/`key_17` vs `frame_box`/`y_axis`).

**Proposed fix:**
- Only include a theme/layout area in `NearMisses` if the layout defines it for that slide or at least one element on the slide actually uses/references it.
- Detect regular evenly-spaced stacks (3+ identically sized items with uniform step) and only check the stack's outer bounds (first and last item) against unrelated elements outside the stack.

**Tests:**
- Add C# unit tests for unused theme areas vs. used layout areas, and for regular stacks beside a separate column.
- Diff against all four baselines (`proposal`, `gta`, `core-weave`, `anthropic-s-1`) to ensure real near-misses (`gta` `online-revenue/currency_table`, `core-weave` `aging/buy_line`, `loop/build`) are preserved.

---

### 5. Exempt alignment-only overrides in `RepeatedOneOffs` (`src/Pintura/Checks.cs`)

**Problem:**
`RepeatedOneOffs()` flags bare `align: left`, `align: center`, `align: right`, and `valign: top/bottom` overrides across all four decks (`proposal`, `gta`, `core-weave`, `anthropic-s-1`), pushing authors to create alignment-specific duplicate styles in `styles.yaml`.

**Proposed fix:**
- In `RepeatedOneOffs()`, skip one-off entries whose only set properties are `align` and/or `valign`.
- Keep flagging genuine styling one-offs (`size`, `color`, `fill`, `stroke`, `insets`, `line_spacing`, etc., including combinations that also set alignment).

**Tests:**
- Add C# unit tests verifying bare `align`/`valign` overrides are not flagged while `size: 10, insets: ...` and `fill` + `stroke` still are.
- Diff against all four baselines.

---

## Out of scope (for now)

- **Low-contrast watermarks (`section-*/number`):** Left as-is unless we later decide `decorative: true` should also exclude elements from `Contrast`.
- **Unused files (`Unreferenced`):** Genuine leftovers in `proposal` and `core-weave`, not checker bugs.

## Cleanup before merging

Delete `plans/checks-diagram-heuristics/` before merging `checks-diagram-heuristics` into `main` (or move any lasting design notes into `docs/topics/checks.md`).
