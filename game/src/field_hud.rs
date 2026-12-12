//! Field readout for the play HUD.
//!
//! Looks along the camera, then at the column under the player. Stage counts
//! differ by crop so the HUD can say "n of m".

use voxel_field::{Cover, CropKind, FieldMap};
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

/// Seconds of growth left for one remaining stage. Fertilizer shortens it.
const STAGE_SECS: f32 = 90.0;
const FERTILIZED_STAGE_SECS: f32 = 55.0;

#[derive(Debug, Clone, PartialEq)]
pub struct FieldHud {
    pub crop: String,
    pub stage: String,
    pub fertilized: bool,
    pub eta: String,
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

/// First field column along the look ray, else the column under the feet.
pub fn look_or_stand(
    fields: &FieldMap,
    map: &MapData,
    eye: [f32; 3],
    forward: [f32; 3],
    feet: [f32; 3],
    play_secs: f32,
) -> Option<FieldHud> {
    let mut hit = None;
    for step in 1..=48 {
        let t = step as f32 * 8.0;
        let x = eye[0] + forward[0] * t;
        let z = eye[2] + forward[2] * t;
        if let Some(cell) = sample_field(fields, x.floor() as i32, z.floor() as i32) {
            hit = Some((x, z, cell));
            break;
        }
    }
    let (x, z, cell) = hit.or_else(|| {
        sample_field(fields, feet[0].floor() as i32, feet[2].floor() as i32)
            .map(|cell| (feet[0], feet[2], cell))
    })?;
    let plot = plot_at(map, x, z);
    let crop = plot.map(|p| p.crop).unwrap_or_else(|| map_crop(cell.0));
    let generated = plot.map(|p| p.stage).unwrap_or(GrowthStage::Growing);
    let (n, m, grown) = match cell.1 {
        Cover::Harvested | Cover::Collected | Cover::Ploughed | Cover::Harrowed | Cover::Mud => {
            (0, stage_count(crop), false)
        }
        Cover::Sown => (1, stage_count(crop), false),
        Cover::Growing => {
            let m = stage_count(crop);
            let n = stage_index(crop, generated);
            (n, m, n >= m)
        }
    };
    let stage = if n == 0 {
        "Harvested".into()
    } else {
        format!("{n} of {m}")
    };
    let eta = if grown || n == 0 {
        if grown { "Grown".into() } else { "—".into() }
    } else {
        let left = (m - n) as f32;
        let per = if cell.2 {
            FERTILIZED_STAGE_SECS
        } else {
            STAGE_SECS
        };
        // Estimate counts down within the current stage, then holds at the
        // next stage's full wait. Crop meshes stay at the generated stage.
        let into = play_secs % per;
        let secs = (left * per - into).max(0.0);
        if secs < 60.0 {
            format!("{:.0} s", secs.ceil())
        } else {
            format!("{:.0} min", (secs / 60.0).ceil())
        }
    };
    Some(FieldHud {
        crop: crop_name(crop).into(),
        stage,
        fertilized: cell.2,
        eta,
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
}
