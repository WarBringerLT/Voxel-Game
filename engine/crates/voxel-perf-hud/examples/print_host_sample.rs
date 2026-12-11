fn main() {
    let s = voxel_perf_hud::HostSampler::start();
    // Spin ~200ms on this thread so process CPU is visible.
    let t = std::time::Instant::now();
    let mut x = 0u64;
    while t.elapsed().as_millis() < 200 {
        x = x.wrapping_add(1);
    }
    std::hint::black_box(x);
    std::thread::sleep(std::time::Duration::from_millis(350));
    let snap = s.snapshot();
    println!("cpu_process={:?}", snap.cpu_process_pct);
    println!("cpu_system={:?}", snap.cpu_system_pct);
    println!("ram_process_mib={:?}", snap.ram_process_mib);
    println!("ram_pct={:?}", snap.ram_process_pct_of_system);
    println!("ram_system_total_mib={:?}", snap.ram_system_total_mib);
    println!("gpu_util={:?}", snap.gpu_util_pct);
    println!("vram={:?}/{:?}", snap.vram_used_mib, snap.vram_total_mib);
}
