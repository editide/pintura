# comments

Reviewers' comments live in `comments.yaml` beside `presentation.yaml`, never inside slide files.

## Working through them

```bash
pintura presentations/q3 --comments
pintura presentations/q3 --comments --all
pintura presentations/q3 --comments --json
```

`--comments` lists open comments in slide order with the file and line of each target.
`--all` includes `done`/`skipped` entries, and `--slides 3-5` filters by slide.
Act on each open comment and mark it in `comments.yaml` with `done:` (what changed) or `skipped:` (why not), and leave the entry for the reviewer to resolve or reply.
If a comment has `replies`, act on the last reply and mark that reply `done:` or `skipped:` instead of the parent comment.
A reply with `revert: true` asks to undo the prior change (for the reason in `text`, if any).
Restore what was replaced and mark the reply `done:`.
Resolve only comments the reviewer names, using `--resolve`.
If asked to clear comments, list those marked `done:` and let the reviewer resolve them from their pins so `accepted` reflects their review.
Never delete an entry by hand.
An empty file means no comments.

## Resolved comments

```bash
pintura presentations/q3 --resolve k3fq,m7wd
pintura presentations/q3 --comments --resolved
pintura presentations/q3 --comments --resolved --slides revenue --last 5
```

Resolving moves a comment and its thread to `comments-resolved.yaml` under `resolved` (`by`, `date`, `rev`, `uncommitted`, `outcome`):

| Outcome | Meaning |
| --- | --- |
| `accepted` | Resolved after first `done:` with no reply. |
| `partly` | Had a reply before resolution. |
| `reverted` | Had a `revert: true` reply. |
| `skipped` | Resolved after `skipped:` with no reply. |
| `withdrawn` | Resolved while still open. |
| `removed` | Slide deleted in the preview. |

`--comments --resolved` lists resolved threads in resolution order (`--slides <list>` matches current, renamed, or deleted stems; `--last <n>` shows the last `n`).
Commit both files with the slides (`--check` warns if either is untracked in git).
Ids are never reused across open and resolved comments.
Comments are excluded from export and `--diff`.

## Keys

| Key | Value |
| --- | --- |
| `id` | Four letters/digits, unique across open and resolved comments. |
| `slide` | Slide file stem. |
| `element` | Element id, `title`, or placeholder name; omitted for slide-level comments. |
| `at` | `[x, y]` pt from element top-left (or slide top-left). |
| `by` | Author. |
| `date` | Timestamp, e.g. `2026-10-07 14:03`. |
| `rev` | Commit hash when written (absent outside git); commit each round before review so `rev` matches what was seen. |
| `uncommitted` | `true` if the slide or shared files (theme, `presentation.yaml`) differed from `rev`. |
| `text` | Reviewer's request. |
| `done` | What the agent changed. |
| `skipped` | Why the agent didn't act (`done` or `skipped`, never both). |
| `replies` | Ordered list of `{ by, date, rev, uncommitted, text, done, skipped, revert }`; `revert: true` requests undo (`text` optional); a reply follows only `done`/`skipped`, and `revert` follows only `done`. |
| `resolved` | Only in `comments-resolved.yaml`: `{ by, date, rev, uncommitted, outcome }`. |

## Example

```yaml
- id: k3fq
  slide: revenue
  element: chart
  at: [152, 125.4]
  by: Ana
  date: 2026-10-07 14:03
  text: The 2023 label is wrong
  done: Relabelled 2023 bar from book's 2023 column

- id: p2xa
  slide: revenue
  at: [480, 300]
  by: Ana
  date: 2026-10-07 14:05
  text: |-
    Too empty.
    Add the margin chart from the book.

- id: m7wd
  slide: revenue
  element: total
  at: [20, 10]
  by: Ana
  date: 2026-10-07 14:08
  text: Say the growth too
  done: Added "up 33% on 2024"
  replies:
    - { by: Ana, date: "2026-10-07 16:20", text: Put it on its own line, done: Moved growth to second line }
    - { by: Ana, date: "2026-10-07 16:45", revert: true, text: One line read better }
```

## Usual mistakes

- Deleting a finished comment: mark `done:` and let the reviewer resolve it.
- Deleting a comment to clear it: use `--resolve` so the thread stays in `comments-resolved.yaml`.
- Resolving all done comments when asked to clear: resolve only reviewer-named ids and list the rest.
- Editing `comments-resolved.yaml`: leave it to `--resolve` and the preview.
- Overwriting `text` to say it's done: keep the reviewer's `text` and add `done:`.
- Marking the parent comment `done:` when its last reply is open: mark the reply.
- Renaming a slide without updating `comments.yaml`: update `slide` (or `element`) or `--check` warns.
- Putting comments in slide YAML: comments belong in `comments.yaml`.
