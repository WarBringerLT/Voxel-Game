//! Field crops as real types the rest of the game can hook later.
//!
//! Each [`CropKind`] has four growing stages. New-world generation assigns
//! every field plot a crop and a stage from the world seed.

/// Sellable / cuttable field crop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CropKind {
    Carrot,
    Wheat,
    Potato,
    /// Grass grown for hay.
    HayGrass,
    Sugarcane,
    Sunflower,
}

impl CropKind {
    pub const ALL: [Self; 6] = [
        Self::Carrot,
        Self::Wheat,
        Self::Potato,
        Self::HayGrass,
        Self::Sugarcane,
        Self::Sunflower,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Carrot => "carrot",
            Self::Wheat => "wheat",
            Self::Potato => "potato",
            Self::HayGrass => "hay_grass",
            Self::Sugarcane => "sugarcane",
            Self::Sunflower => "sunflower",
        }
    }

    pub fn from_index(i: u32) -> Self {
        Self::ALL[(i as usize) % Self::ALL.len()]
    }
}

/// Growth stage stamped into the field voxels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GrowthStage {
    Seedling,
    Growing,
    Mature,
    Ripe,
}

impl GrowthStage {
    pub const ALL: [Self; 4] = [Self::Seedling, Self::Growing, Self::Mature, Self::Ripe];

    pub fn name(self) -> &'static str {
        match self {
            Self::Seedling => "seedling",
            Self::Growing => "growing",
            Self::Mature => "mature",
            Self::Ripe => "ripe",
        }
    }

    pub fn from_index(i: u32) -> Self {
        Self::ALL[(i as usize) % Self::ALL.len()]
    }

    /// 0 = seedling … 3 = ripe.
    pub fn index(self) -> u32 {
        match self {
            Self::Seedling => 0,
            Self::Growing => 1,
            Self::Mature => 2,
            Self::Ripe => 3,
        }
    }
}

/// One plot's crop assignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlotCrop {
    pub plot_id: u32,
    pub crop: CropKind,
    pub stage: GrowthStage,
}

/// Deterministic crop + stage for a plot on a new world.
pub fn assign_plot(plot_id: u32, seed: u64) -> PlotCrop {
    let crop_roll = mix(plot_id, seed, 0xC20F_51A1);
    let stage_roll = mix(plot_id, seed, 0x51A6_E001);
    PlotCrop {
        plot_id,
        crop: CropKind::from_index(crop_roll),
        stage: GrowthStage::from_index(stage_roll),
    }
}

fn mix(plot_id: u32, seed: u64, salt: u32) -> u32 {
    let mut h = (seed as u32).wrapping_mul(0x9E37_79B9) ^ plot_id.wrapping_mul(0x85EB_CA6B) ^ salt;
    h ^= (seed >> 32) as u32;
    h = (h ^ (h >> 16)).wrapping_mul(0x7FEB_352D);
    h = (h ^ (h >> 15)).wrapping_mul(0x846C_A68B);
    h ^ (h >> 16)
}

/// Voxel look of one crop column (walk-through flora above the soil).
#[derive(Debug, Clone, Copy)]
pub struct CropLook {
    pub stem: u16,
    pub stem_h: i32,
    pub head: u16,
    pub head_h: i32,
    /// Hollow the stem under the head on tall ripe crops (march cost).
    pub hollow: bool,
}

/// Block ids the crop looks resolve against.
#[derive(Debug, Clone, Copy)]
pub struct CropBlocks {
    pub wheat_young: u16,
    pub wheat_ripe: u16,
    pub wheat_stem: u16,
    pub carrot_leaf: u16,
    pub carrot: u16,
    pub potato_leaf: u16,
    pub potato: u16,
    pub hay: u16,
    pub hay_ripe: u16,
    pub cane: u16,
    pub cane_ripe: u16,
    pub sunflower_stem: u16,
    pub sunflower_head: u16,
    pub vine: u16,
}

impl CropLook {
    /// Stage look. Heights are inch cubes; ripe wheat stays ~0.8 m.
    pub fn for_stage(kind: CropKind, stage: GrowthStage, b: CropBlocks, wobble: f32) -> Self {
        let s = stage.index();
        let w = (wobble * 3.0) as i32;
        match kind {
            CropKind::Wheat => {
                let stem_h = [4, 12, 22, 28][s as usize] + w;
                let head_h = [1, 2, 4, 6][s as usize];
                Self {
                    stem: if s < 2 { b.wheat_young } else { b.wheat_stem },
                    stem_h,
                    head: if s >= 3 { b.wheat_ripe } else { b.wheat_young },
                    head_h,
                    hollow: s >= 2,
                }
            }
            CropKind::Carrot => {
                let leaf_h = [2, 5, 8, 10][s as usize] + w.min(2);
                Self {
                    stem: b.carrot_leaf,
                    stem_h: leaf_h,
                    head: if s >= 2 { b.carrot } else { b.carrot_leaf },
                    head_h: if s == 0 { 1 } else { 2 },
                    hollow: false,
                }
            }
            CropKind::Potato => {
                let leaf_h = [2, 6, 9, 11][s as usize] + w.min(2);
                Self {
                    stem: b.potato_leaf,
                    stem_h: leaf_h,
                    head: if s >= 3 { b.potato } else { b.potato_leaf },
                    head_h: if s >= 2 { 2 } else { 1 },
                    hollow: false,
                }
            }
            CropKind::HayGrass => {
                let h = [3, 8, 14, 18][s as usize] + w;
                Self {
                    stem: if s >= 3 { b.hay_ripe } else { b.hay },
                    stem_h: h,
                    head: if s >= 2 { b.hay_ripe } else { b.hay },
                    head_h: 2,
                    hollow: s >= 3,
                }
            }
            CropKind::Sugarcane => {
                let h = [6, 16, 28, 40][s as usize] + w;
                Self {
                    stem: if s >= 3 { b.cane_ripe } else { b.cane },
                    stem_h: h,
                    head: if s >= 2 { b.cane_ripe } else { b.cane },
                    head_h: 3,
                    hollow: s >= 2,
                }
            }
            CropKind::Sunflower => {
                let h = [5, 14, 24, 32][s as usize] + w;
                Self {
                    stem: b.sunflower_stem,
                    stem_h: h,
                    head: if s >= 2 {
                        b.sunflower_head
                    } else {
                        b.sunflower_stem
                    },
                    head_h: if s >= 3 { 5 } else { 2 },
                    hollow: s >= 2,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assignment_is_deterministic_and_covers_kinds() {
        let a = assign_plot(7, 0);
        let b = assign_plot(7, 0);
        assert_eq!(a, b);
        let mut kinds = [false; 6];
        let mut stages = [false; 4];
        for id in 0..64 {
            let p = assign_plot(id, 1);
            kinds[CropKind::ALL.iter().position(|&k| k == p.crop).unwrap()] = true;
            stages[p.stage.index() as usize] = true;
        }
        assert!(kinds.iter().all(|&k| k), "seed 1 should roll every crop");
        assert!(stages.iter().all(|&k| k), "seed 1 should roll every stage");
    }
}
