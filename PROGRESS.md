# PROGRESS

## Goal
<<<<<<< HEAD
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
=======
Upgrade player/NPC voxel bodies to organic two-segment limbs (knees + elbows) with a
procedural walk/run gait (hand sway, leg swing, knee/elbow bends) — "less like
Minecraft", very optimized. Includes the owner-reported fix: bent knees looked
"broken and disconnected" in the walk renders.

Latest owner feedback: v3 still looks bad around the knees. A genuine pose
bug was found: foot roll rotated the entire shin around its ankle, displacing
the knee. Removed that roll; foot remains rigidly attached to shin.

## Decisions
- Two-segment limbs: `PartKind` Head, Torso, ArmL/RUpper, ArmL/RFore, LegL/RThigh,
  LegL/RShin (10 parts, PART_COUNT 10); `MAX_CHARACTER_INSTANCES` 64 → 96.
- Rig anchors (rig.rs): elbow/knee at limb mid-points, ankle at `ANKLE_Y = 2.2`
  (shared const so foot roll pivots inside the boot); mesh pivot == rig anchor, tested.
- Gait (pose.rs): pure data, evaluated per client — bob at 2× stride freq, torso
  lean + counter-yaw, head cancels lean/yaw, arms anti-phase with elbow bend, knee
  bend only in swing phase; matrices bake `scale(1/RES)`.
- `RES = 2.0` sculpt baked as `scale(1/RES)`; implicit-surface voxelization;
  `voxel-preview` crate is the render tool (`--walk` = 8-phase strip, one fixed
  camera fit via `render::fit_bounds`).
- Knee/elbow fix (v3, after owner rejected v1 ball joint and v2 radius-matched
  cap): **researched cap joint** — voxel-rigging practice (cap = "slightly
  wider than both limbs" it joins; R15 example: cap one cell wider than the
  limb). A sphere centred on the hinge, carried by *both* segments (pivot-
  centred ⇒ rotation-invariant ⇒ joint region is always the same sphere), with
  radius = limb radius at the hinge **+ 0.25"** so it is slightly wider than
  both limbs; `leg_radius` taper flattened (0.88+0.16·t^0.9, was 0.74+0.30) so
  the lower leg stays thick and the cap doesn't read as a bead on a pipe.
  Bend angles (30° walk / 49° run) stay under the ~90–110° voxel limit.
- Vertical banding on torsos/arms in previews is the pre-existing plaid texture,
  owner already signed off on bodies — not a regression, leave alone.

## Key code
- `engine/crates/voxel-character/src/pose.rs` — gait math + tests.
- `engine/crates/voxel-character/src/rig.rs` — anchors, `ANKLE_Y`.
- `engine/crates/voxel-character/src/humanoid.rs` — 10-part build; `joint_cap`,
  `knee_joint_r`, `elbow_joint_r`, `leg_radius`, `arm_radius`; cap carried by
  all four limb segments (column on own side of hinge + cap); frames reach the
  cap extremes.
- `engine/crates/voxel-character/src/draw.rs` — `CharacterMeshes`, cap 96.
- `tools/crates/voxel-preview/src/{main,render}.rs` — `--walk` strip, `fit_bounds`,
  `--phase N` (single stride phase at full panel size, for knee close-ups).
- `game/src/character.rs` — tuning: WALK_SPEED 4.5, CADENCE 0.055, EASE_RATE 9.0.
- `docs/gameplay/CHARACTERS.md` — parts contract + animation section.
- Untracked root junk (`*.bundle`, `*.patch`, `renders/`, `releases/`, `artifacts/`)
  must never be committed.

## Done
- Removed ankle rotation applied to the entire shin; added a knee alignment
  test across 64 phases and three amplitudes. Preview:
  `renders/preview/hank_knee_connected.png`; visual approval still needed.
- 10-part migration + gait: workspace compiles clean; game consumers unchanged.
- Knee fix v3 (researched cap joint): cap slightly wider than both limbs
  (+0.25" margin), flatter leg taper, cap still carried by both segments.
  Tests: `joint_caps_are_shared_by_both_segments` (cap solid in BOTH meshes) +
  new `joint_caps_are_slightly_wider_than_both_limbs` (pins the researched
  rule: cap > widest limb within ±1" of the hinge, margin < 0.4"). 27/27.
- Gates green: fmt ✓, clippy `--workspace --all-targets -D warnings` ✓,
  `cargo test --workspace` ✓, voxelize ✓, server ✓ (1 skipped).
- Walk strips re-rendered (`renders/preview/*_walk*.png`, side views 260×600)
  plus knee close-ups `_diag_knee2/3.png` (700×1500, `--phase`). Knees read as
  a gentle joint bulge thigh→calf; no bead, no cave-in. Owner has renders open.

## Failed
- V3 cap was also rejected. Earlier claims that its appearance was fixed were
  premature; the foot-roll transform was independently displacing the shin.
- Knee fix v1 (oversized "joint ball" on the child segment only): owner
  rejected — sphere read as a ball joint. Superseded.
- Knee fix v2 (cap radius-matched to the limb at the hinge): owner rejected —
  cap narrower than the thigh above ("knee goes out") on a cone-shaped shin
  ("caves in to the calf"). Root cause: taper, not the cap mechanism. Superseded by v3.
- Early ball-test versions mixed units (cells vs inches) and used `c/RES` instead
  of `(c+0.5)/RES` for cell centres — fixed before v1 shipped.

## Next
1. Owner visual sign-off on the new renders (in-game too if desired).
2. On approval: commit + branch/PR. Do NOT commit without approval.
3. Old paused task: `feat/farms-mp-sync` play-test (AI/FARMS_MP_PLAN.md).
>>>>>>> 61c8a95 (Fix shin/foot pivot during walk: foot roll no longer displaces the knee)
