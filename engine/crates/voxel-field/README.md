# voxel-field

Runtime field overlay for harvest residue and Farming Simulator-style tillage.

The stock map generator is **not** rewritten. After a map is built, [`FieldMap::scan_world`] finds field columns (crop cubes or `soil_tilled`). Later map loaders can also [`FieldMap::register_column`] / [`FieldMap::assign_crop`] without changing envelope or generator code.

## States

| Cover | Look |
|---|---|
| Unworked / growing | Stock map voxels stay as generated |
| Harvested | Cheap repeatable crop stubs (sparse 2–4 cube residue) |
| Ploughed | Raised, darker, uneven `soil_ploughed` |
| Harrowed | Smoother `soil_harrowed`, lower than fresh plough |
| Mud | Wet `soil_mud`; tyres sink and kick dirt |

Worked width follows [`AttachmentSpec::width_cubes`]. The whole field is worked only where the attached tool is driven. Wrong tools do not convert the cover.

Brick edits happen when a column's cover changes, budgeted per tick ([`FieldMap::stamp_budgeted`]). Idle fields cost no per-frame brick writes.

## Drive response

[`FieldMap::tyre_response`] returns sink depth and dirt kick rate for mud and fresh plough. Dirt is leave-world debris, never a per-frame brick rewrite.

Capture stills: `cargo run --release -p voxel-march --example capture_fields -- out_dir`.
