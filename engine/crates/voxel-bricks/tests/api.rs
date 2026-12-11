//! Public-API tests a Wave-C caller can treat as the contract.

use voxel_blocks::{BlockFlags, BlockTable};
use voxel_bricks::{
    AIR, Aabb, BRICK_SIZE, BRICK_VOXELS, BrickEncoding, BrickMap, BrickPos, ColumnPos, DirtyBrick,
    SolidTable, VoxelBox, VoxelPos, voxel_index_in_brick,
};

#[test]
fn get_defaults_to_air() {
    let map = BrickMap::new();
    assert_eq!(map.get(VoxelPos::new(0, 0, 0)), AIR);
    assert_eq!(map.get(VoxelPos::new(-1000, 50, 1000)), AIR);
    assert!(map.is_brick_empty(BrickPos::new(0, 0, 0)));
    assert_eq!(map.brick_count(), 0);
}

#[test]
fn set_allocates_and_clears_bricks() {
    let mut map = BrickMap::new();
    assert_eq!(map.set(VoxelPos::new(3, 4, 5), 6), AIR);
    assert_eq!(map.get(VoxelPos::new(3, 4, 5)), 6);
    assert!(!map.is_brick_empty(BrickPos::new(0, 0, 0)));
    let brick = map.brick(BrickPos::new(0, 0, 0)).unwrap();
    assert_eq!(brick.encoding(), BrickEncoding::Palette);
    assert_eq!(brick.revision(), 1);
    assert_eq!(map.set(VoxelPos::new(3, 4, 5), AIR), 6);
    assert!(map.is_brick_empty(BrickPos::new(0, 0, 0)));
}

#[test]
fn bulk_fill_writes_exact_volume() {
    let mut map = BrickMap::new();
    let region = VoxelBox::new(VoxelPos::new(-3, 1, 2), VoxelPos::new(13, 5, 7));
    let volume = region.volume();
    assert_eq!(volume, 16 * 4 * 5);
    assert_eq!(map.fill(region, 11).unwrap(), volume);
    for pos in region.positions() {
        assert_eq!(map.get(pos), 11, "{pos:?}");
    }
    // Outside stays air.
    assert_eq!(map.get(VoxelPos::new(-4, 1, 2)), AIR);
    assert_eq!(map.get(VoxelPos::new(13, 1, 2)), AIR);
    assert_eq!(map.get(VoxelPos::new(0, 0, 2)), AIR);
    assert_eq!(map.get(VoxelPos::new(0, 5, 2)), AIR);
}

#[test]
fn edits_span_negative_brick_boundaries() {
    let mut map = BrickMap::new();
    // A 2-voxel-tall bar that crosses x = 0 and x = -8.
    for x in -9..2 {
        map.set(VoxelPos::new(x, 0, 0), 2);
        map.set(VoxelPos::new(x, 1, 0), 3);
    }
    assert_eq!(map.brick_count(), 3); // bricks (-2,0,0), (-1,0,0), (0,0,0)
    assert_eq!(map.get(VoxelPos::new(-9, 0, 0)), 2);
    assert_eq!(map.get(VoxelPos::new(-8, 0, 0)), 2);
    assert_eq!(map.get(VoxelPos::new(-1, 1, 0)), 3);
    assert_eq!(map.get(VoxelPos::new(1, 1, 0)), 3);
    assert_eq!(map.get(VoxelPos::new(2, 0, 0)), AIR);

    // Fill air across the seam and confirm both bricks drop.
    map.fill(
        VoxelBox::new(VoxelPos::new(-9, 0, 0), VoxelPos::new(2, 2, 1)),
        AIR,
    )
    .unwrap();
    assert_eq!(map.brick_count(), 0);
}

#[test]
fn drain_dirty_reports_create_edit_and_remove() {
    let mut map = BrickMap::new();
    map.set(VoxelPos::new(0, 0, 0), 1);
    map.set(VoxelPos::new(1, 0, 0), 2);
    let dirty = map.drain_dirty();
    assert_eq!(
        dirty,
        [DirtyBrick {
            pos: BrickPos::new(0, 0, 0),
            revision: 2, // two cell writes
        }]
    );
    assert!(map.drain_dirty().is_empty());

    // cell0 is already 1; a same-value write must not dirty.
    map.set(VoxelPos::new(0, 0, 0), 1);
    assert!(map.drain_dirty().is_empty());

    map.set(VoxelPos::new(0, 0, 0), AIR);
    map.set(VoxelPos::new(1, 0, 0), AIR);
    let dirty = map.drain_dirty();
    assert_eq!(dirty.len(), 1);
    assert_eq!(dirty[0].revision, 0);
}

