//! Field readout for the play HUD.
//!
//! Looks along the camera, then at the column under the player. Sown and
//! growing columns read their crop calendar sowing (`voxel_field::CropStatus`):
//! stage "n of m" and growth %, days until ready (game days), and the yield
//! % from the sowing window and withering (CROPS_AND_SEASONS.md).

use voxel_field::{Cover, CropKind, CropStatus, FieldMap};
use voxel_walkable_map::{CropKind as MapCrop, GrowthStage, PlotInfo};

use crate::map_ui::{MapData, world_to_map};

/// How many growing stages this crop uses on the HUD.
pub fn stage_count(crop: MapCrop) -> u8 {
    match crop {
        MapCrop::HayGrass => 3,
        MapCrop::Wheat | MapCrop::Potato => 4,
        MapCrop::Carrot | MapCrop::Sunflower => 5,
        MapCrop::Sugarcane => 6,
    }
}

fn map_crop(kind: CropKind) -> MapCrop {
    match kind {
        CropKind::Wheat => MapCrop::Wheat,
        CropKind::Carrot => MapCrop::Carrot,
        CropKind::Potato => MapCrop::Potato,
        CropKind::Hay => MapCrop::HayGrass,
        CropKind::Sugarcane => MapCrop::Sugarcane,
        CropKind::Sunflower => MapCrop::Sunflower,
        CropKind::Other => MapCrop::Wheat,
    }
}

/// Generated stage mapped onto this crop's own stage count (1-based).
pub fn stage_index(crop: MapCrop, stage: GrowthStage) -> u8 {
    let m = stage_count(crop);
    let t = stage.index() as f32 / 3.0;
    (1 + (t * (m - 1) as f32).round() as u8).clamp(1, m)
}

