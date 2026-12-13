//! Far-LOD test harness: `--camera` (free camera at an offset from spawn)
//! and `--lod-shots <DIR>` (an unattended A/B tour of the far LOD settings).
//!
//! `--lod-shots` waits for the map to settle, then for every view in
//! [`VIEWS`] and every config in [`CONFIGS`] it switches the settings,
//! lets a few frames pass, times [`MEASURE_FRAMES`] presented frames,
//! captures `DIR/<view>_<config>.ppm` and appends a line to
//! `DIR/lod_report.txt`. It then restores the settings and exits. Nothing is
//! written to the player's `settings.json` (see `settings::NO_SAVE`).

use std::io::Write as _;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use voxel_engine::app::StepContext;
use voxel_march::CameraSnapshot;

use crate::settings::GameSettings;

/// Cubes per meter (1 cube = 1 inch).
const CUBES_PER_M: f32 = 1.0 / 0.0254;

/// `--camera dx,dy,dz,yaw,pitch`: meters from the spawn feet (+X east, +Y
/// up, +Z north), yaw/pitch in degrees (yaw 0 = north, 90 = east; pitch
/// positive looks up).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraArg {
    pub offset_m: [f32; 3],
    pub yaw_deg: f32,
    pub pitch_deg: f32,
}

impl CameraArg {
    pub fn parse(value: &str) -> Result<Self, String> {
        let parts: Vec<f32> = value
            .split(',')
            .map(|p| p.trim().parse::<f32>())
            .collect::<Result<_, _>>()
            .map_err(|_| format!("--camera expected dx,dy,dz,yaw,pitch numbers, got {value:?}"))?;
        if parts.len() != 5 || parts.iter().any(|v| !v.is_finite()) {
            return Err(format!(
                "--camera expected five numbers dx,dy,dz,yaw,pitch, got {value:?}"
            ));
        }
        Ok(Self {
            offset_m: [parts[0], parts[1], parts[2]],
            yaw_deg: parts[3],
            pitch_deg: parts[4].clamp(-89.0, 89.0),
        })
    }

    pub fn snapshot(self, spawn_feet: [f32; 3]) -> CameraSnapshot {
        CameraSnapshot::from_pose(
            [
                spawn_feet[0] + self.offset_m[0] * CUBES_PER_M,
                spawn_feet[1] + self.offset_m[1] * CUBES_PER_M,
                spawn_feet[2] + self.offset_m[2] * CUBES_PER_M,
            ],
            self.yaw_deg.to_radians(),
            self.pitch_deg.to_radians(),
        )
    }
}

/// Free camera for this run (`--camera`, or the active `--lod-shots` view).
pub static CAMERA: Mutex<Option<CameraArg>> = Mutex::new(None);

/// Output folder for `--lod-shots`.
pub static LOD_SHOTS: OnceLock<String> = OnceLock::new();

/// `--lod-views a,b`: only these [`VIEWS`] (all when unset).
pub static VIEW_FILTER: OnceLock<Vec<String>> = OnceLock::new();

/// `--lod-configs a,b`: only these [`CONFIGS`] (all when unset).
pub static CONFIG_FILTER: OnceLock<Vec<String>> = OnceLock::new();

/// Parses a comma list and checks every name against `known`.
pub fn parse_names(flag: &str, value: &str, known: &[&str]) -> Result<Vec<String>, String> {
    let names: Vec<String> = value
        .split(',')
        .map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty())
        .collect();
    if names.is_empty() {
        return Err(format!("{flag} needs a comma list of {}", known.join("|")));
    }
    for n in &names {
        if !known.contains(&n.as_str()) {
            return Err(format!(
                "{flag}: unknown {n:?}; expected {}",
                known.join("|")
            ));
        }
    }
    Ok(names)
}

fn wanted(filter: &OnceLock<Vec<String>>, name: &str) -> bool {
    filter.get().is_none_or(|f| f.iter().any(|n| n == name))
}

