//! Prints build time and size of the walkable farm map, and checks for holes.
fn rss_mib() -> u64 {
    let Ok(status) = std::fs::read_to_string("/proc/self/status") else {
        return 0;
    };
    status
        .lines()
        .find_map(|line| {
            line.strip_prefix("VmRSS:")
                .and_then(|rest| rest.split_whitespace().next())
                .and_then(|kb| kb.parse::<u64>().ok())
        })
        .map(|kb| kb / 1024)
        .unwrap_or(0)
}

fn main() {
    let t = std::time::Instant::now();
    let map = voxel_walkable_map::build_walkable_map(0);
    println!("rss after build: {} MiB", rss_mib());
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
    let mut ground = 0usize;
    let mut canopy = 0usize;
    for (pos, _) in map.world.iter_bricks() {
        if pos.y <= 8 {
            ground += 1;
        } else {
            canopy += 1;
        }
    }
    println!("bricks y<=8: {ground}, y>8: {canopy}");
    println!("columns with no solid: {}", holes.len());
    let spawn = map.meta.spawn.position_voxels;
    let mut dists: Vec<i64> = map
        .world
        .iter_bricks()
        .map(|(pos, _)| {
            let c = pos.min_voxel();
            let dx = c.x as i64 + 4 - spawn[0] as i64;
            let dy = c.y as i64 + 4 - spawn[1] as i64;
            let dz = c.z as i64 + 4 - spawn[2] as i64;
            dx * dx + dy * dy + dz * dz
        })
        .collect();
    dists.sort_unstable();
    for n in [800_000usize, 1_000_000, 1_500_000, 3_500_000] {
        if let Some(&d2) = dists.get(n.min(dists.len()) - 1) {
            let metres = (d2 as f64).sqrt() * 0.0254;
            println!("nearest {n} bricks reach {metres:.0} m from spawn");
        }
    }
    for h in holes.iter().take(10) {
        println!("  hole at {h:?}");
    }
}
