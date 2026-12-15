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
    /// Crops the seed drill can sow, in the order G cycles them.
    pub const SEEDS: [CropKind; 6] = [
        Self::Wheat,
        Self::Carrot,
        Self::Potato,
        Self::Hay,
        Self::Sugarcane,
        Self::Sunflower,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Wheat => "Wheat",
            Self::Carrot => "Carrots",
            Self::Potato => "Potatoes",
            Self::Hay => "Grass (hay)",
            Self::Sugarcane => "Sugarcane",
            Self::Sunflower => "Sunflowers",
            Self::Other => "Other",
        }
    }

    /// Stable id used by `assets/crops.toml` and saves.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Wheat => "wheat",
            Self::Carrot => "carrot",
            Self::Potato => "potato",
            Self::Hay => "hay",
            Self::Sugarcane => "sugarcane",
            Self::Sunflower => "sunflower",
            Self::Other => "other",
        }
    }

    /// The map generator's crop for this kind (its growth-stage looks).
    pub const fn map_crop(self) -> voxel_walkable_map::CropKind {
        use voxel_walkable_map::CropKind as M;
        match self {
            Self::Wheat | Self::Other => M::Wheat,
            Self::Carrot => M::Carrot,
            Self::Potato => M::Potato,
            Self::Hay => M::HayGrass,
            Self::Sugarcane => M::Sugarcane,
            Self::Sunflower => M::Sunflower,
        }
    }

    /// Field crop for a map generator crop.
    pub const fn from_map_crop(crop: voxel_walkable_map::CropKind) -> Self {
        use voxel_walkable_map::CropKind as M;
        match crop {
            M::Wheat => Self::Wheat,
            M::Carrot => Self::Carrot,
            M::Potato => Self::Potato,
            M::HayGrass => Self::Hay,
            M::Sugarcane => Self::Sugarcane,
            M::Sunflower => Self::Sunflower,
        }
    }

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
    pub soil_sown: BlockId,
    pub seed_row: BlockId,
    pub soil_fertilized: BlockId,
    pub fertilizer_granule: BlockId,
    /// Stem / head ids per crop, resolved once so stamps do not re-lookup the table.
    residue: [(BlockId, BlockId); 8],
    /// Growth-stage block ids (the map generator's crop looks).
    pub stage_blocks: voxel_walkable_map::CropBlocks,
}

impl CropPalette {
    pub fn from_table(table: &BlockTable) -> Self {
        let id = |name: &str| table.by_name(name).map(|b| b.id).unwrap_or(0);
        let mut crops = Vec::new();
        // Every growth-stage block of each crop (assets/blocks.toml 33–42),
        // so a carrot plot at the leaf stage still reads as carrots.
        for (name, kind) in [
            ("crop_wheat_young", CropKind::Wheat),
            ("crop_wheat_ripe", CropKind::Wheat),
            ("crop_gold", CropKind::Wheat),
            ("crop_carrot_leaf", CropKind::Carrot),
            ("crop_carrot", CropKind::Carrot),
            ("crop_potato_leaf", CropKind::Potato),
            ("crop_potato", CropKind::Potato),
            ("crop_hay", CropKind::Hay),
            ("crop_hay_ripe", CropKind::Hay),
            ("crop_cane", CropKind::Sugarcane),
            ("crop_cane_ripe", CropKind::Sugarcane),
            ("crop_cane_leaf", CropKind::Sugarcane),
            ("crop_cane_joint", CropKind::Sugarcane),
            ("crop_sunflower_stem", CropKind::Sunflower),
            ("crop_sunflower_head", CropKind::Sunflower),
            ("crop_sunflower_center", CropKind::Sunflower),
        ] {
            let bid = id(name);
            if bid != 0 {
                crops.push((bid, kind));
            }
        }
        let soil_tilled = id("soil_tilled");
        let mut field_surfaces = vec![soil_tilled];
        for name in [
            "soil_ploughed",
            "soil_harrowed",
            "soil_mud",
            "field_soil",
            "soil_sown",
            "soil_seed_row",
            "soil_fertilized",
            "fertilizer_granule",
        ] {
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
        // Stubs use the crop's own blocks; older palettes fall back to the
        // stand-ins used before those blocks existed.
        residue[CropKind::Carrot as usize] = (
            named("crop_carrot_leaf", named("crop_wheat_young", wheat_stem)),
            named("crop_carrot", named("pumpkin_orange", 23)),
        );
        residue[CropKind::Potato as usize] = (
            named("crop_potato_leaf", named("vine_green", 24)),
            named("crop_potato", named("scrub", 3)),
        );
        residue[CropKind::Hay as usize] = (
            named("crop_hay_ripe", named("scrub", 3)),
            named("crop_hay", named("grass_top", 2)),
        );
        residue[CropKind::Sugarcane as usize] = (
            named("crop_cane_ripe", wheat_stem),
            named("crop_cane", named("crop_wheat_young", 12)),
        );
        residue[CropKind::Sunflower as usize] = (
            named("crop_sunflower_stem", wheat_stem),
            named("crop_sunflower_head", wheat_head),
        );
        Self {
            crops,
            field_surfaces,
            soil_ploughed: id("soil_ploughed"),
            soil_harrowed: id("soil_harrowed"),
            soil_mud: id("soil_mud"),
            dirt: id("dirt"),
            soil_tilled,
            soil_sown: named("soil_sown", id("soil_harrowed")),
            seed_row: named("soil_seed_row", id("soil_ploughed")),
            soil_fertilized: named("soil_fertilized", id("soil_mud")),
            fertilizer_granule: named("fertilizer_granule", id("sand")),
            residue,
            stage_blocks: voxel_walkable_map::CropBlocks::from_table(table),
        }
    }

    /// Id → scan class table (crop kind, field soil, or neither).
    pub(crate) fn lookup(&self) -> ScanLookup {
        let mut class = [0u8; 256];
        for &(id, kind) in &self.crops {
            if let Some(c) = class.get_mut(id as usize) {
                *c = kind as u8;
            }
        }
        for &id in &self.field_surfaces {
            if id != 0
                && let Some(c) = class.get_mut(id as usize)
            {
                *c = SCAN_SOIL;
            }
        }
        ScanLookup { class }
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

/// Scan class for field soil (crop kinds use 1..=7).
pub(crate) const SCAN_SOIL: u8 = 0x80;

/// Flat id → class table for the load-time scan.
pub(crate) struct ScanLookup {
    class: [u8; 256],
}

impl ScanLookup {
    #[inline]
    pub(crate) fn class(&self, id: BlockId) -> u8 {
        self.class.get(id as usize).copied().unwrap_or(0)
    }
}
