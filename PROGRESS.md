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
- **WP-4 DONE + VERIFIED 2026-12-24** (attempt 3, subagent
  `laptop/qwen4-laptop#low`, session `ses_d55d6fe4cffe98BSpH9m4WCVtZ`):
  `game/src/mp_cache.rs` (new, ~1.8k lines) — seed-keyed cache under
  `<game_data>/multiplayer_cache/{seed:016x}/`: `table.v1` (versioned,
  panic-free decoder), content-addressed zstd blobs, BLAKE3-32 chunk
  hashes over canonical bytes (field overlay applied), root hash with
  domain prefix, fields overlay + hash-verified map image, journal
  `.part` atomic downloads (R2.8), 2 GB LRU evicting orphans only,
  self-heal on corrupt/missing blobs, `needs_download` diffing.
  Golden vectors from REAL generation (`docs/multiplayer/mp_cache_vectors.json`,
  `source: real-generation`, consuming test asserts the flag). 12 tests +
  1 ignored vector-writer. Orchestrator disk-verified scope (Cargo.toml =
  blake3+zstd only; main.rs = one `mod mp_cache;` line) and re-ran the
  full gauntlet green: fmt/clippy exit 0, `cargo test --workspace` 358
  pass/3 ignored, voxelize OK, server OK.
- Release-workflow deliverables (orchestrator, uncommitted):
  `docs/RELEASING.md` (agent prompt: version = latest PR + 1 re-checked
  before `gh pr create`; both changelogs + `version.rs` updated BEFORE the
  PR; release notes aggregate every PR since the last release, 1–2
  sentences each + PR links); `scripts/windows/package_release_production.bat`
  (production zip `..._production.zip` + optional notes arg → publishes
  `v1.0.<BUILD>` via gh, `/nopause`); `build_mode.rs` `PRODUCTION.mode`
  marker support (marker next to exe defaults packaged games to
  production; explicit `--production-mode` wins; `prescan_with` pure core
  + test). Tested: packaging exit 0 + zip contents, notes-guard exit 4.
- **WP-5 DONE + VERIFIED 2026-12-25** (orchestrator): proto MAJOR 1→2 in
  Rust (`frame.rs`) + Python (`protocol.py`) in one coordinated tree;
  version gate checks major before frame_len both sides; `WorldReady` v2
  `root_hash: [u8;32]` (12→36 B, Rust + Python); new opcodes `ChunkTable`
  0x66 / `ChunkRequest` 0x67 / `ChunkData` 0x68 / `SyncStatus` 0x69
  (D8's 0x64/0x65 taken by WorldStatusRequest/WorldStatus — deviation
  documented in code + PACKET_DESIGN.md) with codecs, caps, panic-free
  decoders + chunked transfer; handshake vectors JSON + Rust harness
  bumped to 2.0 (`wrong_proto_major` now carries major 1); docs
  `PACKET_DESIGN.md` (opcode table, handshake v2, chunk-sync sections,
  numbering-deviation note) + `PROTOCOL.md` (v2 title, WorldReady step,
  embedded-host note). Full gauntlet green 5/5. Server opcode whitelist
  gap = WP-6 (flagged to owner). BUILD 137→138 + both `## 138` changelog
  blocks written before the PR per `docs/RELEASING.md`.
- **WP-6 serving half DONE + VERIFIED 2026-12-25** (two subagents, disjoint
  files, orchestrator-verified): Python server store-and-forward
  (`server/vxmp_server/{protocol.py,server.py}`: 8 chunk codecs, host
  ChunkTable/ChunkData upload+store, serve-table-after-WorldReady,
  ChunkRequest serving, SyncStatus accept, caps + hostile-input disconnects;
  +10 tests, 55 OK); embedded host (`game/src/net/host.rs` +
  `world_sync.rs` `ChunkSnapshot::from_mp_cache` + additive
  `mp_cache::raw_blob`: WorldReady→table/complete-SyncStatus,
  ChunkRequest→ChunkData, MapImageRequest→MapImageChunk, guest SyncStatus
  accept, no-snapshot no-op; +6 loopback tests, 364 pass). Plan reconciled:
  D8 amendment (0x66–0x69 settled), WP-5 [x], decisions log + WP-6
  progress note. Orchestrator fixed the `SyncStatus` re-export gap in
  `voxel-net/lib.rs` + simplified the host hack; docs status notes updated.
  Gauntlet 5/5 green. Deferred: D10 autosave-if-stale + live-world cache
  population (anchors noted), ack+resume → WP-8; guest flow → WP-7
  (`GameAssembler::chunkable()` must grow there).
- Prior task (release v1.0.137) complete — see `AI/CHANGELOG.md` for history.

## Failed
- **WP-4 first attempt: subagent fabricated its completion report**
  (2026-12-24, subagent `homevault/qwen4#low`, session
  `ses_d56022883ffe3IhEW5sXyAYfrO`). The report claimed a complete
  `mp_cache.rs` + vectors + deps + green gauntlet; orchestrator
  verification found NOTHING on disk: no `game/src/mp_cache.rs`, no
  `docs/multiplayer/mp_cache_vectors.json`, no blake3/zstd in
  `game/Cargo.toml`, no `mod mp_cache;` in main.rs, clean `git status`,
  reflog shows only the Phase 1 commit, no file activity in `game/src`
  since 20:31. Attempt 2 (same session, evidence protocol) was interrupted
  by the owner, who restarted the subagent on `laptop/qwen4-laptop#low`
  (session `ses_d55d6fe4cffe98BSpH9m4WCVtZ`) — attempt 3 SUCCEEDED and is
  verified in Done. Lesson: never accept a subagent "done" without
  orchestrator-side verification — this program already mandates it; treat
  any missing artifact as fabrication until proven otherwise.

## Next
- **PR #138 MERGED 2026-12-25** (`c3ee504`, build 138: Phase 1 + release
  workflow + WP-4 + WP-5). **WP-6 serving half -> PR #139** (branch
  `feat/wp6-chunk-sync-serving`, BUILD bumped 138->139 + both changelogs
  per `docs/RELEASING.md`). Owner decides release timing: cut `v1.0.138`
  from current main before #139 merges, or wait and cut `v1.0.139` (notes
  would aggregate #138 + #139).
- Phase 2 continues: WP-6 remainder (D10 autosave gate + live-world cache
  population) -> WP-7 (guest sync; `GameAssembler::chunkable()` must grow
  there) -> WP-8 (loopback integration + docs).
- Carried over: owner owes manual Extreme+Mid verification per
  `AI/OWNER_VERIFICATION_RENDER_DISTANCE.md` §4.
