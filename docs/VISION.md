# Vision

## What it is

**Voxel-Game** is a broad **farming simulator** played inside a **fully voxel** world. The player cuts vegetation and soft materials into cubes, gathers them, sells for cash, buys a tractor (and later implements), and expands into classic FS systems: fields, soil, seasons, economy, skills, and vehicles — all on destructible cube terrain at roughly **one-inch** cube scale.

Tone: grounded rural fantasy of competence — satisfying tools, readable materials, and a world that reacts when you cut it — not arcade voxel crafting as the end state. Early game is tactile and local; mid/late game is management and machinery without losing the cube-world identity.

## Why a custom cube-first voxel engine

Off-the-shelf mesh or Minecraft-scale engines fight the product:

| Need | Why custom helps |
|---|---|
| ~1 inch cubes | Dense enough for debris, implements, and readable crops; too fine for naive per-cube meshes |
| Destructible everything | Cutting must yield real cubes, not decals |
| Brick ray marching | March sparse bricks, not empty air, for large outdoor farms |
| LOD rings | Near field stays cube-true; far field collapses cost |
| Height / canopy skips | Rays jump over known empty columns and under foliage shells |
| Debris that leaves the world | Cut cubes become entities (or GPU-planned particles) while flying, then re-enter the voxel grid on settle |

The engine is **cube-first**: the authoritative world is a voxel volume organized into bricks. Rendering ray-marches (or brick-traces) that volume. Meshing traditional greedy quads is an optional LOD/fallback path, not the identity.

## Pillars

1. **Cubes are truth** — world edits, debris, and tools speak the same language.
2. **Farm loop first** — cut → gather → sell → buy tractor → expand; every stage deepens that loop.
3. **Readable materials** — a small, strong palette beats noisy textures early.
4. **Scale with honesty** — inch cubes near the player; LOD and skips buy distance without lying about local structure.
5. **Agent-friendly build** — docs and work packages stack so multiple implementers can own slices without redesigning contracts.

## Non-goals (for now)

- Competing with AAA FS on feature count in Stage 1–2
- Multiplayer / dedicated servers in early stages
- Photoreal foliage or film GI
- Shipping a second engine backend “just in case”
- Real licensed vehicle/brand assets until licenses are settled (placeholders only)

## Success picture (long term)

A player boots the launcher, continues a save, drives a tractor across a voxel field they plowed earlier, watches cut crop cubes scatter (then settle back into the world or inventory), sells at a depot, and unlocks the next implement — with the same engine still ray-marching bricks under LOD rings.

## Related

- Roadmap stages: [ROADMAP.md](ROADMAP.md)
- Engine contract: [architecture/ENGINE.md](architecture/ENGINE.md)
- Early UX: [ux/MENUS_AND_FLOW.md](ux/MENUS_AND_FLOW.md)
