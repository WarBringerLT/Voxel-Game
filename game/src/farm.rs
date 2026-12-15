//! Life around the house: sleeping and "wait until ripe", the ambient
//! grandpa, and the Farm panel (`docs/gameplay/STORY_AND_PROGRESSION.md` §5
//! and §9).

use voxel_bricks::BrickMap;
use voxel_field::{CropKind, FieldMap};
use voxel_quest::FieldStatus;
use voxel_walkable_map::starter_field_rects;

use crate::character::CharacterBody;
use crate::story::FieldCrop;
use crate::theme::{self, Icon};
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
    let k = theme::scale(screen).max(0.75);
    let w = 560.0 * k;
    let line = 32.0 * k;
    let pad = 16.0 * k;
    let head = 56.0 * k;
    let h = head + line * 7.0 + pad;
    let x = (screen.0 as f32 - w) * 0.5;
    let y = (screen.1 as f32 - h) * 0.5;
    theme::panel(ui, (x, y, w, h), k);
    theme::header(ui, (x, y, w, h), k, head, Icon::Wheat, "Farm");
    let columns = [x + pad, x + 160.0 * k, x + 360.0 * k];
    let col_w = 180.0 * k;
    let mut cy = y + head + line * 0.6;
    theme::text_left(ui, true, 16.0 * k, columns[1], cy, "Field 1", theme::GOLD);
    theme::text_left(ui, true, 16.0 * k, columns[2], cy, "Field 2", theme::GOLD);
    cy += line;
    // Rounded down so a field never reads done early.
    let pct = |v: f32| format!("{} %", (v.clamp(0.0, 1.0) * 100.0) as u32);
    // Text and, for percentages, the bar under it.
    let both = |f: &dyn Fn(usize) -> (String, Option<f32>)| [f(0), f(1)];
    let share = |v: f32| (pct(v), Some(v));
    let rows = [
        ("Mowed", both(&|i| share(fields[i].mowed))),
        ("Ploughed", both(&|i| share(fields[i].ploughed))),
        (
            "Sown",
            both(&|i| match crops[i].crop {
                Some(c) => (
                    format!("{} {}", c.label(), pct(crops[i].sown)),
                    Some(crops[i].sown),
                ),
                None => ("No".to_string(), None),
            }),
        ),
        (
            "Growth",
            both(&|i| match crops[i].growth {
                Some((stage, stages, _)) => (
                    if stage >= stages {
                        "Ready to harvest".to_string()
                    } else {
                        format!("Stage {stage} of {stages}")
                    },
                    Some(f32::from(stage) / f32::from(stages.max(1))),
                ),
                None => ("-".to_string(), None),
            }),
        ),
        (
            "Ripe in",
            both(&|i| match crops[i].growth {
                Some((_, _, Some(month))) => {
                    (voxel_time::month_short_name(month).to_string(), None)
                }
                _ => ("-".to_string(), None),
            }),
        ),
        ("Harvested", both(&|i| share(fields[i].wheat_harvested))),
    ];
    for (n, (name, values)) in rows.into_iter().enumerate() {
        if n % 2 == 0 {
            ui.rounded_rect(
                x + pad * 0.5,
                cy - line * 0.5,
                w - pad,
                line,
                6.0 * k,
                [1.0, 1.0, 1.0, 0.035],
            );
        }
        theme::text_left(ui, false, 15.0 * k, columns[0], cy, name, theme::MUTED);
        for (i, (value, bar)) in values.into_iter().enumerate() {
            let cx = columns[i + 1];
            let lift = if bar.is_some() { 4.0 * k } else { 0.0 };
            theme::text_left(ui, false, 15.0 * k, cx, cy - lift, &value, theme::INK);
            if let Some(frac) = bar {
                let r = (cx, cy + 7.0 * k, col_w, 5.0 * k);
                theme::progress(ui, r, frac, theme::GOOD, None);
            }
        }
        cy += line;
    }
}
