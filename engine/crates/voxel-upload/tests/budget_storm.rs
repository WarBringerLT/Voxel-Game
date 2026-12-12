//! Synthetic dirty-storm coverage for WP-E05 full package.

use voxel_bricks::{BrickMap, BrickPos, VoxelPos};
use voxel_upload::{
    PAGE_TABLE_SIZE, ResidentBricks, UploadBudget, UploadQueue, atlas_total_bytes,
    batch_all_bricks, brick_payload_bytes, drain_upload_batch, mix3_page, page_hash,
    required_device_limits,
};

fn dirty_storm(map: &mut BrickMap, bricks: u32, value: u16) {
    for i in 0..bricks {
        let bx = (i % 64) as i32;
        let bz = (i / 64) as i32;
        // One solid cell per brick so each position dirties independently.
        map.set(VoxelPos::new(bx * 8, 0, bz * 8), value);
    }
}

#[test]
fn capped_upload_respected_under_dirty_storm() {
    let budget = UploadBudget {
        max_bricks: 32,
        max_bytes: 64 * brick_payload_bytes(),
    };
    let mut queue = UploadQueue::new(budget);
    let mut map = BrickMap::new();

    dirty_storm(&mut map, 400, 3);
    queue.enqueue_dirty(&mut map);
    assert_eq!(queue.dirty_pending(), 400);

    let mut frames = 0u32;
    let mut uploaded = 0u32;
    while queue.dirty_pending() > 0 {
        let batch = queue.take_budgeted();
        assert!(batch.brick_count() <= budget.max_bricks);
        assert!(batch.upload_bytes <= budget.max_bytes);
        assert!(!batch.is_empty());
        uploaded += batch.brick_count();
        frames += 1;
        assert!(
            frames < 100,
            "budgeted drain should finish; stuck with {} pending",
            queue.dirty_pending()
        );
    }

    assert_eq!(uploaded, 400);
    let counters = queue.counters();
    assert_eq!(counters.dirty_pending, 0);
    assert_eq!(counters.uploads_total, 400);
    assert_eq!(counters.upload_bytes_total, 400 * brick_payload_bytes());
    // Storm cannot flush in one frame under these caps.
    assert!(frames > 1);
}

#[test]
fn counters_queryable_across_frames() {
    let mut queue = UploadQueue::new(UploadBudget {
        max_bricks: 10,
        max_bytes: u64::MAX,
    });
    let mut map = BrickMap::new();
    dirty_storm(&mut map, 25, 1);
    queue.enqueue_dirty(&mut map);

    let first = queue.take_budgeted();
    assert_eq!(first.brick_count(), 10);
    let c1 = queue.counters();
    assert_eq!(c1.uploads_last_frame, 10);
    assert_eq!(c1.dirty_pending, 15);
    assert_eq!(c1.upload_bytes_last_frame, 10 * brick_payload_bytes());

    let second = queue.take_budgeted();
    assert_eq!(second.brick_count(), 10);
    let c2 = queue.counters();
    assert_eq!(c2.uploads_last_frame, 10);
    assert_eq!(c2.dirty_pending, 5);
    assert_eq!(c2.uploads_total, 20);
}

#[test]
fn repeat_edits_do_not_grow_resident_unbounded() {
    let mut map = BrickMap::new();
    // Fixed set of bricks re-edited every round.
    dirty_storm(&mut map, 80, 2);
    let initial = batch_all_bricks(&map);

    let mut resident = ResidentBricks::new();
    resident.apply_batch(&initial);
    let baseline = resident.brick_count;
    let baseline_bytes = resident.estimated_resident_bytes();
    assert_eq!(baseline, 80);

    let mut queue = UploadQueue::with_default_budget();
    for round in 0..50 {
        let value = 3 + (round % 5) as u16;
        dirty_storm(&mut map, 80, value);
        queue.enqueue_dirty(&mut map);
        while queue.dirty_pending() > 0 {
            let batch = queue.take_budgeted();
            resident.apply_batch(&batch);
        }
        assert_eq!(
            resident.brick_count, baseline,
            "resident count grew after round {round}"
        );
        assert_eq!(resident.estimated_resident_bytes(), baseline_bytes);
        assert_eq!(resident.peak_brick_count, baseline);
        assert!(resident.reserved_atlas_bytes() == atlas_total_bytes());
        // Slots are recycled: free list + occupied == capacity.
        assert_eq!(
            resident.free_slot_count() + resident.brick_count as usize,
            voxel_upload::MAX_RESIDENT_BRICKS as usize
        );
    }
}

