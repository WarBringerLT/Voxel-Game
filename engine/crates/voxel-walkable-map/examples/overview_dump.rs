//! Builds the full farm and writes its top-down overview as a binary PPM
//! plus a plot list (`number x z area_m2 crop label_col label_row`), for
//! eyeballing the layout: `cargo run --release -p voxel-walkable-map
//! --example overview_dump -- out_dir`.
use std::io::Write;

fn main() {
    let dir = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    let t = std::time::Instant::now();
    let map = voxel_walkable_map::build_walkable_map(0);
    println!("built in {:.1?}", t.elapsed());
    let t = std::time::Instant::now();
    let (w, h, rgba) = voxel_walkable_map::render_overview(&map.world);
    println!("overview {w}×{h} in {:.1?}", t.elapsed());
    let mut f = std::fs::File::create(format!("{dir}/overview.ppm")).unwrap();
    write!(f, "P6\n{w} {h}\n255\n").unwrap();
    let rgb: Vec<u8> = rgba.chunks(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
    f.write_all(&rgb).unwrap();
    let mut plots = std::fs::File::create(format!("{dir}/plots.txt")).unwrap();
    for p in &map.meta.plots.plots {
        writeln!(
            plots,
            "{} {:.0} {:.0} {:.1} {} {} {} {}",
            p.number,
            p.center[0],
            p.center[1],
            p.area_m2,
            p.crop.name(),
            p.label_px[0],
            p.label_px[1],
            p.size_label()
        )
        .unwrap();
    }
    println!("{} plots", map.meta.plots.plots.len());
    let overview = voxel_walkable_map::OverviewImage {
        width: w,
        height: h,
        rgba,
    };
    let path = std::path::Path::new(&dir).join("cache.vxw");
    let t = std::time::Instant::now();
    let bytes = voxel_walkable_map::save_world_cache(&path, &map, &overview).unwrap();
    println!("cache {} MiB written in {:.1?}", bytes >> 20, t.elapsed());
    drop(map);
    let t = std::time::Instant::now();
    let (back, _) = voxel_walkable_map::load_world_cache(&path, |_| {}).unwrap();
    println!(
        "cache loaded in {:.1?}: {} bricks",
        t.elapsed(),
        back.world.brick_count()
    );
}
