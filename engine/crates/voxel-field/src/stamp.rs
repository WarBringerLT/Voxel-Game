//! Cheap column stamps for harvest residue and tillage looks.

use voxel_blocks::AIR;
use voxel_bricks::{BrickMap, VoxelPos};
use voxel_walkable_map::MAX_FLORA_HEIGHT;

use crate::crop::CropPalette;
use crate::map::{Cover, FieldCell, hash01, surface_id};

/// Clear crop cubes above the solid top, then stamp the cover look.
/// Returns the new solid ground Y.
pub fn stamp_column(
    world: &mut BrickMap,
    palette: &CropPalette,
    x: i32,
    z: i32,
    cell: FieldCell,
) -> i32 {
    let Some(mut top) = world.max_solid_y(x, z) else {
        return i32::MIN;
    };

    // Drop leftover plough raise before restamping a new cover.
    top = strip_worked_raise(world, palette, x, z, top);
    clear_flora(world, palette, x, z, top);

    // Across-row coordinate: furrows and seed rows run along the pass.
    let across = if cell.rows_along_x { z } else { x };
    let ground = match cell.cover {
        Cover::Growing => return top,
        Cover::Harvested => {
            set_surface(world, x, z, top, palette.soil_tilled, palette.dirt);
            stamp_residue(world, palette, x, z, top, cell);
            top
        }
        Cover::Ploughed => {
            let raise = plough_raise(x, z, across);
            // Freshly turned clods: mostly dark furrow soil, some lighter
            // subsoil turned up on the ridge crests.
            paint_raise(world, x, z, top, raise, palette.soil_ploughed, palette.dirt);
            let crest = furrow_phase(across) > 0.55;
            if crest && hash01(x, z, 22) < 0.28 && palette.dirt != 0 {
                world.set(VoxelPos::new(x, top + raise, z), palette.dirt);
            }
            top + raise
        }
        Cover::Harrowed => {
            let raise = if hash01(x, z, 11) > 0.82 { 1 } else { 0 };
            paint_raise(world, x, z, top, raise, palette.soil_harrowed, palette.dirt);
            top + raise
        }
        Cover::Mud => {
            set_surface(world, x, z, top, palette.soil_mud, palette.dirt);
            top
        }
        Cover::Sown => {
            // Fine raked seedbed one cube up; every 5th cube (12.7 cm row
            // spacing) a drilled row sits in a shallow slot.
            if across.rem_euclid(SEED_ROW_SPACING) == 0 {
                paint_raise(world, x, z, top, 0, palette.seed_row, palette.dirt);
                top
            } else {
                paint_raise(world, x, z, top, 1, palette.soil_sown, palette.dirt);
                top + 1
            }
        }
        Cover::Collected => {
            set_surface(world, x, z, top, palette.soil_tilled, palette.dirt);
            stamp_collected_stubble(world, palette, x, z, top, cell);
            top
        }
    };
    if cell.fertilized {
        stamp_fertilizer(world, palette, x, z, ground, cell.cover);
    }
    ground
}

/// Seed-row spacing in cubes (12.7 cm, a common cereal drill spacing).
pub const SEED_ROW_SPACING: i32 = 5;
/// Furrow (one plough body's slice) width in cubes (~40 cm).
pub const FURROW_WIDTH: i32 = 16;

/// 0..1 position across one furrow slice (0 = open furrow, 1 = crest).
fn furrow_phase(across: i32) -> f32 {
    let t = across.rem_euclid(FURROW_WIDTH) as f32 / FURROW_WIDTH as f32;
    // Asymmetric slice: the mouldboard lays soil over steeply on one side.
    if t < 0.65 { t / 0.65 } else { (1.0 - t) / 0.35 }
}

