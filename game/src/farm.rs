//! Life around the house: sleeping and "wait until ripe", the ambient
//! grandpa, and the Farm panel (`docs/gameplay/STORY_AND_PROGRESSION.md` §5
//! and §9).

use voxel_bricks::BrickMap;
use voxel_field::{CropKind, FieldMap};
use voxel_quest::FieldStatus;
use voxel_walkable_map::starter_field_rects;

use crate::character::CharacterBody;
use crate::story::FieldCrop;
use crate::ui_draw::UiDraw;

/// Farmhouse porch step (matches `build_farmhouse` in the map generator).
const PORCH: [f32; 2] = [3103.0, -2115.0];
/// How close to the porch the player can turn in (cubes, ≈ 2.3 m).
const PORCH_REACH: f32 = 90.0;
/// Sleeping ends at this hour.
pub const WAKE_HOUR: u8 = 6;
/// Ripeness is sampled every this many cubes.
const RIPE_SAMPLE: usize = 32;

/// Grandpa's spot in the yard, east of the porch.
const GRANDPA_XZ: [i32; 2] = [3200, -2080];
/// Catalog farmer with the grey hair.
const GRANDPA_ID: u8 = 2;
/// He turns to watch a player this close (cubes, ≈ 7.6 m).
const GRANDPA_LOOK: f32 = 300.0;

pub fn at_porch(feet: [f32; 3]) -> bool {
    (feet[0] - PORCH[0]).hypot(feet[2] - PORCH[1]) <= PORCH_REACH
}

/// Game days until the next starter field with growing wheat is ripe all
/// over; `None` when no wheat is still on its way.
pub fn days_until_ripe(fields: &FieldMap) -> Option<f32> {
    starter_field_rects()
        .iter()
        .filter_map(|&(_, [x0, z0, x1, z1])| {
            let mut latest: Option<f32> = None;
            for z in (z0..z1).step_by(RIPE_SAMPLE) {
                for x in (x0..x1).step_by(RIPE_SAMPLE) {
                    let Some(s) = fields.crop_status(x, z) else {
                        continue;
                    };
                    let days = s.state.days_to_ripe;
                    if s.crop == CropKind::Wheat
                        && !s.state.ripe
                        && !s.state.withered
                        && days.is_finite()
                    {
                        latest = Some(latest.map_or(days, |d| d.max(days)));
                    }
                }
            }
            latest
        })
        .min_by(f32::total_cmp)
}

/// The ambient grandpa. He gates nothing.
#[derive(Debug, Clone)]
pub struct Grandpa {
    pub body: CharacterBody,
    pub feet: [f32; 3],
    /// Facing (radians, 0 = +Z).
    pub yaw: f32,
}

impl Grandpa {
    pub fn new(world: &BrickMap) -> Self {
        let [x, z] = GRANDPA_XZ;
        let y = world.max_solid_y(x, z).map_or(26.0, |y| y as f32 + 1.0);
        Self {
            body: CharacterBody::new(GRANDPA_ID),
            feet: [x as f32, y, z as f32],
            yaw: 0.0,
        }
    }

    /// Idles, and turns to a nearby player.
    pub fn tick(&mut self, player: [f32; 3], dt: f32) {
        self.body.advance(0.0, dt);
        let (dx, dz) = (player[0] - self.feet[0], player[2] - self.feet[2]);
        self.yaw = if dx.hypot(dz) <= GRANDPA_LOOK {
            dx.atan2(dz)
        } else {
            0.0
        };
    }
}

/// Mowed / ploughed / sown / growth / harvested for both starter fields.
pub fn draw_farm_panel(
    ui: &mut UiDraw,
    screen: (u32, u32),
    fields: &[FieldStatus; 2],
    crops: &[FieldCrop; 2],
) {
    let k = (screen.1 as f32 / 1080.0).clamp(0.6, 2.0);
    let w = 520.0 * k;
    let line = 24.0 * k;
    let pad = 16.0 * k;
    let h = pad * 2.0 + line * 8.0;
    let x = (screen.0 as f32 - w) * 0.5;
    let y = (screen.1 as f32 - h) * 0.5;
    ui.rect(x, y, w, h, [0.04, 0.035, 0.03, 0.86]);
    let ink = [0.96, 0.94, 0.88, 1.0];
    let gold = [0.99, 0.90, 0.55, 1.0];
    let columns = [x + pad, x + 150.0 * k, x + 335.0 * k];
    let mut ty = y + pad;
    ui.text(true, 19.0 * k, columns[0], ty, "Farm", gold);
    ui.text(true, 17.0 * k, columns[1], ty, "Field 1", gold);
    ui.text(true, 17.0 * k, columns[2], ty, "Field 2", gold);
    ty += line + 6.0 * k;
    // Rounded down so a field never reads done early.
    let pct = |v: f32| format!("{} %", (v.clamp(0.0, 1.0) * 100.0) as u32);
    let both = |f: &dyn Fn(usize) -> String| [f(0), f(1)];
    let rows = [
        ("Mowed", both(&|i| pct(fields[i].mowed))),
        ("Ploughed", both(&|i| pct(fields[i].ploughed))),
        (
            "Sown",
            both(&|i| match crops[i].crop {
                Some(c) => format!("{} {}", c.label(), pct(crops[i].sown)),
                None => "No".to_string(),
            }),
        ),
        (
            "Growth",
            both(&|i| match crops[i].growth {
                Some((stage, stages, _)) => format!("Stage {stage} of {stages}"),
                None => "-".to_string(),
            }),
        ),
        (
            "Ripe in",
            both(&|i| match crops[i].growth {
                Some((_, _, Some(month))) => voxel_time::month_short_name(month).to_string(),
                _ => "-".to_string(),
            }),
        ),
        ("Harvested", both(&|i| pct(fields[i].wheat_harvested))),
    ];
    for (name, values) in rows {
        ui.text(false, 15.0 * k, columns[0], ty, name, ink);
        for (i, value) in values.iter().enumerate() {
            ui.text(false, 15.0 * k, columns[i + 1], ty, value, ink);
        }
        ty += line;
    }
}
