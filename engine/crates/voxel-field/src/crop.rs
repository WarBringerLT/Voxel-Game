//! Crop kinds and cheap harvest-residue recipes.

use voxel_blocks::{BlockId, BlockTable};

/// Crop assigned to a field column. Later map loaders can register extra ids
/// on [`CropPalette`] without changing this enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum CropKind {
    Wheat = 1,
    Carrot = 2,
    Potato = 3,
    Hay = 4,
    Sugarcane = 5,
    Sunflower = 6,
    Other = 7,
}

impl CropKind {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            1 => Some(Self::Wheat),
            2 => Some(Self::Carrot),
            3 => Some(Self::Potato),
            4 => Some(Self::Hay),
            5 => Some(Self::Sugarcane),
            6 => Some(Self::Sunflower),
            7 => Some(Self::Other),
            _ => None,
        }
    }

    /// Residue left after harvest: sparse stubs, not a full crop carpet.
    pub const fn residue(self) -> ResidueRecipe {
        match self {
            Self::Wheat => ResidueRecipe {
                stem: 20,
                head: 13,
                stub_h_min: 2,
                stub_h_span: 3,
                density: 0.42,
                head_chance: 0.08,
            },
            Self::Carrot => ResidueRecipe {
                stem: 12,
                head: 23,
                stub_h_min: 1,
                stub_h_span: 2,
                density: 0.28,
                head_chance: 0.18,
            },
            Self::Potato => ResidueRecipe {
                stem: 24,
                head: 3,
                stub_h_min: 1,
                stub_h_span: 2,
                density: 0.22,
                head_chance: 0.06,
            },
            Self::Hay => ResidueRecipe {
                stem: 3,
                head: 2,
                stub_h_min: 2,
                stub_h_span: 3,
                density: 0.50,
                head_chance: 0.12,
            },
            Self::Sugarcane => ResidueRecipe {
                stem: 20,
                head: 12,
                stub_h_min: 3,
                stub_h_span: 4,
                density: 0.36,
                head_chance: 0.05,
            },
            Self::Sunflower => ResidueRecipe {
                stem: 20,
                head: 13,
                stub_h_min: 3,
                stub_h_span: 3,
                density: 0.30,
                head_chance: 0.22,
            },
            Self::Other => ResidueRecipe {
                stem: 20,
                head: 13,
                stub_h_min: 2,
                stub_h_span: 2,
                density: 0.32,
                head_chance: 0.08,
            },
        }
    }
}

/// How harvest stubs are stamped. Heights stay short so large fields stay cheap.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResidueRecipe {
    /// Walk-through stem / haulm block.
    pub stem: BlockId,
    /// Occasional leftover head / top.
    pub head: BlockId,
    pub stub_h_min: i32,
    pub stub_h_span: i32,
    /// Fraction of harvested columns that keep a stub.
    pub density: f32,
    pub head_chance: f32,
}

/// Block ids used to recognise crops and field surfaces.
#[derive(Debug, Clone)]
pub struct CropPalette {
    pub crops: Vec<(BlockId, CropKind)>,
    pub field_surfaces: Vec<BlockId>,
    pub soil_ploughed: BlockId,
    pub soil_harrowed: BlockId,
    pub soil_mud: BlockId,
    pub dirt: BlockId,
    pub soil_tilled: BlockId,
    /// Stem / head ids per crop, resolved once so stamps do not re-lookup the table.
    residue: [(BlockId, BlockId); 8],
}

impl CropPalette {
    pub fn from_table(table: &BlockTable) -> Self {
        let id = |name: &str| table.by_name(name).map(|b| b.id).unwrap_or(0);
        let mut crops = Vec::new();
        for (name, kind) in [
            ("crop_wheat_young", CropKind::Wheat),
            ("crop_wheat_ripe", CropKind::Wheat),
            ("crop_gold", CropKind::Wheat),
            ("crop_carrot", CropKind::Carrot),
            ("crop_potato", CropKind::Potato),
            ("crop_hay", CropKind::Hay),
            ("crop_sugarcane", CropKind::Sugarcane),
            ("crop_sunflower", CropKind::Sunflower),
        ] {
            let bid = id(name);
            if bid != 0 {
                crops.push((bid, kind));
            }
        }
        let soil_tilled = id("soil_tilled");
        let mut field_surfaces = vec![soil_tilled];
        for name in ["soil_ploughed", "soil_harrowed", "soil_mud", "field_soil"] {
            let bid = id(name);
            if bid != 0 {
                field_surfaces.push(bid);
            }
        }
        let named = |name: &str, fallback: BlockId| {
            let bid = id(name);
            if bid == 0 { fallback } else { bid }
        };
        let wheat_stem = named("crop_gold", 20);
        let wheat_head = named("crop_wheat_ripe", 13);
        let mut residue = [(wheat_stem, wheat_head); 8];
        residue[CropKind::Carrot as usize] = (
            named("crop_wheat_young", wheat_stem),
            named("pumpkin_orange", 23),
        );
        residue[CropKind::Potato as usize] = (named("vine_green", 24), named("scrub", 3));
        residue[CropKind::Hay as usize] = (named("scrub", 3), named("grass_top", 2));
        residue[CropKind::Sugarcane as usize] = (wheat_stem, named("crop_wheat_young", 12));
        residue[CropKind::Sunflower as usize] = (wheat_stem, wheat_head);
        Self {
            crops,
            field_surfaces,
            soil_ploughed: id("soil_ploughed"),
            soil_harrowed: id("soil_harrowed"),
            soil_mud: id("soil_mud"),
            dirt: id("dirt"),
            soil_tilled,
            residue,
        }
    }

    pub fn crop_kind(&self, id: BlockId) -> Option<CropKind> {
        self.crops.iter().find(|(b, _)| *b == id).map(|(_, k)| *k)
    }

    pub fn is_crop(&self, id: BlockId) -> bool {
        self.crop_kind(id).is_some()
    }

    pub fn is_field_surface(&self, id: BlockId) -> bool {
        self.field_surfaces.contains(&id)
    }

    /// Stem / head ids for harvest residue. Falls back to wheat ids when a
    /// later crop block is missing so the overlay still stamps cheap stubs.
    pub fn residue_ids(&self, kind: CropKind) -> (BlockId, BlockId) {
        self.residue
            .get(kind as usize)
            .copied()
            .unwrap_or(self.residue[CropKind::Wheat as usize])
    }
}