/// Fertilizer look: granules lying on the soil and a darker, moist top.
fn stamp_fertilizer(
    world: &mut BrickMap,
    palette: &CropPalette,
    x: i32,
    z: i32,
    top: i32,
    cover: Cover,
) {
    if cover == Cover::Growing {
        return;
    }
    let pos = VoxelPos::new(x, top, z);
    let current = world.get(pos);
    if current == palette.seed_row {
        return;
    }
    let roll = hash01(x, z, 31);
    if roll < 0.06 {
        world.set(pos, palette.fertilizer_granule);
    } else if roll < 0.40 {
        world.set(pos, palette.soil_fertilized);
    }
}

/// Removes an earlier stamp's raised soil and restores the base cube, so
/// restamping (plough → seed → fertilize) keeps the field at its level
/// instead of sinking a cube per pass.
pub(crate) fn strip_worked_raise(
    world: &mut BrickMap,
    palette: &CropPalette,
    x: i32,
    z: i32,
    mut top: i32,
) -> i32 {
    let mut lowest = None;
    for _ in 0..10 {
        let id = world.get(VoxelPos::new(x, top, z));
        let worked = id == palette.soil_ploughed
            || id == palette.soil_harrowed
            || id == palette.soil_mud
            || id == palette.soil_sown
            || id == palette.seed_row
            || id == palette.soil_fertilized
            || id == palette.fertilizer_granule;
        // A clod is plain dirt stamped on top of ploughed soil.
        let clod =
            id == palette.dirt && world.get(VoxelPos::new(x, top - 1, z)) == palette.soil_ploughed;
        if !(worked || clod) {
            break;
        }
        world.set(VoxelPos::new(x, top, z), AIR);
        lowest = Some(top);
        top -= 1;
        if top < -64 {
            break;
        }
    }
    if let Some(base) = lowest {
        // The lowest removed cube was the original ground top.
        let ground = if palette.soil_tilled != 0 {
            palette.soil_tilled
        } else {
            palette.dirt
        };
        world.set(VoxelPos::new(x, base, z), ground);
        return base;
    }
    world.max_solid_y(x, z).unwrap_or(top)
}

pub(crate) fn clear_flora(world: &mut BrickMap, palette: &CropPalette, x: i32, z: i32, top: i32) {
    for y in (top + 1)..=(top + MAX_FLORA_HEIGHT) {
        let id = world.get(VoxelPos::new(x, y, z));
        if id == AIR {
            continue;
        }
        if palette.is_crop(id) || is_residue_id(palette, id) || id == crate::residue::RESIDUE_BLOCK
        {
            world.set(VoxelPos::new(x, y, z), AIR);
        }
    }
}

/// Fills a standing crop column that the stock map left hollow under its
/// head: the air between the soil and the lowest crop cube becomes that
/// cube (the stalk collar). Columns without a plant, or already full, are
/// left alone. Returns the cubes written.
pub fn fill_hollow_stalk(world: &mut BrickMap, palette: &CropPalette, x: i32, z: i32) -> usize {
    let Some(top) = world.max_solid_y(x, z) else {
        return 0;
    };
    let mut lowest = None;
    for y in (top + 1)..=(top + MAX_FLORA_HEIGHT) {
        let id = world.get(VoxelPos::new(x, y, z));
        if id != AIR {
            if palette.is_crop(id) {
                lowest = Some((y, id));
            }
            break;
        }
    }
    let Some((y1, stalk)) = lowest else {
        return 0;
    };
    // A leaf or petal hanging over bare soil is not a hollow stalk.
    // Filling those gaps would turn the leaf into a pillar.
    let mut crop_cubes = 0;
    for y in y1..=(top + MAX_FLORA_HEIGHT) {
        if palette.is_crop(world.get(VoxelPos::new(x, y, z))) {
            crop_cubes += 1;
        }
    }
    if crop_cubes < 4 {
        return 0;
    }
    for y in (top + 1)..y1 {
        world.set(VoxelPos::new(x, y, z), stalk);
    }
    (y1 - top - 1).max(0) as usize
}

fn is_residue_id(palette: &CropPalette, id: voxel_blocks::BlockId) -> bool {
    palette.crops.iter().any(|(b, _)| *b == id) || matches!(id, 2 | 3 | 12 | 13 | 20 | 21 | 23 | 24)
}

