# Release workflow — agent prompt

**This file is a prompt: follow it step by step when the owner asks for a new
release ("ship a release", "make a PR + release", "the code changed, release
it").** Every step lists the exact commands. Rules that must never break:

- **BUILD is the single source of the version.** `game/src/version.rs`
  `pub const BUILD: u32 = N;` — the main menu, the zip name, the GitHub
  release tag and the changelog rows all derive from it. Never hardcode a
  version anywhere else.
- **BUILD must equal the number of the PR that ships the change.** Predict it
  as *(latest PR number + 1)* before opening the PR (step 1), because the PR
  you are about to submit will be that number.
- **Changelogs come FIRST, the PR comes second.** Never open a release PR
  without the three version files already updated (step 2).
- **Never invent features.** Release notes and changelog rows are summarised
  strictly from PR data (`gh pr view` bodies/commits/files) and from the
  in-game changelog rows already compiled for those PRs.
- Run the full repo gauntlet (step 0) before packaging anything.

---

## Step 0 — Gauntlet green

From the repo root, all five must pass:

```
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
python -m unittest discover -s tools/voxelize
python -m unittest        (from the server/ folder)
```

Fix any failure before continuing. A release is cut from merged, green code.

## Step 1 — Pick the version number N = latest PR + 1

The number you ship equals the PR number the change will land under. GitHub
assigns PR numbers sequentially, so the PR you are about to open is *the
highest existing PR number + 1*:

```
gh pr list --repo WarBringerLT/Voxel-Game --state all --limit 100 --json number --jq ".[].number"
```

Take the **maximum** → that is `LATEST`. **N = LATEST + 1.**

Re-check immediately before `gh pr create` (step 3): if another PR was opened
in the meantime and `LATEST` moved, recompute `N` and redo step 2 with the new
number *before* opening the PR. Never merge a PR whose BUILD disagrees with
its own PR number.

## Step 2 — Update the changelogs + version files to N (before the PR)

Three files, all describing the **upcoming** version N:

1. **`game/src/version.rs`** — set `pub const BUILD: u32 = N;`.
2. **`assets/changelog/ingame_changelog.md`** — the player-facing data file
   (newest release first). Add the `## N — <title>` block at the **top**
   following the STRICT format in [docs/ux/INGAME_CHANGELOG.md](ux/INGAME_CHANGELOG.md):
   em-dash title line, `YYYY-MM-DD` date, 1–3 sentence summary, then the
   category headers `### What's New?` / `### What has changed?` /
   `### What has been removed?` (omit empty categories). Player-facing
   British English; no crate names, no work-package IDs, no branch names.
3. **`CHANGELOG.md`** (repo root) — the long-form developer record. Add the
   `## N — <title>` section at the top: dates, branch, plan/SSOT references,
   summary and the per-phase detail behind the in-game bullets.

Verify the in-game changelog edit (the parser is strict and will fail loudly):

```
cargo test -p voxel_game
voxel_game --ui-screen changelog --capture changelog.ppm   (debug build; eyeball the panel)
```

Commit these on the feature branch — **not** on `main` directly.

## Step 3 — Open the PR

```
git switch -c <feature-branch>        (if not already on it)
git push -u origin <feature-branch>
gh pr create --repo WarBringerLT/Voxel-Game --title "<title> (build N)" --body "<summary + test plan>"
```

Re-run the step-1 query: if the highest PR number is still `LATEST`, the new
PR is `N` as planned. Confirm the printed PR number equals `N`. If it does
not, close/recreate or renumber (step 2) before merging.

## Step 4 — Aggregate the release notes (every PR since the previous release)

The GitHub release for version N must contain **all** changes since the
previous released version, one short paragraph per change with its PR
reference. Example: the previous release was `v1.0.130` and the next is
`v1.0.138` → the `v1.0.138` notes cover every merged PR from 131 through 138.

1. **Find the previous release:**

   ```
   gh release list --repo WarBringerLT/Voxel-Game --limit 5
   ```

   The newest tag `v1.0.<P>` is the lower bound (PRs `<P+1> … <N>` are in
   range). If no release exists yet, range = all PRs listed in the in-game
   changelog.

2. **Collect the per-PR summaries.** The in-game changelog already has exactly
   one row per merged PR (build number = PR number): read the rows for
   builds `<P+1> … <N>` from `assets/changelog/ingame_changelog.md`. Each
   row's summary + bullets become one short entry. If a PR is missing a row
   (or rows are stale), fall back to
   `gh pr view <num> --repo WarBringerLT/Voxel-Game --json title,body,mergedAt`
   (and `--json commits,files` when the body is thin) and summarise strictly
   from that data.

3. **Write the notes file** (one or two plain sentences per change, each
   ending with the PR reference as a link; player-facing, British English, no
   crate/WP names — same style rules as the in-game changelog):

   ```markdown
   ## 138 — <headline of this release>

   - <1–2 sentence summary of the change> ([#138](https://github.com/WarBringerLT/Voxel-Game/pull/138))
   - <1–2 sentence summary of the change> ([#137](https://github.com/WarBringerLT/Voxel-Game/pull/137))
   ...
   ```

   Save it as `releases\ALPHA V1.0.N\release_notes_v1.0.N.md` (the
   `releases\` folder is untracked local output — never commit it).

## Step 5 — Package both zips

```
scripts\windows\build_release.bat                      (cargo build --release)
scripts\windows\package_release.bat                    (devbuild zip)
scripts\windows\package_release_production.bat         (production zip)
```

- Devbuild zip: `releases\ALPHA V1.0.N\Voxel-Game-ALPHA V1.0.N.zip`.
- Production zip: `releases\ALPHA V1.0.N\Voxel-Game-ALPHA V1.0.N_production.zip`
  — identical plus a `PRODUCTION.mode` marker next to the .exe. The game
  (`game/src/build_mode.rs`) sees the marker at startup and defaults to
  production mode: dev/test args are silently ignored with their values, the
  F8/dev menu and guest dev access are gated off. An explicit
  `--production-mode devbuild` argument still overrides; deleting the marker
  reverts the folder to devbuild.

## Step 6 — Merge, then publish

Merge the PR first (a release describes merged state), then publish with the
production bat passing the notes file — it creates the GitHub release
`v1.0.N` (tag pinned to `main`, title `Alpha Release v1.0.N`), attaches the
production zip and the devbuild zip, and uses the notes file as the body:

```
scripts\windows\package_release_production.bat "releases\ALPHA V1.0.N\release_notes_v1.0.N.md"
```

Manual equivalent (when `gh` is authenticated — `gh auth status`):

```
gh release create v1.0.N --repo WarBringerLT/Voxel-Game --target main --title "Alpha Release v1.0.N" --notes-file "releases\ALPHA V1.0.N\release_notes_v1.0.N.md" "releases\ALPHA V1.0.N\Voxel-Game-ALPHA V1.0.N_production.zip" "releases\ALPHA V1.0.N\Voxel-Game-ALPHA V1.0.N.zip"
```

If `v1.0.N` already exists: `gh release edit v1.0.N --notes-file <notes>` and
`gh release upload v1.0.N --clobber <zips>` instead.

## Step 7 — Verify

1. `gh release view v1.0.N --repo WarBringerLT/Voxel-Game` — notes body
   covers every PR since the previous release, both zips are listed as assets.
2. The main menu footer of the packaged build shows `Game Version: ALPHA V1.0.N`.
3. Production zip sanity: unzipped, the game starts locked (F8 does nothing,
   dev args have no effect); with the marker deleted it returns to devbuild.

## Related docs

- In-game changelog contract + compile workflow: [docs/ux/INGAME_CHANGELOG.md](ux/INGAME_CHANGELOG.md)
- Windows scripts: [scripts/windows/README.md](../scripts/windows/README.md)
- Production mode design: `game/src/build_mode.rs`, plan
  `C:\Users\WarBringerLT\.opencode\plan\voxel-game-production-gamedata-mpcache.md`
- Save/data locations: [docs/ux/SAVES.md](ux/SAVES.md)