//! T1.3 convergence regression (+ T1.1 probe-empty proof).
//!
//! A sustained fast window plus a frontier drop trickle must keep adds
//! flowing while the resident set stays under its cap, and every evicted
//! brick must probe as empty on the GPU side (shader `brick_slot` rules).
//!
//! The old streamer starved the loader twice over: a drop-only batch went
//! out whenever `pending_drop` was non-empty, and adds waited for removals
//! to drain fully. With the window moving every tick (leaving columns and
//! frontier drops never stop), adds never went out and the world stalled at
//! the last loaded window. These numbers reproduce that pressure at a scale
//! a unit test can afford: 30 ticks × one restream step (400 cubes), a
//! window that never overlaps its own previous position, and a drop
//! trickle that keeps `pending_drop` non-empty at every batch.

use voxel_bricks::{Brick, BrickMap, BrickPos};
use voxel_upload::{
    BrickStreamer, EvictHint, MAX_PAGE_PROBES, ResidentBricks, batch_brick_positions, mix3_page,
};

/// Shader-style probe (`march.wgsl` `brick_slot` rules): walk from the home
/// entry until an empty one; a position match on an occupied slot wins.
/// `None` = the brick reads as empty on the GPU. This is the T1.1 check —
/// an evicted brick must be unreachable, not merely untracked.
fn probe(r: &ResidentBricks, pos: BrickPos) -> Option<u32> {
    let table = r.page_table();
    let mask = table.len() - 1;
    let mut at = (mix3_page(pos.x, pos.y, pos.z) as usize) & mask;
    for _ in 0..MAX_PAGE_PROBES {
        let entry = table[at];
        if entry == 0 {
            return None;
        }
        let slot = entry - 1;
        if r.is_occupied(slot) {
            // `GpuBrickHeader::pos` is `[x, y, z, _pad]` (GPU-shared layout).
            let header = r.header_at(slot);
            if [header.pos[0], header.pos[1], header.pos[2]] == [pos.x, pos.y, pos.z] {
                return Some(slot);
            }
        }
        at = (at + 1) & mask;
    }
    None
}

/// One brick per column: the cheapest map that still gives every window
/// column a brick to upload.
fn brick_field(x0: i32, x1: i32, z0: i32, z1: i32) -> BrickMap {
    let mut map = BrickMap::new();
    for x in x0..=x1 {
        for z in z0..=z1 {
            map.insert_brick(BrickPos::new(x, 0, z), Brick::constant(5));
        }
    }
    map
}