/// Tour items (view index, config index) after the filters.
fn items() -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for (v, view) in VIEWS.iter().enumerate() {
        for (c, config) in CONFIGS.iter().enumerate() {
            if wanted(&VIEW_FILTER, view.0) && wanted(&CONFIG_FILTER, config.0) {
                out.push((v, c));
            }
        }
    }
    out
}

/// The camera override, if any.
pub fn camera_override() -> Option<CameraArg> {
    *CAMERA.lock().unwrap_or_else(|e| e.into_inner())
}

/// Tour views: name, offset from spawn feet (m), yaw, pitch (deg).
///
/// The `field_edge_*` views look at the tutorial hay field west of the
/// farm driveway, whose road-side edge once showed the hollow crop interior
/// (docs/research/FAR_LOD.md "Field edges"): `field_edge_side` is the owner's
/// low view along the road (fine ring), `field_edge_face` faces the road-side
/// edge, `field_edge_road` puts the south edge in the 2× ring (10–20 m) and
/// `field_edge_rise` sees both tutorial fields' edges from 6 m up.
pub const VIEWS: [(&str, [f32; 3], f32, f32); 8] = [
    ("eye_north", [0.0, 1.7, 0.0], 0.0, -2.0),
    ("eye_west", [0.0, 1.7, 0.0], -90.0, -2.0),
    ("rise_25m", [0.0, 25.0, 0.0], -45.0, -10.0),
    ("aerial_70m", [0.0, 70.0, -20.0], -30.0, -28.0),
    ("field_edge_side", [10.4, 2.5, 4.8], -8.0, -12.0),
    ("field_edge_face", [10.4, 1.2, 12.6], -70.0, -4.0),
    ("field_edge_road", [9.9, 1.7, -3.0], -15.0, -5.0),
    ("field_edge_rise", [25.0, 6.0, 0.0], -40.0, -12.0),
];

/// Tour configs: name, brick boxes, field proxy, debug tint.
pub const CONFIGS: [(&str, bool, bool, bool); 5] = [
    ("off", false, false, false),
    ("boxes", true, false, false),
    ("proxy", false, true, false),
    ("both", true, true, false),
    ("tint", true, true, true),
];

/// Frames to wait after a switch before timing (caches, uploads settle).
const SETTLE_FRAMES: u64 = 6;
/// Presented frames timed per (view, config).
pub const MEASURE_FRAMES: u64 = 24;
/// Frames to wait after the map loads before the first view.
const WARMUP_FRAMES: u64 = 45;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    Warmup,
    Settle,
    Measure,
    Shot,
    Done,
}

struct Tour {
    phase: Phase,
    item: usize,
    since_frame: u64,
    since_time: Instant,
    original: Option<GameSettings>,
}

static TOUR: Mutex<Option<Tour>> = Mutex::new(None);

fn write_report(dir: &str, line: &str) {
    log::info!("lod shots: {line}");
    let path = format!("{dir}/lod_report.txt");
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = writeln!(f, "{line}");
    }
}

