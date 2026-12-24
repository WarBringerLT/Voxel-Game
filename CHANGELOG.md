# Changelog

Long-form, developer-facing record of the game's updates. The
player-facing history shown in the Changelog panel lives in
`assets/changelog/ingame_changelog.md` (contract:
`docs/ux/INGAME_CHANGELOG.md`); this file carries the detail behind
each build.

---

## 137 — View distance / LOD residency overhaul

**Dates:** planned 2026-12-22, implemented 2026-12-23 … 2026-12-24.
**Branch:** `feat/render-distance-lod` (from `feat/voxel-props` @
`155ee47`). **Plan:** `docs/research/RENDER_DISTANCE_PLAN.md` (v2,
owner-approved). **Task SSOT + checkpoint log:**
`AI/PR_RENDER_DISTANCE_TASKS.md`. **Owner verification package:**
`AI/OWNER_VERIFICATION_RENDER_DISTANCE.md`. **Measured results:**
`docs/architecture/PERFORMANCE.md` ("Render-distance overhaul —
measured results").

### Summary

The open world's streaming/residency system was rebuilt so the big
view-distance presets are actually usable on a 6 GB graphics card.
The three headline problems are fixed: the `MAX_RESIDENT_BRICKS full;
dropped BrickPos` log spam is gone (distance-ranked eviction instead),
big view distances no longer collapse the 1 % low-FPS row (RAM + GPU
coarse tiers cut far-band cost, and the worst-case ray-step tail is
bounded), and the two competing distance settings are unified into one
"View distance" slider + preset cycle. An unplanned but important
regression fix (T1.10) removed a loading-screen deadlock that made
Far / Very far / Extreme hang forever on dense maps — introduced by
Phase 1's own eviction and caught by the Phase 3 probe harness.

### Phase 1 — residency core & eviction (T1.1–T1.9)

- Water-mark eviction in `engine/crates/voxel-upload/src/resident.rs`:
  above `EVICT_HIGH_WATER` (0.85) of the 4,194,304-brick atlas,
  distance-ranked bricks are evicted down toward `EVICT_LOW_WATER`
  (0.60); drops only when the atlas is truly full after eviction.
  The old "atlas full → drop every new brick" spam path is retired.
- Deadlock convergence test
  (`engine/crates/voxel-upload/tests/eviction_convergence.rs`): the
  drain always settles; proven for every start state.
- Water marks propagate correctly through streaming (no stale
  resident counts after drops).
- New **Mid** distance preset (the ladder is now Near, Mid, Normal,
  Far, VeryFar, Extreme) and the **unified distance UI**: the old
  "Render distance" row is replaced by one "View distance" slider
  (50–200 %, step 5 %) plus a preset cycle button; old saves migrate
  one-way to the new scale.
- Log hygiene: the drop path logs at a bounded rate; `MAX_RESIDENT_
  BRICKS` no longer appears as per-brick spam.

### Phase 2a — RAM macro tier (T2.1–T2.2)

- `engine/crates/voxel-stream/src/macros.rs`: a coarse occupancy tier
  in system RAM — one 8,200-byte summary per 8×8-block span
  (~727 MiB at the Extreme disc, ≈3 % of the machine band).
- Frontier mirror residency + one-shot farm seeding so a fresh world
  has macro coverage immediately; dirty fan-out propagates player and
  machinery edits into the summaries (`MacroWindow::sync_dirty`).

### Phase 2b — GPU coarse tier (T2.3–T2.6)

- `engine/crates/voxel-upload/src/macro_words.rs` +
  `engine/crates/voxel-march`: a dense toroidal i32 word grid on the
  GPU — one uniform (432 bytes) + one binding (24) per frame,
  `macro_word_at` lookup, grid side sized per preset
  (`macro_grid_side`: 192 at Normal, 360 at Extreme; pin test
  `macro_grid_side_covers_every_preset`). GPU cost: 90 KiB–1.89 MiB
  per preset.
- The far-band sampling chain (fine → coarse fallback, 4 steps) ships
  conservative: the macro word is a safety net, not the daily path
  (tint-oracle parity proof, zero-diff A/B captures).
- Drain off-by-one fixed (`macro_superseded_prefix`: `p+1` →
  `rposition(whole)`) with a regression test.
- Aliasing invariant test (`macro_grid_aliasing_invariant_holds`);
  runtime `aliases` counter must stay 0 (logged on world Drop).

### Phase 3 — marcher cost (T3.1–T3.3)

- **T3.1 far-band step budget** (`march.wgsl`, `FAR_STEP_BUDGET =
  128`): rays entering the coarse band get coarse-entry + 128 steps
  instead of the full `MAX_STEPS = 512`; the near band is untouched
  (shadow rays pass `far_budget = 0`). Truncation falls through to the
  standard `trace_miss` fog/sky path at the cut distance; a dither
  (gated on beam-proven air, zero when the beam is off) decorrelates
  the cut for temporal upscaling.
- **T3.2 sky/miss shortcut** (`macro_path_proven`): a ray whose entire
  in-clip path is macro-proven-solid-and-clear (every crossed 64-cube
  cell non-empty AND the ray strictly above each cell's max solid Y,
  bounded by `MACRO_PROOF_MAX_CELLS = 256`) terminates at proof entry.
  Conservative in both directions — empty words are never trusted, any
  dip below a word fails the proof, exhaustion fails safe. Whole-path
  reformulation of the plan's disc-edge wording (accepted deviation —
  safe first consumer; CP3 tint oracle showed the macro word was never
  sampled in static scenes).
