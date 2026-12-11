//! WP-S01 done-when coverage: mount on R_load, unmount on R_unload + time,
//! and no thrash in the hysteresis band.

use voxel_bricks::ChunkPos;

use crate::{Focus, ResidencyConfig, ResidencyConfigError, ResidencyEvent, ResidencyTracker, Ring};

fn cfg(hot: u32, load: u32, unload: u32, hold_ms: u64) -> ResidencyConfig {
    ResidencyConfig {
        hot_radius_chunks: hot,
        load_radius_chunks: load,
        unload_radius_chunks: unload,
        unload_hold_ms: hold_ms,
    }
}

fn mounts(events: &[ResidencyEvent]) -> Vec<(ChunkPos, Ring)> {
    events
        .iter()
        .filter_map(|e| match e {
            ResidencyEvent::Mount { chunk, ring } => Some((*chunk, *ring)),
            _ => None,
        })
        .collect()
}

fn unmounts(events: &[ResidencyEvent]) -> Vec<ChunkPos> {
    events
        .iter()
        .filter_map(|e| match e {
            ResidencyEvent::Unmount { chunk } => Some(*chunk),
            _ => None,
        })
        .collect()
}

#[test]
fn config_rejects_bad_radii() {
    assert!(matches!(
        cfg(3, 2, 4, 100).validated(),
        Err(ResidencyConfigError::HotOutsideLoad { .. })
    ));
    assert!(matches!(
        cfg(1, 2, 2, 100).validated(),
        Err(ResidencyConfigError::UnloadNotBeyondLoad { .. })
    ));
    assert!(cfg(1, 2, 3, 100).validated().is_ok());
}

#[test]
fn entering_r_load_mounts_hot_and_warm() {
    // R_load = 2, hot = 1 → center Hot, edge Warm.
    let mut t = ResidencyTracker::new(cfg(1, 2, 4, 500));
    let focus = Focus::at(ChunkPos::new(0, 0, 0));
    let events = t.tick(0, &[focus]);

    let edge = ChunkPos::new(2, 0, 0);
    let near = ChunkPos::new(1, 0, 0);
    assert!(mounts(&events).contains(&(focus.chunk, Ring::Hot)));
    assert!(mounts(&events).contains(&(near, Ring::Hot)));
    assert!(mounts(&events).contains(&(edge, Ring::Warm)));
    assert_eq!(t.ring_of(focus.chunk), Ring::Hot);
    assert_eq!(t.ring_of(edge), Ring::Warm);
    assert_eq!(t.ring_of(ChunkPos::new(3, 0, 0)), Ring::Cold);
    // Chebyshev ball radius 2 → 5³ = 125 chunks.
    assert_eq!(t.mounted_count(), 125);
}

#[test]
fn leaving_r_unload_plus_time_gate_unmounts() {
    let mut t = ResidencyTracker::new(cfg(1, 2, 4, 500));
    let probe = ChunkPos::new(2, 0, 0);
    t.tick(0, &[Focus::at(ChunkPos::new(0, 0, 0))]);
    assert!(t.is_mounted(probe));

    // Move focus so probe is at distance 5 (> unload 4).
    let far = Focus::at(ChunkPos::new(-3, 0, 0));
    let e1 = t.tick(100, &[far]);
    assert!(unmounts(&e1).is_empty(), "time gate not elapsed yet");
    assert!(t.is_mounted(probe));

    let e2 = t.tick(599, &[far]);
    assert!(unmounts(&e2).is_empty(), "599-100=499 < 500");
    assert!(t.is_mounted(probe));

    let e3 = t.tick(600, &[far]);
    assert!(
        unmounts(&e3).contains(&probe),
        "600-100=500 ≥ hold → unmount"
    );
    assert!(!t.is_mounted(probe));
    assert_eq!(t.ring_of(probe), Ring::Cold);
}

