# PROGRESS

## Goal
Phase 1+2 program: (1) `--production-mode <devbuild|production>` CLI mode
(gates dev args + F8/dev menu, global `is_production()`); (2) portable
`game_data/` folder next to the exe holding saves/settings/profile/world
cache/map_templates/multiplayer_cache; (3) seed-keyed multiplayer chunk
cache with hash table + diff-only chunk sync; (4) R2.10 identity contract
(saves/cache load byte-identical; golden vectors).

Authoritative plan:
`C:\Users\WarBringerLT\.opencode\plan\voxel-game-production-gamedata-mpcache.md`
(requirements R1.1–R2.10, design D1–D11, work packages WP-0–WP-8).

## Decisions
- Owner 2026-12-24: everything portable; manual one-time %APPDATA%
  migration (no auto-migrate code); dev args silently ignored WITH values in
  production; F8/dev menu gated now; proto bump MAJOR 1→2 (Rust frame.rs +
  Python protocol.py + tests + vectors, one commit); Phase 1 (WP-1..3) ships
  first, then Phase 2 (WP-4..8); cache eviction 2 GB LRU default;
  `map_templates/Homestead/` created now (extraction later).
- Orchestration: two subagents only — `laptop/qwen4-laptop#low` (WP-1
  storage) and `homevault/qwen4#low` (WP-2 production mode). Non-overlapping
  file ownership; subagents never commit; orchestrator verifies each WP
  (full gauntlet) before the next starts.

## Key code
- WP-1 files: `game/src/{game_data.rs,settings.rs,saves.rs,profile.rs,loading.rs}`.
- WP-2 files: `game/src/{build_mode.rs,main.rs,session.rs,world_net.rs,dev_menu.rs}`.
- Phase 2 anchors: `game/src/frontier/cache.rs` (seed-pure chunks),
  `engine/crates/voxel-net/src/{frame.rs,world.rs}`, `game/src/net/{host,client}.rs`.

## Done
- WP-0: requirements/design/WP tracking doc written; owner decisions Q1–Q3
  + R2.10 recorded; PROGRESS.md rewritten for this program.
- **WP-2 DONE + VERIFIED 2026-12-24** (Subagent B `homevault/qwen4#low`):
  `game/src/build_mode.rs` (new) + `--production-mode <devbuild|
  production>` (prescan before parse; case-insensitive; invalid → exit 2;
  in USAGE/`--help`); production silently ignores every dev arg WITH its
  value (zero side effects); F8 gate `session.rs:1239`, `open_menu` guard
  `dev_menu.rs:825`, guest-dev-off `world_net.rs:609`. 10 tests.
- **WP-1 DONE + VERIFIED 2026-12-24** (Subagent A `laptop/qwen4-laptop#low`):
  `game/src/game_data.rs` (new) — `root()` resolves test-override >
  `VOXEL_GAME_DATA` > `<exe dir>/game_data` > cwd and lazily ensures the
  layout (`saves/`, `map_templates/Homestead/` + reserved README,
  `multiplayer_cache/`, `world_cache/`); `settings.rs`/`profile.rs`/
  `saves.rs`/`loading.rs` rewired; all `%APPDATA%` storage logic deleted
  (remaining mentions = doc comments + a negative test assertion).
  `migrate_legacy` needed no change (path-driven). One flagged
  out-of-scope line: `mod game_data;` in `main.rs` (required to compile).
  6 new tests; ~30 `with_temp_saves` tests green through the redirect.
- **Combined-tree gauntlet (orchestrator re-run, both WPs):** fmt --check
  PASS; clippy -D warnings PASS; `cargo test --workspace` **1097 passed /
  0 failed**; Python: voxelize 46 OK, server 45 OK (1 skipped). Note: dev
  world cache regenerates once under `game_data/world_cache/` (repo
  `saves/cache/` special case removed — accepted in D2).
- **WP-3 DONE 2026-12-24 (orchestrator):** exe smoke from a temp dir —
  `game_data/` created next to the exe with the full layout, exit 0,
  `%APPDATA%\Voxel-Game` untouched (37 files, 19:55:20 before/after);
  `--production-mode nope` → exit 2; `production --help` → exit 0. Docs:
  docs/ux/SAVES.md (Locations + manual migration mapping), game/README.md,
  saves/README.md, package_release.bat + scripts/windows/README.md,
  INGAME_CHANGELOG.md, DEV_MENU.md (production gating).
  **PHASE 1 SHIPPABLE** — commit/PR/release awaits owner approval.
- Prior task (release v1.0.137) complete — see `AI/CHANGELOG.md` for history.

## Failed
- (none)

## Next
- **PHASE 1 SHIPPABLE** (WP-0..3 all done + verified 2026-12-24):
  production mode + portable `game_data/` + docs + smoke. Commit/PR/
  release awaits owner approval.
- Then Phase 2: WP-4 (mp_cache core + golden vectors) → WP-5 (wire
  protocol + proto MAJOR 1→2) → WP-6 (host sync) → WP-7 (guest sync) →
  WP-8 (loopback integration + docs).
- Carried over: owner owes manual Extreme+Mid verification per
  `AI/OWNER_VERIFICATION_RENDER_DISTANCE.md` §4.
