# AI/ — agent session cache

This folder is the **cross-session memory** for coding agents working on Voxel-Game. Humans may read it; agents **must** update it when they make meaningful progress so nothing is dropped between runs.

## What belongs here

| File | Purpose |
|---|---|
| [CHANGELOG.md](CHANGELOG.md) | Append-only log of meaningful repo/doc/code changes |
| [DECISIONS.md](DECISIONS.md) | Locked decisions + pointers into `docs/` |
| [HANDOFF.md](HANDOFF.md) | Current crumb trail: what’s in flight, blockers, next claims |
| [NOTES.md](NOTES.md) | Optimized working notes (perf numbers, pitfalls) — keep short |
| [USER_REQUIREMENTS.md](USER_REQUIREMENTS.md) | **Owner voice** — durable needs after chat memory squash; agents read first |
| [CONCEPT_LEAD.md](CONCEPT_LEAD.md) | Lead analysis: alternatives, proposed locks, Stage 1 sequence, risks |
| [STAGE1_ASTAR_HANDOFF.md](STAGE1_ASTAR_HANDOFF.md) | **Stage 1 → A★ operating brief** — read before coding |

Do **not** put secrets, personal saves, or large binaries here. Do **not** duplicate full docs — **link** to `docs/**` paths.

## Conventions (**required**)

1. After a meaningful change (docs contract, new package, merged behaviour), append a dated entry to the **bottom** of `CHANGELOG.md` (never insert at the top — parallel agents conflict).  
2. When a decision locks, update `DECISIONS.md` **and** the canonical doc (VISION/PERFORMANCE/…).  
3. Before ending a session, refresh `HANDOFF.md` (branch, PR, next WP ids).  
4. Work packages in `docs/WORK_PACKAGES.md` own implementation; `AI/` only caches status.  
5. Parallel agents: respect ownership in WORK_PACKAGES / REPO_LAYOUT; note claims in HANDOFF to avoid collisions.

## Sectioned plan (parallel lanes)

| Lane | Owns | Docs |
|---|---|---|
| Engine / graphics | `engine/`, WP-E* | ENGINE, PERFORMANCE, SETTINGS |
| Streaming / saves | WP-S*, WP-U03 | STREAMING, WORLD_AND_SAVES |
| Gameplay / A★ | `game/` sim, WP-G*, WP-V* | FARMING_SIM_LOOP, PHYSICS |
| Multiplayer server | `server/`, WP-N* | `docs/multiplayer/*` |
| Client net / MP UI | WP-N client + U MP | PROTOCOL, UX multiplayer |
| Content / maps | `assets/`, WP-C* | BLOCKS, WORLD_AND_SAVES |

Fine detail always lives under `docs/`; this folder is the index + memory.