#[test]
fn solid_point_and_box_queries() {
    let mut map = BrickMap::new();
    map.fill(
        VoxelBox::from_min_size(VoxelPos::new(0, 0, 0), [4, 1, 4]),
        1,
    )
    .unwrap();

    assert!(map.is_solid_at(VoxelPos::new(0, 0, 0)));
    assert!(map.is_solid_at(VoxelPos::new(3, 0, 3)));
    assert!(!map.is_solid_at(VoxelPos::new(4, 0, 0)));
    assert!(!map.is_solid_at(VoxelPos::new(0, 1, 0)));

    // Capsule resting on the floor: min.y == 1 → no overlap with y=0.
    assert!(!map.box_hits_solid(Aabb::new([0.5, 1.0, 0.5], [1.5, 3.0, 1.5])));
    // Capsule that sinks 1 mm into the floor.
    assert!(map.box_hits_solid(Aabb::new([0.5, 0.999, 0.5], [1.5, 2.999, 1.5])));
    // Far away.
    assert!(!map.box_hits_solid(Aabb::new([100.0, 0.0, 100.0], [101.0, 1.0, 101.0])));
}

#[test]
fn builtin_solid_table_matches_block_flags() {
    let table = BlockTable::builtin();
    let solid = SolidTable::from_block_table(table);
    for block in table.blocks() {
        let expect = block.id != AIR && block.flags.contains(BlockFlags::SOLID);
        assert_eq!(solid.is_solid(block.id), expect, "{}", block.name);
    }
    // Unknown id → mystery solid.
    assert!(solid.is_solid(40000));
}

#[test]
fn write_box_partial_brick_coverage() {
    let mut map = BrickMap::new();
    let region = VoxelBox::new(VoxelPos::new(6, 6, 6), VoxelPos::new(10, 10, 10));
    let ids: Vec<_> = (0..region.volume() as u16).map(|i| i + 1).collect();
    assert_eq!(map.write_box(region, &ids).unwrap(), 64);
    assert_eq!(map.read_box(region), ids);
    // Corners sit in four different bricks? 6..10 crosses brick boundary at 8.
    assert!(!map.is_brick_empty(BrickPos::new(0, 0, 0)));
    assert!(!map.is_brick_empty(BrickPos::new(1, 0, 0)));
    assert!(!map.is_brick_empty(BrickPos::new(0, 1, 0)));
    assert!(!map.is_brick_empty(BrickPos::new(1, 1, 1)));
}

#[test]
fn mask_bit_matches_index() {
    let mut map = BrickMap::new();
    let pos = VoxelPos::new(3, 5, 2);
    map.set(pos, 9);
    let brick = map.brick(pos.brick()).unwrap();
    let index = pos.index_in_brick();
    assert_eq!(index, voxel_index_in_brick([3, 5, 2]));
    assert!(brick.mask().get(index));
    for i in 0..BRICK_VOXELS {
        if i != index {
            assert!(!brick.mask().get(i));
        }
    }
    assert_eq!(BRICK_SIZE, 8);
}

#[test]
fn height_map_after_solid_write_and_clear() {
    let mut map = BrickMap::new();
    assert_eq!(map.max_solid_y(2, -3), None);

    map.set(VoxelPos::new(2, 0, -3), 1);
    assert_eq!(map.max_solid_y(2, -3), Some(0));
    assert_eq!(map.max_solid_y_at(ColumnPos::new(2, -3)), Some(0));

    map.set(VoxelPos::new(2, 9, -3), 1);
    assert_eq!(map.max_solid_y(2, -3), Some(9));

    map.set(VoxelPos::new(2, 9, -3), AIR);
    assert_eq!(map.max_solid_y(2, -3), Some(0));

    map.set(VoxelPos::new(2, 0, -3), AIR);
    assert_eq!(map.max_solid_y(2, -3), None);
}

#[test]
fn height_map_bulk_edit_updates_many_columns() {
    let mut map = BrickMap::new();
    let region = VoxelBox::from_min_size(VoxelPos::new(0, 1, 0), [16, 4, 16]);
    assert_eq!(map.fill(region, 7).unwrap(), 16 * 4 * 16);
    assert_eq!(map.height_map().column_count(), 256);
    for z in 0..16 {
        for x in 0..16 {
            assert_eq!(map.max_solid_y(x, z), Some(4), "column ({x},{z})");
        }
    }

    // Raise a checkerboard of columns to y=10 via write_box atop a taller box.
    let tall = VoxelBox::from_min_size(VoxelPos::new(0, 1, 0), [16, 10, 16]);
    let mut ids = vec![AIR; tall.volume() as usize];
    for z in 0..16 {
        for x in 0..16 {
            let top = if (x + z) % 2 == 0 { 10 } else { 4 };
            for y in 1..top {
                let pos = VoxelPos::new(x, y, z);
                ids[tall.linear_index(pos)] = 7;
            }
        }
    }
    map.write_box(tall, &ids).unwrap();
    for z in 0..16 {
        for x in 0..16 {
            // Even columns filled y=1..10 → max 9; odd y=1..4 → max 3
            // (write_box clears the rest of the tall box, including prior y=4).
            let expect = if (x + z) % 2 == 0 { 9 } else { 3 };
            assert_eq!(map.max_solid_y(x, z), Some(expect), "column ({x},{z})");
        }
    }
}
