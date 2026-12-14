# Working notes

Short, high-signal. Prefer linking docs over essays — long memory lives in `USER_REQUIREMENTS.md` + `STAGE1_ASTAR_HANDOFF.md` + `CONCEPT_LEAD.md`.

## Stage 1

- Docs gate open. First code WP: **E01**. Brief: `AI/STAGE1_ASTAR_HANDOFF.md`.
- Do not start G* before E06 + C02 + U01.

## Art look (LOCKED)

- Canonical: `docs/art/ART_DIRECTION.md` + `docs/art/refs/*.png` (store originals stay intact under Project `media/art-refs/`).
- Golden-hour haze, long shadows, godrays; dense gold crops; red tractor; cream house + brown barn; dirt tracks; FP + TP tractor cameras.
- Dense wheat/flowers = perf stress → leave-world cuts, cascades, haze LOD.
- Mirrored in `AI/USER_REQUIREMENTS.md` art locks section.

## Perf / engine

- Cost driver = **ray steps** + **edit/GPU sync**, not total cubes.
- Never animate debris inside world bricks (leave-world → piles / GPU plans).
- 3060 6GB: cascade shadows default; warm GPU residency bounded; keep ≥1 GB VRAM headroom.
- Brick **8³**; chunk = 16³ bricks; LOD when fine cube ≈ 1 px.
- Marcher DDA: always compute `t_max` from the **ray origin** (never from a re-init point); LOD hit boxes are clipped to the true fine top. Colours are linear in the shader.
- Atlas: growable, 8-bit cells in 4 × 128 MiB bindings, ≤ 64 page probes (CPU grows the table to guarantee it). Never rely on one storage binding > 128 MiB (lavapipe and some drivers cap there).
- Height-plane jumps must land *below* the plane (a top on a brick boundary re-inits into the empty brick above).
- Walkable farm map ≈ 0.9 M bricks / ~0.55 GB GPU; trees are the brick hog (big sparse crowns).
- Look-dev without the 3060: `voxel-march --example capture_walkable` on Mesa lavapipe (`mesa-vulkan-drivers`).
- Perf overlay: `engine/crates/voxel-perf-hud` (F3, on by default after E04). GPU util only via NVML; else n/a.
- Bring Vulkan up only through `voxel_engine::gpu` (one process-wide lock). Two bring-ups at once lost all adapters on the 3060 laptop about one run in three: `engine/README.md`.

## Gameplay / economy

- Capacity UI = **liters** first.
- Bunker silo = flat concrete **horizontal** silo.
- Field objective ≥80% dumped → ~~£3000 once~~ — **amended 2026-12-14: sell economy** (per litre + £250 first-delivery bonus); see `docs/gameplay/STORY_AND_PROGRESSION.md`. Visual fill is a separate meter.
- Lease early → buy later; placeholders in CONCEPT_LEAD §3B until balance pass.
- Stage 2: any grass liters to silo count toward objective (provenance later).

## World / net

- `homestead_01` default **1280×1280 m**; primary layout `docs/art/refs/07-homestead-map-v1.png`.
- Plots/shops/map: `PLOTS.md`, `SHOPS_AND_UPGRADES.md`, `MAP_UI.md` — no fences/labels/vehicles on map art; FoW off.
- Image-gen PRIMARY baked with map-v1 iteration locks: `docs/art/MAP_IMAGE_GEN_PROMPT.md` (+ store mirror).
- Networking **TCP only**; Python relay :43933; voxel truth on **host Rust**.
- Saves = stock id + deltas only; force-settle debris on save.
- Research notes under `docs/research/` — summaries + links only.
- MP frames: magic **VXMP**, zstd chunks, BLAKE3; crypto X25519+ChaCha20-Poly1305; session crypto ≠ login auth.
- Host can still cheat under host-auth — by design for v1 friends.
- v1 server-mediated session keys (relay can read); see `docs/multiplayer/SECURITY.md`.

## Windows play PC (DESKTOP-6D5VA75)

- Clone: `D:\Programming\Voxel-Game`
- Rust: stable 1.100.x MSVC via rustup; VS Community 2026 + WinSDK present
- Bats: `scripts\windows\pull_latest.bat`, `build_release.bat` (clear fail until Cargo)
- Until PR #1 merges, bats live on `cursor/voxel-farm-design-docs-82df`
