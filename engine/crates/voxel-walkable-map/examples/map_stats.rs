//! Prints build time and size of the walkable farm map, and checks for holes.
fn main() {
    let t = std::time::Instant::now();
    let map = voxel_walkable_map::build_walkable_map(0);
    println!(
        "built in {:.2?}: {} bricks, {:.0} MiB payload, spawn {:?}",
        t.elapsed(),
        map.world.brick_count(),
        map.world.payload_bytes() as f64 / (1 << 20) as f64,
        map.meta.spawn.position_voxels
    );
    let [x0, _, z0] = voxel_walkable_map::MAP_BOUNDS_MIN;
    let [x1, _, z1] = voxel_walkable_map::MAP_BOUNDS_MAX;
    let mut holes = Vec::new();
    for z in z0..z1 {
        for x in x0..x1 {
            if map.world.max_solid_y(x, z).is_none() {
                holes.push((x, z));
            }
        }
    }
    println!("columns with no solid: {}", holes.len());
    for h in holes.iter().take(10) {
        println!("  hole at {h:?}");
    }
}