#[test]
fn eviction_converges_while_the_window_moves_fast() {
    const TICKS: usize = 30;
    const STEP_CUBES: f32 = 400.0; // one restream step per tick
    const BUDGET: usize = 256;
    // Three windows (here + two steps ahead, ~900 bricks each on the uniform
    // field) land between the high and low water marks: the drain has real
    // prey and the cap never overflows into drops.
    const CAPACITY: u32 = 2_900;
    // Above the drop-drain cap (budget × 2 × 4 = 2 048): `pending_drop`
    // stays non-empty at every batch, the steady state the old drop-only
    // early return starved on.
    const DROP_PER_TICK: usize = 2_049;

    let map = brick_field(-40, 1_540, -40, 40);

    // Bootstrap: three windows push residency above the eviction high water
    // so the water-mark drain runs for real. The ahead windows are
    // out-of-window at the start focus, so they are the eviction prey; the
    // start window is pinned.
    let mut streamer = BrickStreamer::new(&map, [0.0, 0.0, 0.0], 1_000);
    let ahead1 = BrickStreamer::new(&map, [STEP_CUBES, 0.0, 0.0], 1_000);
    let ahead2 = BrickStreamer::new(&map, [2.0 * STEP_CUBES, 0.0, 0.0], 1_000);
    let mut r = ResidentBricks::new();
    r.set_capacity(CAPACITY);
    let boot = batch_brick_positions(&map, &streamer.window_positions(&map));
    let boot1 = batch_brick_positions(&map, &ahead1.window_positions(&map));
    let boot2 = batch_brick_positions(&map, &ahead2.window_positions(&map));
    r.apply_batch_owned(boot);
    r.apply_batch_owned(boot1);
    r.apply_batch_owned(boot2);
    let radius = streamer.radius_cubes();
    r.set_evict_hint(EvictHint {
        focus: [0.0, 0.0],
        velocity: [0.0; 2],
        window_r2: (radius * radius) as f64,
    });
    r.maybe_evict();
    let mut total_evicted = r.take_evicted().len();
    assert!(total_evicted > 0, "water-mark eviction never ran");
    assert!(r.brick_count <= CAPACITY);

    // Frontier drop pool: bricks behind the early path (never wanted again
    // once the focus moves on), dropped like an open-world chunk cache
    // rotation. Stops well before the final windows so the hole check below
    // never sees a dropped position.
    let mut pool: Vec<BrickPos> = Vec::new();
    for x in -40..=720 {
        for z in -40..=40 {
            pool.push(BrickPos::new(x, 0, z));
        }
    }
    let mut pool_at = 0usize;

    let mut zero_add_ticks = 0usize;
    let mut last_added: Vec<BrickPos> = Vec::new();
    for tick in 0..TICKS {
        // Drop trickle: keeps `pending_drop` non-empty at every batch (the
        // old drop-only early return starved the adds on exactly this).
        let end = (pool_at + DROP_PER_TICK).min(pool.len());
        if end > pool_at {
            streamer.drop_bricks(&pool[pool_at..end]);
            pool_at = end;
        }
        // Drive: the focus moves a full restream step every tick, so the
        // window swaps wholesale (removals + adds pressure every tick).
        let fx = (tick as f32 + 1.0) * STEP_CUBES;
        streamer.set_velocity([STEP_CUBES, 0.0]);
        streamer.update([fx, 0.0, 0.0]);
        let Some(batch) = streamer.take_batch(&map, BUDGET) else {
            continue;
        };
        // Render-thread order (mirrors the march wrapper): steer, drain the
        // water marks, then apply; evicted columns leave like removals.
        r.set_evict_hint(batch.hint);
        r.maybe_evict();
        last_added = batch
            .updates
            .iter()
            .filter(|u| !u.removed)
            .map(|u| u.pos)
            .collect();
        let applied = r.apply_batch_owned(batch);
        assert!(
            r.brick_count <= CAPACITY,
            "tick {tick}: {} resident bricks over cap {CAPACITY}",
            r.brick_count
        );
        if applied == 0 {
            zero_add_ticks += 1;
        }
        let evicted = r.take_evicted();
        total_evicted += evicted.len();
        for pos in &evicted {
            assert_eq!(
                probe(&r, *pos),
                None,
                "tick {tick}: evicted {pos:?} still probes resident (ghost brick)"
            );
        }
    }

    // The loader never stalled: adds went out on (almost) every tick.
    assert!(
        zero_add_ticks <= 3,
        "adds stalled on {zero_add_ticks}/{TICKS} ticks (loader deadlock)"
    );
    // Residency converged under the cap without overflowing into drops.
    assert!(r.brick_count > 0, "resident set drained to nothing");
    assert_eq!(r.dropped_brick_count(), 0, "capacity overflowed into drops");
    assert!(total_evicted > 0);
    // No unrefilled holes: everything the last tick added that the final
    // window still wants must be resident. Eviction only touches
    // out-of-window columns (in-window ones are pinned), and restream
    // refills anything the window moves onto.
    let final_focus_x = TICKS as f32 * STEP_CUBES;
    let radius_sq = radius * radius;
    for pos in &last_added {
        let dx = pos.x as f32 * 8.0 + 4.0 - final_focus_x;
        let dz = pos.z as f32 * 8.0 + 4.0;
        if dx * dx + dz * dz < radius_sq {
            assert!(
                r.has_brick(*pos),
                "hole: in-window {pos:?} missing after the last tick"
            );
        }
    }
}