#[test]
fn reenter_unload_radius_cancels_pending_unmount() {
    let mut t = ResidencyTracker::new(cfg(1, 2, 4, 500));
    let probe = ChunkPos::new(2, 0, 0);
    t.tick(0, &[Focus::at(ChunkPos::new(0, 0, 0))]);

    // Outside unload.
    t.tick(100, &[Focus::at(ChunkPos::new(-3, 0, 0))]);
    // Back inside unload (distance 3) but still outside load (2) — hysteresis band.
    let e = t.tick(400, &[Focus::at(ChunkPos::new(-1, 0, 0))]);
    assert!(unmounts(&e).is_empty());
    assert!(t.is_mounted(probe));

    // Leave again; timer must restart (not inherit the old 100ms start).
    t.tick(450, &[Focus::at(ChunkPos::new(-3, 0, 0))]);
    let e = t.tick(900, &[Focus::at(ChunkPos::new(-3, 0, 0))]);
    assert!(
        unmounts(&e).is_empty(),
        "900-450=450 < 500; timer restarted"
    );
    let e = t.tick(950, &[Focus::at(ChunkPos::new(-3, 0, 0))]);
    assert!(unmounts(&e).contains(&probe));
}

#[test]
fn no_thrash_when_oscillating_in_hysteresis_band() {
    // Without R_unload > R_load, oscillating across the load edge would
    // mount/unmount every tick. With hysteresis, the band is stable.
    let mut t = ResidencyTracker::new(cfg(1, 2, 4, 200));
    let probe = ChunkPos::new(2, 0, 0);

    // Mount under load.
    t.tick(0, &[Focus::at(ChunkPos::new(0, 0, 0))]);
    assert!(t.is_mounted(probe));

    let mut mount_events = 0usize;
    let mut unmount_events = 0usize;

    // Oscillate focus so probe distance alternates 2 (on load edge) and 3
    // (inside unload, outside load) for many ticks.
    for i in 0..40 {
        let now = 10 + i * 10;
        let focus = if i % 2 == 0 {
            Focus::at(ChunkPos::new(0, 0, 0)) // dist(probe)=2
        } else {
            Focus::at(ChunkPos::new(-1, 0, 0)) // dist(probe)=3
        };
        let events = t.tick(now, &[focus]);
        mount_events += mounts(&events).iter().filter(|(c, _)| *c == probe).count();
        unmount_events += unmounts(&events).iter().filter(|c| **c == probe).count();
        assert!(
            t.is_mounted(probe),
            "probe must stay mounted during band oscillation (tick {i})"
        );
    }

    assert_eq!(mount_events, 0, "no remount thrash for probe");
    assert_eq!(unmount_events, 0, "no unmount thrash for probe");
}

#[test]
fn focus_union_keeps_vehicle_chunk_mounted() {
    let mut t = ResidencyTracker::new(cfg(1, 2, 4, 100));
    let player = Focus::at(ChunkPos::new(0, 0, 0));
    let vehicle = Focus::at(ChunkPos::new(10, 0, 0));
    t.tick(0, &[player, vehicle]);

    let under_vehicle = ChunkPos::new(10, 0, 0);
    assert_eq!(t.ring_of(under_vehicle), Ring::Hot);

    // Player walks away alone would unload vehicle chunks; union must not.
    let e = t.tick(1_000, &[Focus::at(ChunkPos::new(-20, 0, 0)), vehicle]);
    assert!(!unmounts(&e).contains(&under_vehicle));
    assert!(t.is_mounted(under_vehicle));
}

#[test]
fn hot_to_warm_emits_ring_changed() {
    let mut t = ResidencyTracker::new(cfg(1, 2, 4, 500));
    let probe = ChunkPos::new(1, 0, 0);
    t.tick(0, &[Focus::at(ChunkPos::new(0, 0, 0))]);
    assert_eq!(t.ring_of(probe), Ring::Hot);

    // Move so probe is at distance 2 → Warm.
    let events = t.tick(10, &[Focus::at(ChunkPos::new(-1, 0, 0))]);
    assert!(events.contains(&ResidencyEvent::RingChanged {
        chunk: probe,
        ring: Ring::Warm,
    }));
    assert_eq!(t.ring_of(probe), Ring::Warm);
}

#[test]
fn hysteresis_band_does_not_mount_cold_chunk() {
    // Chunk at distance 3: outside R_load=2, inside R_unload=4.
    // Sitting in the band must not mount it.
    let mut t = ResidencyTracker::new(cfg(1, 2, 4, 500));
    let band = ChunkPos::new(3, 0, 0);
    t.tick(0, &[Focus::at(ChunkPos::new(0, 0, 0))]);
    assert!(!t.is_mounted(band));
    assert_eq!(t.ring_of(band), Ring::Cold);
}