#[test]
fn coalesce_keeps_latest_revision_only() {
    let mut queue = UploadQueue::new(UploadBudget {
        max_bricks: 8,
        max_bytes: u64::MAX,
    });
    let mut map = BrickMap::new();
    map.set(VoxelPos::new(0, 0, 0), 1);
    queue.enqueue_dirty(&mut map);
    map.set(VoxelPos::new(0, 0, 0), 9);
    queue.enqueue_dirty(&mut map);
    assert_eq!(queue.dirty_pending(), 1);

    let batch = queue.take_budgeted();
    assert_eq!(batch.updates.len(), 1);
    assert_eq!(
        batch.updates[0]
            .record
            .as_ref()
            .unwrap()
            .cells
            .as_ref()
            .unwrap()[0],
        9
    );
}

#[test]
fn byte_cap_can_stop_before_brick_cap() {
    let payload = brick_payload_bytes();
    let budget = UploadBudget {
        max_bricks: 100,
        max_bytes: payload * 3,
    };
    let mut queue = UploadQueue::new(budget);
    let mut map = BrickMap::new();
    dirty_storm(&mut map, 20, 4);
    queue.enqueue_dirty(&mut map);

    let batch = queue.take_budgeted();
    assert_eq!(batch.brick_count(), 3);
    assert_eq!(batch.upload_bytes, payload * 3);
    assert_eq!(queue.dirty_pending(), 17);
}

#[test]
fn uncapped_drain_still_works_for_walkable_path() {
    let mut map = BrickMap::new();
    map.set(VoxelPos::new(1, 0, 2), 3);
    let batch = drain_upload_batch(&mut map);
    assert_eq!(batch.updates.len(), 1);
    let mut res = ResidentBricks::new();
    res.apply_batch(&batch);
    assert_eq!(res.brick_count, 1);
    assert_eq!(res.cell_at_voxel(VoxelPos::new(1, 0, 2)), Some(3));

    map.set(VoxelPos::new(1, 0, 2), 0);
    let batch = drain_upload_batch(&mut map);
    res.apply_batch(&batch);
    assert_eq!(res.brick_count, 0);
    assert!(!res.has_brick(BrickPos::new(0, 0, 0)));
}

#[test]
fn device_limit_request_covers_atlas() {
    // The atlas is bound as several buffers (headers, page table, four cell
    // parts); the request must cover the largest single one, not the total.
    let req = required_device_limits();
    let part = (voxel_upload::ATLAS_PART_BRICKS * voxel_upload::CELL_WORDS_PER_BRICK * 4) as u64;
    assert!(req.max_storage_buffer_binding_size >= part);
    assert!(req.max_buffer_size >= part);
    assert!(atlas_total_bytes() >= part);
}

#[test]
fn page_hash_matches_wgsl_mix3_vectors() {
    let vectors = [
        ([0, 0, 0], 0u32),
        ([0, 0, -3], 3_170_661_393u32),
        ([0, 0, -2], 3_545_490_381u32),
        ([15, 0, 12], 2_880_860_849u32),
        ([-7, 1, -1], 588_819_463u32),
    ];
    for (xyz, expected) in vectors {
        let h = mix3_page(xyz[0], xyz[1], xyz[2]);
        assert_eq!(h, expected, "mix3_page{xyz:?}");
        assert_eq!(
            page_hash(BrickPos::new(xyz[0], xyz[1], xyz[2])),
            (expected as usize) & (PAGE_TABLE_SIZE - 1)
        );
    }
}
