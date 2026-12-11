//! Micro-benchmarks for WP-E02. Run with:
//!
//! ```text
//! cargo bench -p voxel-bricks --bench bricks
//! ```

use std::hint::black_box;
use std::time::Instant;

use voxel_bricks::{
    AIR, Aabb, BrickMap, VoxelBox, VoxelPos, BlockId,
};

fn millis(iters: u32, mut body: impl FnMut()) -> f64 {
    // Warmup.
    for _ in 0..iters.min(8) {
        body();
    }
    let start = Instant::now();
    for _ in 0..iters {
        body();
    }
    start.elapsed().as_secs_f64() * 1000.0 / iters as f64
}

fn nanos(iters: u32, mut body: impl FnMut()) -> f64 {
    millis(iters, &mut body) * 1_000_000.0
}

fn main() {
    println!("voxel-bricks benches (WP-E02)");
    println!("----------------------------------------");

    // Bulk fill of a 64³ region (512 bricks if dense).
    let region_64 = VoxelBox::from_min_size(VoxelPos::new(-32, 0, -32), [64, 64, 64]);
    let fill_ms = millis(20, || {
        let mut map = BrickMap::new();
        map.fill(black_box(region_64), black_box(1)).unwrap();
        black_box(map.brick_count());
    });
    println!(
        "bulk fill 64³ uniform dirt:     {fill_ms:.3} ms  ({} voxels)",
        region_64.volume()
    );

    // Bulk fill of a thin terrain slab: 256×1×256 = 65536 voxels spanning 1024 bricks.
    let slab = VoxelBox::from_min_size(VoxelPos::new(-128, 0, -128), [256, 1, 256]);
    let slab_ms = millis(50, || {
        let mut map = BrickMap::new();
        map.fill(black_box(slab), black_box(1)).unwrap();
        black_box(map.brick_count());
    });
    println!(
        "bulk fill 256×1×256 slab:       {slab_ms:.3} ms  ({} voxels, {} bricks)",
        slab.volume(),
        256 * 256 / 64
    );

    // Mixed write_box across brick seams.
    let mixed = VoxelBox::from_min_size(VoxelPos::new(-8, -8, -8), [32, 16, 32]);
    let ids: Vec<BlockId> = (0..mixed.volume() as u16)
        .map(|i| (i % 9) + 1)
        .collect();
    let write_ms = millis(20, || {
        let mut map = BrickMap::new();
        map.write_box(black_box(mixed), black_box(&ids)).unwrap();
        black_box(map.payload_bytes());
    });
    println!(
        "write_box 32×16×32 mixed ids:   {write_ms:.3} ms  ({} voxels)",
        mixed.volume()
    );

    // Single-voxel edits on a pre-filled world.
    let mut map = BrickMap::new();
    map.fill(region_64, 1).unwrap();
    map.drain_dirty();
    let mut toggle = 0u16;
    let edit_ns = nanos(50_000, || {
        toggle ^= 1;
        let id = if toggle == 0 { AIR } else { 2 };
        map.set(black_box(VoxelPos::new(0, 0, 0)), black_box(id));
    });
    println!("single-voxel edit (hot brick): {edit_ns:.1} ns");

    // Cold single-voxel edit that allocates a new brick each time then clears it.
    let mut map = BrickMap::new();
    let mut n = 0i32;
    let cold_ns = nanos(20_000, || {
        n = n.wrapping_add(17);
        let pos = VoxelPos::new(n * 8, 0, n * 3);
        map.set(black_box(pos), 4);
        map.set(black_box(pos), AIR);
    });
    println!("single-voxel alloc+free:       {cold_ns:.1} ns");

    // Solid point query.
    let mut map = BrickMap::new();
    map.fill(slab, 1).unwrap();
    let solid_ns = nanos(200_000, || {
        black_box(map.is_solid_at(black_box(VoxelPos::new(3, 0, -7))));
        black_box(map.is_solid_at(black_box(VoxelPos::new(3, 1, -7))));
    });
    println!("is_solid_at pair (hit+miss):   {solid_ns:.1} ns");

    // Solid box query — player-sized AABB.
    let player = Aabb::new([-0.4, 0.0, -0.4], [0.4, 2.6, 0.4]);
    let box_ns = nanos(100_000, || {
        black_box(map.box_hits_solid(black_box(player)));
    });
    println!("box_hits_solid (player AABB):  {box_ns:.1} ns");

    // Memory sample for the report.
    let mut map = BrickMap::new();
    map.fill(region_64, 1).unwrap();
    println!();
    println!(
        "memory sample 64³ uniform:     {} bricks, {} payload bytes (constant = 0 B/brick heap)",
        map.brick_count(),
        map.payload_bytes()
    );
    let mut map = BrickMap::new();
    map.write_box(mixed, &ids).unwrap();
    println!(
        "memory sample 32×16×32 mixed:  {} bricks, {} payload bytes",
        map.brick_count(),
        map.payload_bytes()
    );
}
