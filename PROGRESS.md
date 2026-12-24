# PROGRESS

## Goal
Render-distance overhaul (plan v2). **ALL PHASES DONE — CP5 reported
2026-12-24.** Phases 1–3 + T1.10 regression fix + Phase 4 docs/owner
package. Awaiting orchestrator CP5 review → hand owner the verification
package. SSOT: `AI/PR_RENDER_DISTANCE_TASKS.md`. No commits without owner.

## Decisions
- Phase 1 shipped; CP1/CP2/CP3 verified.
- Macro tier: `voxel-stream::macros`, 8,208 B/block, ONE pipeline from
  HeightMap; GPU word grid sides 152…704; uniform 432, binding 24;
  chain = fine probe → brick-below → macro ≠ EMPTY → `FAR_COARSE_ID`=1
  → air word; TAAU untouched.
- **T3.1** far band = coarse-entry anchor + `FAR_STEP_BUDGET` 128;
  `MAX_TRACE_STEPS` 512 near-only; dither `hash21(clip.xy +
  jitter.xy·1024)`; hysteresis kept. CPU mirror `far_step_budget`.
- **T3.2** `macro_path_proven` (≤256 cells); ONLY word ≠ EMPTY ends a
  ray early; trigger reformulated to whole-in-clip-path proof (plan
  wording said "exiting disc"); sky pixels pixel-identical.
- **T1.10 Option B (orchestrator-approved):** cap streamer window at
  `EVICT_HIGH_WATER × capacity` at both `stream.rs` sites; reuse Phase 1
  constants; `loading.rs:578` gate UNCHANGED; pin test every preset ×
  scale. Not Option A (gate fix).
- A/B probes apples-to-apples: capture harness has no `BrickStreamer` ⇒
  cap can't affect capture baselines; before-probe = pre-Phase-3+cap
  binary. Jitter A/B: 8 documented phases re-captured both sides.

## Key code
- `march.wgsl`: `FAR_STEP_BUDGET`, `trace_world_from` 8th param,
  `coarse_s` anchor, `macro_path_proven` + `MACRO_PROOF_MAX_CELLS` 256,
  budgeted call site; dither in start offset.
- `cpu_trace.rs`: `TraceOptions.far_step_budget` + test.
- `voxel-upload/src/stream.rs`: window cap in `new()` + `set_limits()`
  (before equality early-return); `resident.rs::high_water_bricks()`;
  `lib.rs` re-export; pin test
  `window_budget_is_capped_at_eviction_high_water`.
- Harness: `capture_walkable` `CAPTURE_MACRO`/`CAPTURE_STEPS`/
  `CAPTURE_VIEWS`/`CAPTURE_JITTER`/`CAPTURE_LOD`; probe `--lod-shots`.
- Evidence: `%TEMP%\opencode\t3_evidence\{before,after}\` +
  `t3_backup\{pre,pre_plus_cap,post}\`; scripts `rd_t3_diff.py`,
  `rd_steps_hist.py`, `rd_jitter_flips.py`.

## Done
- T3.1–T3.3 DONE (SSOT rows): measured sampling error ≤0.831 % px,
  horizon-band only, sky 0.0000 % diff; step max 512→entry+128;
  shimmer A/B flat (no firefly explosion); probes before 33.15/33.29/
  33.25 vs after 34.79/31.98/31.24 ms @1080p Extreme (noise band).
- T1.10 fix proven end-to-end: Extreme 1080p probe completes (window
  3,563,010 ≤ high water 3,565,158; was 3,725,315 → deadlock).
- All 5 CP4 gates green 2026-12-24 (fmt after one import-order fix;
  clippy -D warnings; workspace tests exit 0; voxelize 46 OK; server 45
  OK). `headless_march` 5/5 against byte-verified Phase 3 lib.
- **Phase 4 DONE (CP5 reported):** T4.1 docs reconciled honestly (plan
  statuses; PERFORMANCE.md measured-results section framed as tail
  truncation within noise; SETTINGS.md window-cap + far-band notes;
  T1.10 recorded everywhere); T4.2 owner package
  `AI/OWNER_VERIFICATION_RENDER_DISTANCE.md` (self-contained: clicks,
  F3 rows, exact log greps, 5 scenes, pass/fail table, rollback,
  decision list (a)–(d)); T4.3 all 5 gates + targeted tests green
  (1,081 workspace tests, 0 failed).

## Failed
- **CP1 verification gap (honest record):** the Phase-1 deadlock fix
  passed every gate, but the eviction-convergence tests never covered
  the loading-gate interaction (`loading.rs:578` `resident >= expected`
  vs streamer window) — orchestrator review included. Found only during
  T3.3 Extreme probing (3,725,315 > high water 3,565,158 → unsatisfiable
  gate → loading never finished). Fixed by T1.10; owner's CP5 manual
  Extreme run unblocked. Lesson: any residency-gate change needs an
  end-to-end load test at the cap presets.
- Zero-headroom churn (Phase 1 design, flagged not changed): window ==
  high water ⇒ drain to 60 % + streamer refill oscillation during play
  (135,410 drops + 100 ms sim stall in one probe run). Headroom margin
  is the orchestrator's call.
- Stale-build incident: mtime-preserved restore + cargo 1.100.1 layout
  ⇒ post evidence ran against a stale pre-Phase-3 lib; redone after
  byte-verified rebuild (see SSOT T3.3 notes).

## Next
**CP5 VERIFIED 2026-12-24 - RENDER-DISTANCE OVERHAUL COMPLETE and
handed to owner** (all 5 gates re-run green by orchestrator; every
owner-package log-grep verified against source; honest framing of
Phase 3 probe numbers accepted). No further builder work on this
feature. Owner owes: manual Extreme+Mid run per
`AI/OWNER_VERIFICATION_RENDER_DISTANCE.md` §4 (Extreme load hang
unblocked by T1.10), decisions §6 (a) T5.4 ladder, (b) macro-first
reorder, (c) churn headroom margin. **Git state (2026-12-24): branch
`feat/render-distance-lod` created from `feat/voxel-props` @
`155ee47`; feature committed as `c676d1d`** (46 files, +5,997/-407).
**Pushed; PR #137 opened (main ← feat/render-distance-lod); build
number aligned 136 -> 137** (in-game changelog row + `version.rs`
BUILD + root `CHANGELOG.md`). PR #133 untouched; root junk stays
untracked.