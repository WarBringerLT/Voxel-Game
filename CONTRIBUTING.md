# Contributing

**Docs-first** until Stage 0 is accepted. Then implement only via claimed work packages.

## Docs conventions

- Decision-ready prose; mark residual opens explicitly.  
- Stable package IDs from [docs/WORK_PACKAGES.md](docs/WORK_PACKAGES.md).  
- No invented asset licenses; no secrets; no real saves in git.

## AI/ session cache (**required for agents**)

After meaningful work:

1. Append to the **bottom** of [`AI/CHANGELOG.md`](AI/CHANGELOG.md) (do not insert at the top)  
2. Update [`AI/HANDOFF.md`](AI/HANDOFF.md) (branch, PR, next WP, claims)  
3. If a lock changed, update [`AI/DECISIONS.md`](AI/DECISIONS.md) **and** canonical `docs/`  

See [AI/README.md](AI/README.md). Detail stays in `docs/`; `AI/` is memory, not a second source of truth.

## Claiming a work package

1. Pick an unblocked WP; respect **lane ownership** (engine vs server vs gameplay).  
2. Note claim in `AI/HANDOFF.md`.  
3. Branch `cursor/<package-id-short-slug>-XXXX`.  
4. PR cites package ID, docs paths, Done when checklist.  
5. Do not expand into a neighbour lane — open a docs PR if contracts are wrong.

## Parallelism

Server (`WP-N01+`) can proceed **without** waiting on ray marcher. Graphics must not edit `server/`. Gameplay must not redefine protocol — change `docs/multiplayer/` first.

## Code (future)

- Engine: Rust + wgpu under `engine/`  
- Game: `game/`  
- MP server: Python under `server/`  
- Stock maps: `assets/maps/homestead_01/`  
- Tools: `tools/`