fn crop_name(crop: MapCrop) -> &'static str {
    match crop {
        MapCrop::Carrot => "Carrots",
        MapCrop::Wheat => "Wheat",
        MapCrop::Potato => "Potatoes",
        MapCrop::HayGrass => "Hay grass",
        MapCrop::Sugarcane => "Sugarcane",
        MapCrop::Sunflower => "Sunflowers",
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct FieldHud {
    pub crop: String,
    /// "2 of 4 · 45%", "Ready to harvest", "Sown", "Harvested".
    pub stage: String,
    pub fertilized: bool,
    /// "Ready in 3 days", "Withered", "—"; empty when `ready`.
    pub eta: String,
    /// "Yield 100%" (sowing window × withering), or "—".
    pub yield_text: String,
    /// The crop is ready (draw the ETA row highlighted).
    pub ready: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct CompassMark {
    pub label: &'static str,
    /// Radians, 0 = ahead, positive to the right.
    pub bearing: f32,
}

fn plot_at(map: &MapData, x: f32, z: f32) -> Option<&PlotInfo> {
    let id = map.plot_id_at(world_to_map(x, z));
    map.plots.plots.iter().find(|p| p.number == id)
}

fn sample_field(fields: &FieldMap, x: i32, z: i32) -> Option<(CropKind, Cover, bool)> {
    let cell = fields.cell(x, z)?;
    Some((cell.crop, cell.cover, cell.fertilized))
}

/// "3 days", "1 day", "14 h".
pub fn format_days(days: f32) -> String {
    if days >= 1.0 {
        let n = days.ceil() as u32;
        if n == 1 {
            "1 day".into()
        } else {
            format!("{n} days")
        }
    } else {
        format!("{} h", (days * 24.0).ceil().max(1.0) as u32)
    }
}

/// HUD card for one sown / growing column with a calendar sowing.
pub fn status_card(status: &CropStatus, fertilized: bool) -> FieldHud {
    let st = status.state;
    let ripe = st.ripe && !st.withered;
    let stage = if ripe {
        "Ready to harvest".to_string()
    } else if status.sown_only {
        "Sown".to_string()
    } else {
        format!(
            "{} of {} · {:.0}%",
            st.hud_stage(status.stages),
            status.stages,
            (st.progress * 100.0).floor()
        )
    };
    let eta = if st.withered {
        "Withered".to_string()
    } else if ripe {
        // The stage row already says it.
        String::new()
    } else {
        let mut t = format!("Ready in {}", format_days(st.days_to_ripe));
        if st.dormant {
            t.push_str(" (dormant)");
        }
        t
    };
    FieldHud {
        crop: crop_name(map_crop(status.crop)).into(),
        stage,
        fertilized,
        eta,
        yield_text: format!("{:.0}%", (st.yield_factor * 100.0).round()),
        ready: ripe,
    }
}

/// First field column along the look ray, else the column under the feet.
pub fn look_or_stand(
    fields: &FieldMap,
    map: &MapData,
    eye: [f32; 3],
    forward: [f32; 3],
    feet: [f32; 3],
) -> Option<FieldHud> {
    let mut hit = None;
    // While harvesting, the nearest columns ahead are already cut. Keep
    // reading the ripe crop beyond them.
    let mut cut = false;
    for step in 1..=48 {
        let t = step as f32 * 8.0;
        let x = eye[0] + forward[0] * t;
        let z = eye[2] + forward[2] * t;
        if let Some(cell) = sample_field(fields, x.floor() as i32, z.floor() as i32) {
            if matches!(cell.1, Cover::Harvested | Cover::Collected) {
                cut = true;
                hit.get_or_insert((x, z, cell));
                continue;
            }
            let ripe = cut
                && fields
                    .crop_status(x.floor() as i32, z.floor() as i32)
                    .is_some_and(|s| s.state.ripe && !s.state.withered);
            if !cut || ripe {
                hit = Some((x, z, cell));
            }
            break;
        }
    }
    let (x, z, cell) = hit.or_else(|| {
        sample_field(fields, feet[0].floor() as i32, feet[2].floor() as i32)
            .map(|cell| (feet[0], feet[2], cell))
    })?;
    if let Some(status) = fields.crop_status(x.floor() as i32, z.floor() as i32) {
        return Some(status_card(&status, cell.2));
    }
    // No calendar sowing here (worked ground, or outside a numbered plot).
    let plot = plot_at(map, x, z);
    let crop = plot.map(|p| p.crop).unwrap_or_else(|| map_crop(cell.0));
    let generated = plot.map(|p| p.stage).unwrap_or(GrowthStage::Growing);
    let (stage, eta) = match cell.1 {
        Cover::Harvested | Cover::Collected => ("Harvested".to_string(), "—".to_string()),
        Cover::Ploughed => ("Ploughed".to_string(), "—".to_string()),
        Cover::Harrowed => ("Cultivated".to_string(), "—".to_string()),
        Cover::Mud => ("Mud".to_string(), "—".to_string()),
        Cover::Sown => ("Sown".to_string(), "—".to_string()),
        Cover::Growing => {
            let m = stage_count(crop);
            let n = stage_index(crop, generated);
            if n >= m {
                ("Ready to harvest".to_string(), String::new())
            } else {
                (format!("{n} of {m}"), "—".to_string())
            }
        }
    };
    Some(FieldHud {
        crop: crop_name(crop).into(),
        ready: stage == "Ready to harvest",
        stage,
        fertilized: cell.2,
        eta,
        yield_text: "—".into(),
    })
}

/// Marks for gear the current farm already has: tractor and the three implements.
pub fn compass_marks(
    yaw: f32,
    from: [f32; 3],
    tractor: [f32; 3],
    implements: &[[f32; 3]],
) -> Vec<CompassMark> {
    let mut marks = Vec::new();
    let mut push = |label: &'static str, at: [f32; 3]| {
        let dx = at[0] - from[0];
        let dz = at[2] - from[2];
        if dx * dx + dz * dz < 40.0 * 40.0 {
            return;
        }
        let world = dx.atan2(dz);
        let mut rel = world - yaw;
        while rel > std::f32::consts::PI {
            rel -= std::f32::consts::TAU;
        }
        while rel < -std::f32::consts::PI {
            rel += std::f32::consts::TAU;
        }
        if rel.abs() <= 1.2 {
            marks.push(CompassMark {
                label,
                bearing: rel,
            });
        }
    };
    push("T", tractor);
    const LABELS: [&str; 6] = ["P", "D", "S", "M", "C", "L"];
    for (i, at) in implements.iter().enumerate() {
        if let Some(label) = LABELS.get(i) {
            push(label, *at);
        }
    }
    marks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_crop_has_its_own_stage_count() {
        assert_eq!(stage_count(MapCrop::HayGrass), 3);
        assert_eq!(stage_count(MapCrop::Wheat), 4);
        assert_eq!(stage_count(MapCrop::Sugarcane), 6);
        assert_eq!(stage_index(MapCrop::Wheat, GrowthStage::Seedling), 1);
        assert_eq!(stage_index(MapCrop::Wheat, GrowthStage::Ripe), 4);
        assert_eq!(stage_index(MapCrop::Sugarcane, GrowthStage::Ripe), 6);
        assert_eq!(stage_index(MapCrop::HayGrass, GrowthStage::Ripe), 3);
    }

    #[test]
    fn calendar_card_reads_days_and_yield() {
        let mut clock = voxel_time::GameClock::default();
        clock.set_date(2026, 4, 1).unwrap();
        let mut f = FieldMap::from_builtin();
        for z in 0..16 {
            for x in 0..16 {
                f.register_column(x, z, CropKind::Potato, Cover::Harrowed);
            }
        }
        f.set_clock(&clock);
        f.set_seed_crop(Some(CropKind::Potato));
        assert!(f.apply_tool(3, 3, voxel_field::AttachmentKind::Seeder, 0.0));
        let card = status_card(&f.crop_status(3, 3).unwrap(), false);
        assert_eq!(card.crop, "Potatoes");
        assert_eq!(card.stage, "Sown");
        assert_eq!(card.eta, "Ready in 12 days");
        assert_eq!(card.yield_text, "100%");
        clock.add_months(2);
        f.set_clock(&clock);
        let card = status_card(&f.crop_status(3, 3).unwrap(), true);
        assert_eq!(card.stage, "3 of 4 · 50%");
        assert_eq!(card.eta, "Ready in 6 days");
        clock.add_days(6);
        f.set_clock(&clock);
        let card = status_card(&f.crop_status(3, 3).unwrap(), true);
        assert!(card.ready);
        assert_eq!(card.stage, "Ready to harvest");
        assert_eq!(card.eta, "");
        assert_eq!(format_days(0.25), "6 h");
        assert_eq!(format_days(1.0), "1 day");
    }
}
