# In-game changelog — contract + agent workflow

The game shows a **Changelog** panel (main-menu entry, and auto-popup once per
update) listing every merged PR, newest first. This doc is the contract for the
data file **and** the prompt an agent follows to compile/update it. Read this
whole file before editing anything.

## Files

| Path | Role |
|---|---|
| [assets/changelog/ingame_changelog.md](../../assets/changelog/ingame_changelog.md) | The data. Embedded via `include_str!` in `game/src/changelog.rs`. **Newest release first.** |
| `game/src/version.rs` | `BUILD` const (the PR number of the PR shipping the change), `version_line()`, and the `version.txt` acknowledgement file helpers. |
| `game/src/changelog.rs` | Strict lazy parser (`ChangelogDoc`) + `Category`/`Release` types. Parse errors carry line numbers. |
| `game/src/changelog_ui.rs` | The panel: accordion rows (one expanded at a time), category colours, X + Okay, smooth wheel scroll, lazy loading, scissor-clipped list. |
| `game/src/menu.rs` | `Entry::Changelog`, `Phase::Changelog`, auto-popup, version string bottom-right. |

## Data file format (STRICT)

One release per `##` block. The parser is strict: a violation fails
`cargo test -p voxel_game`, which is how a bad edit is caught.

```markdown
<!-- optional comment lines are allowed -->

## 118 — Windows gamepad and steering-wheel support
2026-12-16
One-to-three-sentence player-facing summary of the update.

### What's New?
- First bullet (one line; may be long — the game wraps it).
- Second bullet.

### What has changed?
- A bullet about an existing behaviour that changed.

### What has been removed?
- A bullet about something removed.
```

Rules:

1. `## <build> — <title>` — build = the PR number, then an em dash `—`
   (`-` and `--` are also accepted and normalised), then the title.
2. Second line: the merge date, `YYYY-MM-DD`.
3. Summary: free text until the first `###`/`##`/EOF, joined into one paragraph.
4. Category headers are **exactly** `### What's New?`,
   `### What has changed?`, `### What has been removed?`, in that order.
   **Omit a category entirely when it has no content** — never leave an empty
   section. A `###` header with zero bullets is a parse error.
5. Bullets start with `- `. A continuation line (not starting with `-`, `###`,
   `##`, or a date) is appended to the previous bullet.
6. Builds are **strictly descending** (newest first); duplicates are an error.
7. Every merged PR gets exactly one row — including CI/docs/internal PRs (give
   those a single plain-language bullet under *What has changed?*). Revert PRs
   get a row stating explicitly what was reverted/restored.

## Style rules

- **Player-facing**: describe what the player sees/gets, not internal
  architecture. No crate names (`voxel-march`), no work-package IDs (`WP-E05`),
  no branch names, no `cursor/` prefixes.
- **British English** (colour, centre, behaviour) to match the rest of `docs/`.
- Concise but concrete: numbers, keys, mechanics from the PR body.
- Summarise **strictly from the PR data** — never invent features.

## Version + acknowledgement semantics

- `version.rs` holds `pub const BUILD: u32`. **BUILD must equal the PR number of
  the PR shipping the change.** Bump it when you open a new PR — predict the
  number as *(latest PR + 1)* and update both changelogs **before** opening the
  PR. Full release workflow (changelogs first, packaging, GitHub Releases,
  release-notes aggregation): [docs/RELEASING.md](../RELEASING.md).
- The main menu shows `Game Version: ALPHA V1.0.<BUILD>` bottom-right.
- Acknowledgement is a plain file `version.txt` in the portable data folder
  (`<exe dir>/game_data/`) holding the build number. On startup the
  game compares it to `BUILD`: missing, corrupt or different → the changelog
  auto-opens once. Closing it (X / Okay / Esc) writes `BUILD` to the file.
  Worst case (file deleted) the changelog simply shows again — harmless. Test
  runs (`NO_SAVE`) never write it.

## Workflow for an agent updating the changelog

Run this as a **subagent with a fresh context** so it works through the PRs
systematically without hallucinating.

1. **Find the range**: the highest build already in the data file →
   `gh pr list --state merged --limit 300 --json number,title,mergedAt`.
   Only PRs merged since the last row need rows.
2. **Per PR (batch ~10, descending)**: `gh pr view N --json title,body,mergedAt`.
   If the body is thin, fall back to `gh pr view N --json commits,files`.
   Summarise strictly from that data; classify bullets into the three categories
   (omit empty ones); write the row.
3. **Write**: the data file is newest-first — new rows go at the **top**. When
   compiling a bulk range, process descending and append so the file stays
   newest-first; every intermediate write must be a complete valid file.
4. **Bump `BUILD`** in `version.rs` to the new PR number and add the row for the
   current PR (its own description).
5. **Verify**: `cargo test -p voxel_game` (parser tests), then the repo gate
   (`cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D
   warnings`, `cargo test --workspace`). Capture the panel to eyeball it:
   `voxel_game --ui-screen changelog --capture changelog.ppm`.

## Formatting capabilities available in-game

- Bold face (Liberation Sans Bold) for the version label and category headers.
- Category colours: *What's New?* green (`theme::GOOD`), *What has changed?*
  blue (`theme::INFO`), *What has been removed?* red (`theme::BAD`).
- `• ` bullets, greedy word-wrap (`theme::wrap`), chevron collapse/expand,
  gold panel header with `Icon::Scroll`.
- Bullets are plain text in v1 — no inline `**bold**` markup (the parser does
  not parse inline formatting). Keep bullets to one logical line.
- The list is scissor-clipped to its viewport (`UiDraw::begin_clip`):
  scrolling text never paints over the header, the Okay button or the panel
  edges.
- The newest release's row is highlighted with a 2px lime glowing border
  (`theme::LIME`); every other entry gets a thin 1px rounded border.
- Accordion: expanding an entry collapses all others (click a header or
  press Enter/Space). Wheel scroll eases toward its target instead of
  jumping.

## Related

- [MENUS_AND_FLOW.md](MENUS_AND_FLOW.md) — where the panel sits in the flow.
- [../../AI/CHANGELOG.md](../../AI/CHANGELOG.md) — the repo's own append-only
  dev changelog (different audience; do not confuse the two).
