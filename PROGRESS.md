# PROGRESS

## Goal
PR #136 (branch `feat/hq-bodies-frontier-renderer-audit`, opened 2026-12-22) carries three completed work streams: (1) frontier map diversification — villages, landmarks, boulders, hay bales; (2) renderer audit fixes in `voxel-march`; (3) the walk/run animation + HQ bodies from 2026-12-21 — plus the fix for the pre-existing red hill-climb vehicle test that failed Windows CI on this PR and a net-loopback test timeout hardening for loaded CI runners. All gates green; CI green on rerun; awaiting owner review → merge.

## Decisions
- Frontier content is a pure function of seed + `GENERATOR_VERSION` (32 → 33 in `cache.rs`); `PoiKind` variants appended at the end (u8 wire index safe).
- Village geometry/templates in `generate/village.rs`; site placement (`place_villages`/`place_landmarks`, greedy spacing 12 000/16 000, caps 8 villages / 3 landmarks per kind) and `scatter_decor` (900-cube grid) in `generate/frontier.rs`. Yards/drives → `Surface::Yard`, landmark pads → `Surface::Hub`.
- Renderer fixes applied: audit items 1, 2, 4, 6, 7. Items 3 (`Scatter::flush` buffer churn) and 5 (`poll_uploads` budget order) investigated — no bug, no change (rationale in AI/CHANGELOG.md 2026-12-22 entry).
- Item 1: CPU `heightfield_cascade_lit` rewritten to mirror GPU `heightfield_lit` exactly (0.5 bias, `BRICK_SIZE` stride ×1.18, own-column skip, 48-cube crop exemption, reach break); `CascadeSplits` removed; `ShadowQuality::heightfield_taps` (16/28/36) replaces `near_taps`; new signature `(grid, pos, sun, technique, quality, reach)`.
- Item 7: colour attachments `LoadOp::Load` (fullscreen triangle writes every pixel); depth clear kept as defence. TAA accumulate clear is not redundant — untouched.
- Hill test (`drives_up_a_hill_instead_of_hitting_it`, red on `main` CI since PR #128): fixed in this branch. Root cause — the contact frame pitches the hull nose-up on the slope, the hull's rear-bottom corner dips into the flat ground behind, and `classify_sample`'s bank window (anchored to the rotated frame plane) called that ground an `Obstacle` → bounce/recoil oscillation. Fix: anchor `TerrainTest.plane_y` to the lowest wheel ground contact (`sim.rs::scan_hull`).

## Key code
- `engine/crates/voxel-walkable-map/src/generate/{village,frontier}.rs` — frontier content + placement + tests.
- `engine/crates/voxel-walkable-map/src/{world.rs,cache.rs}` — `PoiKind` (12 variants), `GENERATOR_VERSION = 33`.
- `game/src/{map_ui.rs,theme.rs}` — `poi_style`, `Glyph::{Barn,Windpump,Tower}`.
- `engine/crates/voxel-march/src/shaders/march.wgsl` — depth computed before the `debug_mode == 3` early return (fixes stale `out.depth = 0` in step-readout mode).
- `engine/crates/voxel-march/src/renderer.rs` — eager `taa_pipeline` in `new()` (lazy block + `march_shader`/`march_layout` fields removed); colour `LoadOp::Load` in `draw()`; `ResidueWindow::tiles` is a `HashMap` diff map, `sync` clones once.
- `engine/crates/voxel-march/src/shadow.rs` + `lib.rs` — GPU-faithful shadow reference, new/rewritten tests.
- `engine/crates/voxel-vehicle/src/sim.rs` — `scan_hull` TerrainTest `plane_y` = `min(wheel_y)` (hill-climb fix).

## Done
- Frontier: 8 new frontier tests green; map crate 31 lib + 19 integration + 1 doctest green.
- Renderer: voxel-march 53 lib tests green (incl. 6 shadow tests: tower shadow, crop exemption, own-column skip, reach break, technique gates, open ground).
- Hill test fixed: `drives_up_a_hill_instead_of_hitting_it` green (tractor climbs with 0 bumps, reaches the plateau); all three hill tests pass. Confirmed on Windows + Linux CI.
- Net loopback flake fixed: `many_field_ops_are_split_and_arrive_whole` timed out on its first-ever CI run (4 s budget starved on a throttled Linux runner; rerun passed untouched). `wait`/`until` budget `T` 4 s → 30 s (`game/src/net/tests.rs`).
- All five gates pass with **zero** failures: fmt ✓, clippy `--workspace --all-targets -D warnings` ✓, `cargo test --workspace` ✓, voxelize 46 ✓, server 45 ✓ (1 skipped).
- AI/CHANGELOG.md + AI/HANDOFF.md updated (2026-12-22 entries; generator version line 31 → 33).

## Failed
- (nothing new)

## Next
1. Owner review of PR #136: frontier villages/landmarks in-game (new `GENERATOR_VERSION` regenerates the farm cache once) + renderer fixes (esp. shadow look — the CPU reference is test-only, GPU behaviour unchanged); walk/run animation visual review. CI on the PR should be fully green now (hill test fixed).
2. On approval → merge. Untracked `renders/`, `releases/`, `*.bundle`, `*.patch` stay out of git.