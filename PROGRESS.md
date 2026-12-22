# PROGRESS

## Goal
Rebase PR #133 (`feat/voxel-props`, voxel structures + seeded frontier placement) onto post-#136 `main` (`72cb358`), resolve conflicts, bump `GENERATOR_VERSION` 33→34, pass all five gates, push with `--force-with-lease`, and update the PR body so the owner can merge on top of #136.

## Decisions
- Rebase (not merge): clean history for the 2-commit branch; force-push with `--force-with-lease` updates PR #133 in place.
- `PoiKind` union in `world.rs`: keep #136's 12 variants (wire indices stable), append #133's `Landmark`/`Hamlet` → 14 total. `WaterTower` existed on both sides; #136's wins.
- `frontier.rs`: #136's village/landmark rework is the base; re-apply #133's wiring on top — `pub(crate) mix`, `pub(super) fields`, `props: PropField`, `place_props` in `new()`, `pois()` extends with `props::pois`, `terrain_base` f32 split (props.rs samples terrain; `terrain` wrapper rounds), `props.near` tree suppression, `build_props` stamped after decor.
- `map_ui.rs`: keep #136's styles (`WaterTower` → `Glyph::Tower`); `Landmark` → `Glyph::Windpump` (large windmill), `Hamlet` → `Glyph::House`.
- GENERATOR_VERSION 33→34: both PRs bumped 32→33 with different content; git auto-merged the identical edit, and the cache fingerprint hashes the version only — the second merge must bump or players keep stale caches.
- Phantom test cleared: `voxel-props::tests::unknown_name_panics_with_the_registry` never failed on CI. Run 50191747911's only failures (both platforms) were the pre-existing hill test, fixed on main by #136 (`cf7e9af`). The panic text in the log is captured stderr from the *passing* `catch_unwind` test. No code fix needed.
- Deferred owner-feedback follow-ups (doors, crop-free footprints, windmill placement/rotor, bush redesign) stay OUT of this branch.

## Key code
- `engine/crates/voxel-walkable-map/src/generate/frontier.rs` — merged placement (stations/villages/landmarks/fields + props).
- `engine/crates/voxel-walkable-map/src/generate/props.rs` — #133's seeded placement, unchanged by the rebase.
- `engine/crates/voxel-walkable-map/src/world.rs` — `PoiKind` (14 variants, `ALL: [PoiKind; 14]`).
- `engine/crates/voxel-walkable-map/src/cache.rs` — `GENERATOR_VERSION = 34`.
- `game/src/map_ui.rs` — `poi_style` for all 14 kinds.
- Untracked root junk (`*.bundle`, `*.patch`, `renders/`, `releases/`, `artifacts/`, `"how --stat 4a63fb7"`) must never be committed.

## Done
- Rebase complete: `20b5cf7` (code+docs, includes a fixup for an orphaned brace left in the tree-scatter hunk), `83f0910` (PR record), `2a106f3` (version 34) on top of `72cb358`.
- 9 conflicts resolved (docs ×4, `generate.rs`, `frontier.rs`, `world.rs`, `map_ui.rs`).
- fmt ✓, clippy `--workspace --all-targets -D warnings` ✓.

## Failed
- (nothing)

## Next
1. Finish gates: `cargo test --workspace` (running), voxelize 46, server 45.
2. Commit memory docs (CHANGELOG entry written; PROGRESS/HANDOFF updated), then `git push --force-with-lease origin feat/voxel-props`.
3. Update PR #133 body (rebase note, version 34, phantom-test note); watch CI — if it fails twice on the same problem, stop and ask the owner.
4. After merge: owner in-game review of frontier props (cache regenerates once at version 34).