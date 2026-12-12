# voxel-field

Runtime field overlay for harvest residue and Farming Simulator-style tillage.

The stock map generator is **not** rewritten. After a map is built, [`FieldMap::scan_world`] finds field columns. Later map loaders can also [`FieldMap::register_column`] / [`FieldMap::assign_crop`] without changing envelope or generator code.

## Scan

A column is a field when it holds a crop cube of any growth stage (`crop_carrot_leaf` … `crop_sunflower_head`, wheat ids), or when its solid top is field soil (`soil_tilled` / ploughed / harrowed / mud). Bare soil between plants takes the crop most common in its 16 × 16 tile. Furrow columns (plain `dirt` at soil height inside a mostly-field tile) join too, so a plough pass leaves no unworked stripes. Soil under a shed floor or tree trunk is not a field.

The scan skips every brick whose palette holds no crop or soil id without reading its cells. State is stored in 16 × 16-column tiles at 3 bytes per column, so the 4× farm (~160 M field columns) needs ~0.5 GB and scans in ~10–15 s in release; a [`MapRegion`](../voxel-walkable-map) of the farm scans in well under a second.

## States

| Cover | Look |
|---|---|
| Unworked / growing | Stock map voxels stay as generated |
| Harvested | Cheap repeatable crop stubs (sparse 2–4 cube residue) in the crop's own blocks (carrot tops, potato haulm, hay, cane, sunflower stalks, wheat) |
| Collected | After the grass collector: short hay stubble on tilled soil |
| Ploughed | Raised, darker, uneven `soil_ploughed` |
| Harrowed | Smoother `soil_harrowed`, lower than fresh plough |
| Mud | Wet `soil_mud`; tyres sink and kick dirt |

Worked width follows [`AttachmentSpec::width_cubes`]. The whole field is worked only where the attached tool is driven. Wrong tools do not convert the cover.

Brick edits happen when a column's cover changes, budgeted per tick ([`FieldMap::stamp_budgeted`]). Idle fields cost no per-frame brick writes.

## Drive response

[`FieldMap::tyre_response`] returns sink depth and dirt kick rate for mud and fresh plough. Dirt is leave-world debris, never a per-frame brick rewrite.

Capture stills: `cargo run --release -p voxel-march --example capture_fields -- out_dir`.
