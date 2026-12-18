# Authoring guide — voxel-props structures

Read this before writing a structure. The reference structure is
`src/structures/outhouse.rs` — copy its shape exactly.

## Ownership

You own **only** `src/structures/<your_module>.rs` (listed in your brief).
Never edit `src/lib.rs`, `src/structures/mod.rs`, `src/blocks.rs`,
`src/checks.rs`, `src/palette.rs`, `src/stamp.rs`, `src/preview.rs`, or
another agent's module. Modules and registry entries are pre-created as
stubs (`// STUB:` marker) — replace your stub's contents, keep the
`pub fn build() -> VoxelModel` signature.

## Scale — this is the #1 mistake

One cell = **one inch**. Real feet are ×12. The game's farmstead buildings
are hundreds of cells tall (barn eave = y+271 ≈ 23 ft). A 12-cell hut next
to them looks like a toy. Sizes below are guidance; stay within ±30%.

| Thing | Footprint | Height |
|---|---|---|
| Outhouse | 4×4 ft | ridge 9.5 ft |
| Cottage | 24×28 ft | ridge 18 ft |
| Two-story house | 28×36 ft | ridge 26 ft |
| Long house | 48×24 ft | ridge 20 ft |
| Barn | 40×60 ft | ridge 32 ft |
| Field shed | 20×30 ft | ridge 14 ft |
| Tool shed | 12×16 ft | ridge 10 ft |
| Chicken coop | 6×8 ft | ridge 6 ft |
| Brewery | 30×40 ft | ridge 22 ft + chimney 40 ft |
| Market stall | 12×8 ft | 10 ft |
| Lamp post | 1×1 ft | 12 ft |
| Big windmill | tower base 16 ft dia | ridge 55 ft incl. blades |
| Small windpump | tower base 8 ft dia | ridge 30 ft |
| Water tower | tank 16 ft dia | 30 ft |
| Silo | 12 ft dia | 40 ft |
| Well | 6×6 ft | 6 ft |
| Fence segment | 8 ft long | 4 ft |
| Haystack | 10×10 ft | 8 ft |
| Scarecrow | 2×2 ft | 6 ft |
| Tools | — | 3–5 ft |

## Coordinates

- +X east, +Y up, +Z north; left-handed; one inch per cell.
- Frame origin `(0, 0, 0)` = **ground centre of the footprint**: centre on
  `x = 0` / `z = 0`, start at `y = 0`. Buildings face **+Z** (door on +Z).
- Author with `VoxelModel::framed([min], [max], [0.0; 3])` (half-open);
  leave 2–4 cells of margin for overhangs.

## VoxelModel API (`engine/crates/voxel-vehicle/src/model.rs`)

- `standard_palette(&mut m)` — call right after `framed()`; installs one
  material per block, `Block::X.mat()` is the index.
- `m.block([x0,y0,z0], [x1,y1,z1], mat)` — inclusive box.
- `m.fill([x,y,z], [w,h,d], mat)` — half-open box.
- `m.set(x, y, z, mat)` — one cell.
- `m.cylinder_x(x0, x1, cy, cz, r, mat)` / `cylinder_y(y0, y1, cx, cz, r, mat)`
  / `cylinder_z(z0, z1, cx, cy, r, mat)` — silos, tanks, pipes, wheels.
- `m.line([x,y,z], [x,y,z], r, mat)` — rails, ropes, braces.
- `m.mirror_frame_x()` — author one half of a symmetric building.
- `m.at(x,y,z)`, `m.frame_bounds()`, `m.filled_count()` — for tests.

## Roof pattern (from the outhouse — do not improvise)

Ridge along one axis; the **gable triangle** fills the wall layers *below*
the roof slab; the slab (4–6 cells thick) sits *on top* of the triangle.
Never overwrite slab cells with wall material — that repaints the roof
slopes. Overhang: extend the slab 4–8 cells past the walls; the triangle
stops at the wall footprint.

## Palette (only blocks that exist in `assets/blocks.toml`)

- Walls: `HouseCream` (cream house), `BarnRed` (red barn), `BarnPlank` /
  `WoodLog` / `WoodLight` (wood outbuildings), `PaintWhite` (trim),
  `BrickRed` (brewery, chimneys), `BirchBark` (rare accent).
- Roofs: `RoofTileRed` (tiled), `RoofSlate` (slate), `RoofZinc` (sheds).
- Metal: `MetalGray`, `MetalStore`. Glass: `WindowGlass`.
- Nature/props: `StrawBale`, `CropHay`, `CropHayRipe`, `Leaves`, `Scrub`,
  `BushLeaf`, `PumpkinOrange`, `Stone`, `Gravel`, `Dirt`, `SoilTilled`.
- Crops in fields: `CropWheatYoung`, `CropWheatRipe`, `CropCarrotLeaf`, …

Art direction (`docs/art/ART_DIRECTION.md`, locked): saturated golden-hour
pastoral, clean gables, red tile roofs, cream house, brown barn planks,
readable from 100 m. No neon/purple, no photoreal gradients. Doors and
windows are 1-cell-thick details (frame + glass or plank panel).

## Tests (every module)

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks;

    #[test]
    fn bounds_and_shared_checks() {
        let m = build();
        // expected footprint/height, e.g. Some(([-150, 0, -170], [150, 220, 170]))
        checks::assert_grounded(&m);      // no floating cells, starts at y = 0
        checks::assert_valid_palette(&m); // every mat is a known block
        checks::assert_symmetric_x(&m);   // if the model is symmetric
    }
}
```

Plus one content test (door faces +Z, chimney exists, blade cross, …).

## Verify loop

```text
cargo test -p voxel-props structures::<name>
cargo run -p voxel-props --bin props-preview -- <name> --cell 200
```

Then **read** `target/props-preview/<name>.png` (six views: front, back,
west, east, top, iso) and fix what looks wrong: floating parts, wrong
proportions, roof slopes repainted, missing door. Iterate until the sheet
reads as the intended structure from every angle.

## Gates (only your files)

`cargo fmt -p voxel-props` and `cargo clippy -p voxel-props --all-targets
-- -D warnings`. If a failure points at a file you don't own (another
agent mid-edit), ignore it and note it in your final report.