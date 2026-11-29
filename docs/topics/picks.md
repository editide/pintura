# picks

Offer two or three slide variants in `picks.yaml`; the reviewer chooses in the preview, and `picks-resolved.yaml` records the preference pair (what was offered, what was kept, and why).

## Offering one

Write each variant as a normal slide file, add the pick to `picks.yaml` beside `presentation.yaml`, and place `pick: <id>` in `slides`.
When replacing an existing slide, put it first under its own stem, because whichever variant is kept overwrites that file name:

```yaml
# picks.yaml
- id: p4kx
  by: Claude
  date: 2026-11-02 10:14
  rev: 3f9a1c2
  variants:
    - { slide: growth, intent: Revenue and signed backlog as two charts side by side }
    - { slide: growth-stacked, intent: One stacked chart showing the gap between earned and signed }
    - { slide: growth-waterfall, intent: Waterfall from last year's revenue to this year's backlog }
```

```yaml
# presentation.yaml
slides:
  - business
  - pick: p4kx
  - cash
```

Offer two or three genuinely different variants (never four, and never pad two with filler).
`intent` is one neutral line on what the variant shows — no recommendations or pros/cons, and keep any expected winner out of the presentation.
Commit the variants, `picks.yaml`, and `presentation.yaml` together at the end of the round.

A pick takes one slide number; presenting and every export draw its first variant.
Check every variant clean before offering it: `--check` checks each variant, `--slide`/`--element`/`--screenshot` take a variant stem, and `--slides` accepts a variant stem or pick id (selecting the whole pick).

## Resolving and redoing

Only the reviewer resolves a pick, from the preview (variants display in a shuffled `A`/`B`/`C` order).
- **Keep**: overwrites the first variant's file with the kept slide, replaces `pick:` in `presentation.yaml` with the first variant's stem (preserving history and comments), deletes other variant files, moves their open comments to the kept slide, and appends to `picks-resolved.yaml` with `shown` order.
- **None**: keeps the first variant in place, records `chosen: none`, and marks the slide `rejected: <pick id>`.

To redo a rejected slide, read `why` in `picks-resolved.yaml` (letters refer to `shown`, not `variants`), rewrite the slide or offer a new pick, and delete `rejected:` from the slide.

## Listing them

```bash
pintura presentations/q3 --picks
pintura presentations/q3 --picks --resolved
```

`--picks` lists open picks with variants and intents; `--picks --resolved` lists resolved ones in resolution order with `chosen` and `why`; both accept `--json`.

## Keys

| Key | Value |
| --- | --- |
| `id` | Four letters/digits, unique in the file. |
| `by` | Who offered it. |
| `date` | Timestamp, e.g. `2026-11-02 10:14`. |
| `rev` | Commit hash when offered. |
| `variants` | Ordered list of `{ slide, intent }`; the first draws in the pick's place. |
| `resolved` | Only in `picks-resolved.yaml`: `{ by, date, rev, shown, chosen, why }`; `shown` maps displayed letters to variant stems, `chosen` is kept stem or `none`, and letters in `why` follow `shown`. |

```yaml
- id: p4kx
  by: Claude
  date: 2026-11-02 10:14
  rev: 3f9a1c2
  variants: [...]
  resolved:
    by: Daniel
    date: 2026-11-02 18:40
    rev: 8b21d07
    shown: { A: growth-waterfall, B: growth, C: growth-stacked }
    chosen: growth-stacked
    why: C, since one chart says it
```

## Checks

- `--check` warns on every open pick, every `rejected` slide (noting if it changed since the rejection commit), and untracked `picks.yaml` or `picks-resolved.yaml` in git.
- Errors on picks with <2 or >3 variants, or missing variant slide files.
- Load errors if a slide appears in both `slides` and a pick, in two picks, or if `pick:` names no open pick.
- Export draws each open pick's first variant and each rejected slide, listing them as warnings.
- Shared HTML omits all pick metadata and unchosen variants.

## Usual mistakes

- Deleting variants yourself: leave the choice to the reviewer so `picks-resolved.yaml` records it.
- Resolving a pick or editing `picks-resolved.yaml`: it is the reviewer's record.
- Mapping letters in `why` to `variants` order: letters follow shuffled `shown`.
- Leaving `rejected:` on a redone slide: remove it or the preview keeps hiding the slide.
- Putting a recommendation in `intent`: state what it shows, not why it's better.
- Listing a variant in both `slides` and `picks.yaml`: list `pick: <id>` only.
- Offering 1 variant (list the slide directly) or 4 / padded filler (offer 2–3).
