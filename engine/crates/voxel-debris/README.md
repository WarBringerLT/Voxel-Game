# voxel-debris (WP-E09)

Leave-world entity cubes: cut solids leave the brick map once, then fly as entities so airborne material never causes a per-frame brick dirty storm.

## Contract

| Rule | Detail |
|---|---|
| Storage while flying | [`DebrisStore`](src/store.rs) — **not** world cells |
| Cut | [`CutQuery`](src/cut.rs) → one batched remove + spawn |
| Integrate | [`DebrisStore::fixed_update`](src/integrate.rs) reads solids only |
| Draw | [`DebrisDrawer`](src/draw.rs) instanced cubes after the E06 marcher |
| Settle → piles | **WP-P01** (Settling state kept leave-world here) |

## Done when

`cargo test -p voxel-debris one_thousand_airborne` — 1k airborne for many ticks with `dirty_count == 0` after the cut drain.

## Smoke

```
cargo run -p voxel_game --release -- --debris-smoke --frames 120 --width 800 --height 600
```

Docs: [PHYSICS.md](../../../docs/architecture/PHYSICS.md), [PERFORMANCE.md](../../../docs/architecture/PERFORMANCE.md), [ENGINE.md](../../../docs/architecture/ENGINE.md) entity table.
