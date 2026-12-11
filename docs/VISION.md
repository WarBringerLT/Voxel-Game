# Vision

## What it is

**Voxel-Game** is a broad **farming simulator** on a custom **cube-first** voxel engine — roughly **one-inch** cubes, brick ray marching, LOD rings, and debris that leaves the world while flying.

Tone: grounded rural competence — tools, machines, and a field that reacts when you cut it. Early game is tactile (A★ loop); later game adds FS-like depth **without** requiring every FS 25/26 system on day one.

## A★ product fantasy (always)

**Cut/harvest → ground piles → collect → sell → buy the next machine.**  
Piles are bulk truth; inventory/trailer is temporary carry. Broader FS pipelines (cultivate, fertilize, limestone, …) are long-term goals staged carefully — see [gameplay/FARMING_SIM_LOOP.md](gameplay/FARMING_SIM_LOOP.md).

## Why a custom cube-first voxel engine

| Need | Why custom helps |
|---|---|
| ~1 inch cubes | Debris, implements, readable crops |
| Destructible fields | Real cubes, not decals |
| Brick ray marching | Sparse 8³ bricks; skip empty space |
| LOD rings | Near cube-true; far coarsens at ≈1 px/cube |
| Height / canopy skips | Outdoor farms without sky-ray death |
| Leave-world debris | Avoid tens of thousands of per-frame world syncs |

## Locked decisions (Stage 0)

| # | Decision | Status |
|---|---|---|
| 1 | Brick size **8³** (brickmap / video-style LOD quality) | **LOCKED** |
| 2 | UI/copy language **English only** for now | **LOCKED** |
| 3 | Mass-cut surplus → **ground piles** (FS-style); inventory secondary | **LOCKED** |
| 4 | **In-process splash** → main menu; multi-threaded; NVIDIA day one; rich graphics settings | **LOCKED** |
| 5 | Player scale **realistic** (~1.7 m capsule) | **LOCKED** |

### Stack recommendation (not a hard lock until user confirms)

**Rust + wgpu** (Vulkan backend), NVIDIA as reference GPU — GPU-first for brick buffers, compute flight plans, and explicit upload control. See [ux/SETTINGS.md](ux/SETTINGS.md).

## Remaining open questions

1. Confirm **Rust + wgpu** vs alternate (C++/Vulkan, etc.) for WP-E01.  
2. Exact **reference resolution / GPU SKU** for the 60/100/57 FPS budgets.  
3. First collect machine after tractor: **trailer** vs **pickup header** priority.  
4. Stock map set for launch of Stage 2: names/bounds of `blank_farm` vs `starter_homestead`.  
5. Shadow technique default: budgeted ray taps vs cascaded maps.

## Pillars

1. Cubes are truth (settled world + piles).  
2. A★ farm loop first; defer deep FS.  
3. Readable palette.  
4. Honest LOD (pixel-matched rings).  
5. Agent-stackable work packages.  
6. Performance by **ray steps** and **edit sync**, not vanity cube counts.

## Non-goals (for now)

- Full FS 25/26 system parity in early stages  
- Multiplayer  
- Film GI / photoreal grass as blockers  
- Separate launcher process  
- Invented third-party asset licenses  

## Related

- [ROADMAP.md](ROADMAP.md) · [architecture/PERFORMANCE.md](architecture/PERFORMANCE.md) · [ux/MENUS_AND_FLOW.md](ux/MENUS_AND_FLOW.md)