fn set_surface(
    world: &mut BrickMap,
    x: i32,
    z: i32,
    top: i32,
    prefer: voxel_blocks::BlockId,
    fallback: voxel_blocks::BlockId,
) {
    let id = if prefer != 0 { prefer } else { fallback };
    world.set(VoxelPos::new(x, top, z), id);
}

fn stamp_residue(
    world: &mut BrickMap,
    palette: &CropPalette,
    x: i32,
    z: i32,
    top: i32,
    cell: FieldCell,
) {
    let recipe = cell.crop.residue();
    if hash01(x, z, 3) > recipe.density {
        return;
    }
    let span = recipe.stub_h_span.max(1);
    let h = recipe.stub_h_min + (hash01(x, z, 4) * span as f32) as i32;
    let (stem, head) = palette.residue_ids(cell.crop);
    for i in 1..=h.max(1) {
        world.set(VoxelPos::new(x, top + i, z), stem);
    }
    if hash01(x, z, 5) < recipe.head_chance {
        world.set(VoxelPos::new(x, top + h.max(1) + 1, z), head);
    }
}

/// After the collector: sparse one-cube hay stubble, shorter than harvest residue.
fn stamp_collected_stubble(
    world: &mut BrickMap,
    palette: &CropPalette,
    x: i32,
    z: i32,
    top: i32,
    cell: FieldCell,
) {
    if hash01(x, z, 9) > 0.18 {
        return;
    }
    let (stem, _) = palette.residue_ids(cell.crop);
    world.set(VoxelPos::new(x, top + 1, z), stem);
}

/// Place or clear the residue slab cube directly above `ground`.
/// Writes [`crate::residue::RESIDUE_BLOCK`] only when that cube is air or
/// already the slab. A harvest stub keeps its own voxel; the shader draws
/// the slab through the stub from the residue plane.
pub fn stamp_residue_slab(
    world: &mut BrickMap,
    x: i32,
    z: i32,
    ground: i32,
    byte: u8,
    visible: bool,
) {
    if ground == i32::MIN {
        return;
    }
    let y = ground + 1;
    let pos = VoxelPos::new(x, y, z);
    let id = world.get(pos);
    let want = visible && crate::residue::residue_amount(byte) > 0;
    if want {
        if id == AIR || id == crate::residue::RESIDUE_BLOCK {
            world.set(pos, crate::residue::RESIDUE_BLOCK);
        }
    } else if id == crate::residue::RESIDUE_BLOCK {
        world.set(pos, AIR);
    }
}

/// Furrow ridge height: 1–7 cubes (2.5–18 cm) across each furrow slice,
/// with a little clod noise, so ploughed land shows parallel ridges.
fn plough_raise(x: i32, z: i32, across: i32) -> i32 {
    let ridge = 1.0 + furrow_phase(across) * 5.0;
    let noise = hash01(x, z, 21) * 1.6 - 0.5;
    (ridge + noise).round().clamp(1.0, 7.0) as i32
}

fn paint_raise(
    world: &mut BrickMap,
    x: i32,
    z: i32,
    top: i32,
    raise: i32,
    surface: voxel_blocks::BlockId,
    under: voxel_blocks::BlockId,
) {
    let soil = if surface != 0 { surface } else { under };
    world.set(VoxelPos::new(x, top, z), soil);
    for i in 1..=raise.max(0) {
        world.set(VoxelPos::new(x, top + i, z), soil);
    }
}

/// Ground Y a tyre sits on after sink. Unworked columns use stock height.
pub fn support_y(world: &BrickMap, fields: &crate::map::FieldMap, x: i32, z: i32) -> Option<i32> {
    let top = world.max_solid_y(x, z)?;
    let sink = crate::drive::tyre_response_for(fields.cover(x, z)).sink_cubes;
    Some((top as f32 - sink).round() as i32)
}

pub fn cover_surface(palette: &CropPalette, cover: Cover) -> voxel_blocks::BlockId {
    surface_id(palette, cover)
}
