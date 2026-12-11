//! WP-E09 acceptance: ~1k airborne without per-frame brick dirty storm.

use voxel_blocks::BlockTable;
use voxel_bricks::{BrickMap, VoxelBox, VoxelPos};

use crate::{CutQuery, DebrisConfig, DebrisState, DebrisStore, E09_AIRBORNE_ACCEPTANCE};

fn ground_slab() -> BrickMap {
    let mut world = BrickMap::new();
    world
        .fill(
            VoxelBox::from_min_size(VoxelPos::new(-64, 0, -64), [128, 1, 128]),
            1, // dirt
        )
        .unwrap();
    world
}

fn crop_carpet(world: &mut BrickMap, count: usize) {
    // Place cuttable wheat above ground, centred on the origin so small cuts hit.
    let mut placed = 0usize;
    let half = ((count as f32).sqrt().ceil() as i32).max(1);
    for z in -half..half {
        for x in -half..half {
            if placed >= count {
                return;
            }
            world.set(VoxelPos::new(x, 1, z), 13); // crop_wheat_ripe
            placed += 1;
        }
    }
}

#[test]
fn cut_leaves_world_and_dirties_once() {
    let blocks = BlockTable::builtin();
    let mut world = ground_slab();
    crop_carpet(&mut world, 64);
    world.drain_dirty();
    assert_eq!(world.dirty_count(), 0);

    let mut debris = DebrisStore::new();
    let stats = debris.cut_and_leave(
        &mut world,
        blocks,
        &CutQuery::box_cuttable(
            VoxelBox::from_min_size(VoxelPos::new(-8, 1, -8), [16, 1, 16]),
            256,
        ),
        [0.0, 8.0, 0.0],
    );
    assert!(stats.removed > 0);
    assert_eq!(stats.spawned, stats.removed);
    assert_eq!(debris.len(), stats.spawned as usize);

    let dirty_after_cut = world.dirty_count();
    assert!(dirty_after_cut > 0, "cut must dirty touched bricks once");
    world.drain_dirty();
    assert_eq!(world.dirty_count(), 0);

    // Flight must not re-dirty the world.
    let config = DebrisConfig::default();
    for _ in 0..120 {
        debris.fixed_update(1.0 / 60.0, &world, &config);
        assert_eq!(
            world.dirty_count(),
            0,
            "leave-world flight must not dirty bricks"
        );
    }
    assert!(
        debris.airborne_count()
            + debris
                .cubes()
                .iter()
                .filter(|c| c.state == DebrisState::Settling)
                .count()
            >= stats.spawned as usize
    );
}

#[test]
fn one_thousand_airborne_without_dirty_storm() {
    let blocks = BlockTable::builtin();
    let mut world = ground_slab();
    crop_carpet(&mut world, E09_AIRBORNE_ACCEPTANCE + 64);
    world.drain_dirty();

    let mut debris = DebrisStore::new();
    let stats = debris.cut_and_leave(
        &mut world,
        blocks,
        &CutQuery::box_cuttable(
            VoxelBox::from_min_size(VoxelPos::new(-40, 1, -40), [80, 1, 80]),
            E09_AIRBORNE_ACCEPTANCE as u32,
        ),
        [0.0, 12.0, 0.0],
    );
    assert!(
        stats.spawned as usize >= E09_AIRBORNE_ACCEPTANCE,
        "spawned {} < {}",
        stats.spawned,
        E09_AIRBORNE_ACCEPTANCE
    );
    world.drain_dirty();
    assert_eq!(world.dirty_count(), 0);

    let config = DebrisConfig::default();
    let mut max_dirty = 0usize;
    for _ in 0..180 {
        debris.fixed_update(1.0 / 60.0, &world, &config);
        max_dirty = max_dirty.max(world.dirty_count());
    }
    assert_eq!(
        max_dirty, 0,
        "1k airborne must not produce a per-frame brick dirty storm"
    );
    assert!(
        debris.len() >= E09_AIRBORNE_ACCEPTANCE,
        "debris must remain leave-world entities"
    );
}

#[test]
fn naive_world_synced_falling_dirties_every_frame() {
    // Contrast: the forbidden pattern (PHYSICS / PERFORMANCE anti-pattern).
    let mut world = ground_slab();
    let start = VoxelPos::new(0, 20, 0);
    world.set(start, 13);
    world.drain_dirty();

    let mut pos = start;
    let mut dirty_frames = 0usize;
    for _ in 0..15 {
        let next = VoxelPos::new(pos.x, pos.y - 1, pos.z);
        let id = world.set(pos, 0);
        world.set(next, id);
        if world.dirty_count() > 0 {
            dirty_frames += 1;
            world.drain_dirty();
        }
        pos = next;
    }
    assert!(
        dirty_frames >= 10,
        "naive rewrite should dirty almost every frame ({dirty_frames})"
    );
}

#[test]
fn spawn_many_instances_match_store() {
    let mut debris = DebrisStore::new();
    let positions: Vec<[f32; 3]> = (0..32).map(|i| [i as f32, 5.0, 0.0]).collect();
    let velocities = vec![[0.0, 1.0, 0.0]; 32];
    debris.spawn_many(20, &positions, &velocities);
    assert_eq!(debris.len(), 32);
    assert_eq!(debris.instances().len(), 32);
    assert_eq!(debris.airborne_count(), 32);
}
