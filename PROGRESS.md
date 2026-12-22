# PROGRESS

## Goal
Two uncommitted tasks on `main`, both code-complete and gated: (1) frontier map diversification — villages, landmarks, boulders, hay bales outside the designed farm; (2) renderer audit fixes in `voxel-march`. Prior walk/run animation work also uncommitted, awaiting owner visual review. Next: owner review → commit + PR.

## Decisions
- Frontier content is a pure function of seed + `GENERATOR_VERSION` (32 → 33 in `cache.rs`); `PoiKind` variants appended at the end (u8 wire index safe).
- Village geometry/templates in `generate/village.rs`; site placement (`place_villages`/`place_landmarks`, greedy spacing 12 000/16 000, caps 8 villages / 3 landmarks per kind) and `scatter_decor` (900-cube grid) in `generate/frontier.rs`. Yards/drives → `Surface::Yard`, landmark pads → `Surface::Hub`.
- Renderer fixes applied: audit items 1, 2, 4, 6, 7. Items 3 (`Scatter::flush` buffer churn) and 5 (`poll_uploads` budget order) investigated — no bug, no change (rationale in AI/CHANGELOG.md 2026-12-22 entry).
- Item 1: CPU `heightfield_cascade_lit` rewritten to mirror GPU `heightfield_lit` exactly (0.5 bias, `BRICK_SIZE` stride ×1.18, own-column skip, 48-cube crop exemption, reach break); `CascadeSplits` removed; `ShadowQuality::heightfield_taps` (16/28/36) replaces `near_taps`; new signature `(grid, pos, sun, technique, quality, reach)`.
- Item 7: colour attachments `LoadOp::Load` (fullscreen triangle writes every pixel); depth clear kept as defence. TAA accumulate clear is not redundant — untouched.
- Only workspace test failure is the **documented pre-existing** `voxel-vehicle sim::tests::drives_up_a_hill_instead_of_hitting_it` (PR #128; AI/CHANGELOG.md 2026-12-16).

## Key code
- `engine/crates/voxel-walkable-map/src/generate/{village,frontier}.rs` — frontier content + placement + tests.
- `engine/crates/voxel-walkable-map/src/{world.rs,cache.rs}` — `PoiKind` (12 variants), `GENERATOR_VERSION = 33`.
- `game/src/{map_ui.rs,theme.rs}` — `poi_style`, `Glyph::{Barn,Windpump,Tower}`.
- `engine/crates/voxel-march/src/shaders/march.wgsl` — depth computed before the `debug_mode == 3` early return (fixes stale `out.depth = 0` in step-readout mode).
- `engine/crates/voxel-march/src/renderer.rs` — eager `taa_pipeline` in `new()` (lazy block + `march_shader`/`march_layout` fields removed); colour `LoadOp::Load` in `draw()`; `ResidueWindow::tiles` is a `HashMap` diff map, `sync` clones once.
- `engine/crates/voxel-march/src/shadow.rs` + `lib.rs` — GPU-faithful shadow reference, new/rewritten tests.

## Done
- Frontier: 8 new frontier tests green; map crate 31 lib + 19 integration + 1 doctest green.
- Renderer: voxel-march 53 lib tests green (incl. 6 shadow tests: tower shadow, crop exemption, own-column skip, reach break, technique gates, open ground).
- All five gates pass: fmt ✓, clippy `--workspace --all-targets -D warnings` ✓ (fixed a redundant `as usize` cast in a frontier test), `cargo test --workspace` ✓ except documented hill test, voxelize 46 ✓, server 45 ✓ (1 skipped).
- AI/CHANGELOG.md + AI/HANDOFF.md updated (2026-12-22 entries; generator version line 31 → 33).

## Failed
- (nothing new)

## Next
1. Owner review: frontier villages/landmarks in-game + renderer fixes (esp. shadow look — CPU reference is test-only, GPU behaviour unchanged); walk/run animation visual review.
2. Owner go-ahead → commit (likely two commits or one; untracked `renders/`, `releases/`, `*.bundle`, `*.patch` stay out) + PR.