- **T3.3 evidence** (harness toggles `CAPTURE_STEPS` /
  `CAPTURE_JITTER` / `CAPTURE_VIEWS` / `CAPTURE_TAG` in
  `capture_walkable.rs`, both before/after builds):
  - Step histogram: max 512–519 → coarse-entry + 128 (aerial
    512 → 130, road 306 → 194, standing 317 → 175); the >128 tail is
    legitimate near-band rays.
  - Colour diff: 6/10 views pixel-identical; worst 0.831 % (standing),
    all horizon-band-localised; sky top-third 0.0000 % (seam gate ✓).
  - Shimmer A/B (8 forced jitter phases): flips ±1.3 pp, worst-case
    firefly deltas identical (203/205/232/236) — no firefly explosion.
  - 1080p Extreme probes: 33.15/33.29/33.25 ms before vs
    34.79/31.98/31.24 ms after — **within the ±1.5 ms noise band**.
    Framed honestly (PERFORMANCE.md): Phase 3 is a tail/cost-model
    change, not an FPS win; the wins are playability and the bounded
    worst case.

### Regression fix — T1.10 loading deadlock (Option B)

- **Bug (Phase 1 regression, found during T3.3 probing):** the
  loading gate (`game/src/loading.rs:578`, `resident >= expected`)
  demanded the whole initial window resident, but Phase 1 eviction
  drains toward 60 % whenever resident exceeds 85 % of capacity.
  Extreme's window (3,725,315) exceeded the high water (3,565,158) →
  unsatisfiable gate → loading screen hangs forever. Far/VeryFar
  affected on dense maps; Normal/Mid unaffected (which is why CP1's
  tests and the 6 GB auto-preset never hit it).
- **Fix (root cause, not the gate):** the streamer's requested GPU
  window is capped at `high_water_bricks(MAX_RESIDENT_BRICKS)` at both
  budget-assignment sites (`engine/crates/voxel-upload/src/stream.rs`
  `new()` and `set_limits()`), reusing the Phase 1 constants; the
  loading gate is unchanged. Pin test
  `window_budget_is_capped_at_eviction_high_water` covers every budget
  path (Near, Normal, `FINE_BUDGET_CAP` far presets, full atlas,
  pathological) at both sites on a dense map where the cap binds.
  End-to-end proof: the Extreme probe completes instead of hanging.
- **Honest record:** CP1's eviction-convergence tests never covered the
  loading-gate interaction (verification gap, recorded in
  `PROGRESS.md` Failed + SSOT + HANDOFF). Lesson: residency-gate
  changes need end-to-end load tests at the cap presets.

### Known watch items (owner decisions pending)

- **Zero-headroom churn:** at Extreme the capped window sits exactly at
  the eviction high water, so heavy motion drains/refills it (observed
  once as ~135 k dropped bricks + a 100 ms sim stall in an automated
  probe). Left as-is by decision: the Normal auto-path has ~27 %
  headroom and never trips it, and the drain is rate-limited and
  convergence-tested. Concrete follow-up if the owner's manual Extreme
  run hitches: window ≤ high water × ~0.95.
- **T5.4 ladder extension:** one intermediate preset between Mid and
  Far (drop ≈ 13 k cubes; 0.69 MiB GPU word grid, ~1.0 GiB RAM).
- **Macro-first fallback reorder:** deferred at CP3 — the conservative
  fine-first chain ships; revisit only on observed far-band artifacts.
- **FSR / upscaling changes:** deferred until explicit owner go-ahead.

### Verification

- All five repo gates green at CP5 (and independently re-run by the
  orchestrator at every checkpoint CP1–CP5): `cargo fmt --all -- --
  check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace` (1,081 passed, 0 failed, 71 binaries),
  `python -m unittest discover -s tools/voxelize` (46 OK),
  `python -m unittest` (server, 45 OK, 1 skipped).
- `headless_march` 5/5 against the byte-verified Phase 3 library;
  `upload_bench` green after every shader edit.
- Automated evidence (temporary storage — copy out if kept):
  `%TEMP%\opencode\t3_evidence\` (before/after captures, step
  histograms, 8-phase jitter A/B, probe logs) and
  `%TEMP%\opencode\t3_backup\` (pre / pre+cap / post binaries).
- Owner manual-verification package:
  `AI/OWNER_VERIFICATION_RENDER_DISTANCE.md` (settings walkthrough,
  F3 rows, exact log greps, 5 fly-through scenes, 8-row pass/fail,
  rollback note, decision list).

### Not part of this change

- PR #133 (open at the time) untouched.
- The untracked root junk (`artifacts/`, `*.bundle`, `*.patch`,
  `renders/`, `releases/`, stray files) stays out of every commit.
- The three pre-existing git stashes are untouched.