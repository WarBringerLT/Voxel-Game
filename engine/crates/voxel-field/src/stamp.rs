//! Cheap column stamps for harvest residue and tillage looks.

use voxel_blocks::AIR;
use voxel_bricks::{BrickMap, VoxelPos};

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

    match cell.cover {
        Cover::Growing => top,
        Cover::Harvested => {
            set_surface(world, x, z, top, palette.soil_tilled, palette.dirt);
            stamp_residue(world, palette, x, z, top, cell);
            top
        }
        Cover::Ploughed => {
            let raise = plough_raise(x, z);
            paint_raise(world, x, z, top, raise, palette.soil_ploughed, palette.dirt);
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
    }
}

fn strip_worked_raise(
    world: &mut BrickMap,
    palette: &CropPalette,
    x: i32,
    z: i32,
    mut top: i32,
) -> i32 {
    for _ in 0..8 {
        let id = world.get(VoxelPos::new(x, top, z));
        if id == palette.soil_ploughed || id == palette.soil_harrowed || id == palette.soil_mud {
            world.set(VoxelPos::new(x, top, z), AIR);
            top -= 1;
            if top < -64 {
                break;
            }
        } else {
            break;
        }
    }
    world.max_solid_y(x, z).unwrap_or(top)
}

fn clear_flora(world: &mut BrickMap, palette: &CropPalette, x: i32, z: i32, top: i32) {
    for y in (top + 1)..=(top + 48) {
        let id = world.get(VoxelPos::new(x, y, z));
        if id == AIR {
            continue;
        }
        if palette.is_crop(id) || is_residue_id(palette, id) {
            world.set(VoxelPos::new(x, y, z), AIR);
        }
    }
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

fn plough_raise(x: i32, z: i32) -> i32 {
    // Uneven ridges: 3–7 cubes (~8–18 cm) so plough reads raised vs stubble.
    3 + (hash01(x, z, 21) * 5.0) as i32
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