/// One step of the tour (no-op without `--lod-shots`). Call every sim tick
/// while playing.
pub fn tick(step: &StepContext<'_>, settings: &Mutex<GameSettings>) {
    let Some(dir) = LOD_SHOTS.get() else {
        return;
    };
    let frames = step.app.frame_stats().frames;
    let mut guard = TOUR.lock().unwrap_or_else(|e| e.into_inner());
    let tour = guard.get_or_insert_with(|| {
        let _ = std::fs::remove_file(format!("{dir}/lod_report.txt"));
        write_report(
            dir,
            &format!(
                "# view config ms_per_frame fps ({MEASURE_FRAMES} frames each; presented-frame wall time)"
            ),
        );
        Tour {
            phase: Phase::Warmup,
            item: 0,
            since_frame: frames,
            since_time: Instant::now(),
            original: settings.lock().ok().map(|s| s.clone()),
        }
    });
    let list = items();
    let total = list.len();
    if total == 0 {
        step.app.request_exit();
        return;
    }
    match tour.phase {
        Phase::Warmup | Phase::Settle => {
            let wait = if tour.phase == Phase::Warmup {
                WARMUP_FRAMES
            } else {
                SETTLE_FRAMES
            };
            if frames >= tour.since_frame + wait {
                if tour.phase == Phase::Warmup {
                    apply_item(list[tour.item], settings);
                    tour.phase = Phase::Settle;
                    tour.since_frame = frames;
                } else {
                    tour.phase = Phase::Measure;
                    tour.since_frame = frames;
                    tour.since_time = Instant::now();
                }
            }
        }
        Phase::Measure => {
            if frames >= tour.since_frame + MEASURE_FRAMES {
                let n = (frames - tour.since_frame).max(1);
                let ms = tour.since_time.elapsed().as_secs_f64() * 1000.0 / n as f64;
                let (view, config) = names(list[tour.item]);
                write_report(
                    dir,
                    &format!("{view} {config} {ms:.2} {:.1}", 1000.0 / ms.max(1e-3)),
                );
                step.app
                    .capture_next_frame(format!("{dir}/{view}_{config}.ppm"));
                tour.phase = Phase::Shot;
            }
        }
        Phase::Shot => {
            if !step.app.capture_pending() {
                tour.item += 1;
                if tour.item >= total {
                    if let (Some(orig), Ok(mut s)) = (tour.original.take(), settings.lock()) {
                        *s = orig;
                    }
                    *CAMERA.lock().unwrap_or_else(|e| e.into_inner()) = None;
                    tour.phase = Phase::Done;
                    write_report(dir, "# done");
                    step.app.request_exit();
                } else {
                    apply_item(list[tour.item], settings);
                    tour.phase = Phase::Settle;
                    tour.since_frame = frames;
                }
            }
        }
        Phase::Done => {}
    }
}

fn names(item: (usize, usize)) -> (&'static str, &'static str) {
    (VIEWS[item.0].0, CONFIGS[item.1].0)
}

fn apply_item(item: (usize, usize), settings: &Mutex<GameSettings>) {
    let (_, offset_m, yaw_deg, pitch_deg) = VIEWS[item.0];
    let (_, boxes, proxy, tint) = CONFIGS[item.1];
    *CAMERA.lock().unwrap_or_else(|e| e.into_inner()) = Some(CameraArg {
        offset_m,
        yaw_deg,
        pitch_deg,
    });
    if let Ok(mut s) = settings.lock() {
        s.far_brick_lod = boxes;
        s.field_proxy = proxy;
        s.lod_debug_tint = tint;
        // Timing must not include the perf panel's own draw cost changes.
        s.show_overlay = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_arg_parses_and_offsets_in_meters() {
        let c = CameraArg::parse("1, 2.5, -3, 90, -10").unwrap();
        assert_eq!(c.offset_m, [1.0, 2.5, -3.0]);
        let snap = c.snapshot([100.0, 50.0, 0.0]);
        assert!((snap.eye[1] - (50.0 + 2.5 / 0.0254)).abs() < 1e-3);
        assert!((snap.yaw - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        assert!(CameraArg::parse("1,2,3").is_err());
        assert!(CameraArg::parse("a,b,c,d,e").is_err());
        assert_eq!(CameraArg::parse("0,0,0,0,120").unwrap().pitch_deg, 89.0);
    }

    #[test]
    fn tour_covers_every_view_and_config() {
        assert_eq!(items().len(), VIEWS.len() * CONFIGS.len());
        assert_eq!(names((0, 0)), ("eye_north", "off"));
        assert_eq!(names((3, 4)), (VIEWS[3].0, "tint"));
        assert!(parse_names("--x", "off,both", &["off", "both"]).is_ok());
        assert!(parse_names("--x", "nope", &["off"]).is_err());
        assert!(parse_names("--x", "", &["off"]).is_err());
    }
}
