//! Open world: the designed farm sits in the middle of a seeded world
//! [`WORLD_SCALE`] times its size on each axis.
//!
//! The designed farm (`MAP_BOUNDS_*`) is generated once per save and cached
//! on disk as before. Everything outside it (the *frontier*) is laid out by
//! [`crate::FrontierLayout`] from the save's seed and built live in chunks
//! around the player ([`crate::build_frontier_chunk`]), so every machine with
//! the same seed and generator version sees the same world. There are no
//! walls at the farm's edge; the world limits are [`WORLD_BOUNDS_MIN`] /
//! [`WORLD_BOUNDS_MAX`].

use crate::{MAP_BOUNDS_MAX, MAP_BOUNDS_MIN, MAP_SIZE_X, MAP_SIZE_Z};

/// World size as a multiple of the designed farm, per axis.
pub const WORLD_SCALE: i32 = 10;
/// World extent in cubes (≈ 3.04 × 2.03 km).
pub const WORLD_SIZE_X: i32 = MAP_SIZE_X * WORLD_SCALE;
pub const WORLD_SIZE_Z: i32 = MAP_SIZE_Z * WORLD_SCALE;
/// Inclusive-min / exclusive-max world limits (cubes).
pub const WORLD_BOUNDS_MIN: [i32; 3] = [-WORLD_SIZE_X / 2, MAP_BOUNDS_MIN[1], -WORLD_SIZE_Z / 2];
pub const WORLD_BOUNDS_MAX: [i32; 3] = [WORLD_SIZE_X / 2, MAP_BOUNDS_MAX[1], WORLD_SIZE_Z / 2];

/// True inside the designed farm (generated up front and cached).
pub fn in_core(x: i32, z: i32) -> bool {
    (MAP_BOUNDS_MIN[0]..MAP_BOUNDS_MAX[0]).contains(&x)
        && (MAP_BOUNDS_MIN[2]..MAP_BOUNDS_MAX[2]).contains(&z)
}

/// True inside the world limits.
pub fn in_world(x: i32, z: i32) -> bool {
    (WORLD_BOUNDS_MIN[0]..WORLD_BOUNDS_MAX[0]).contains(&x)
        && (WORLD_BOUNDS_MIN[2]..WORLD_BOUNDS_MAX[2]).contains(&z)
}

/// A fresh random seed for a new save (time, process and address entropy
/// through SplitMix64; never 0 so "no seed" stays distinguishable).
pub fn new_world_seed() -> u64 {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x5EED);
    let local = 0u8;
    let addr = &local as *const u8 as usize as u64;
    let mut z = t ^ u64::from(std::process::id()).rotate_left(32) ^ addr.rotate_left(17);
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    z.max(1)
}

/// Kinds of places shown with an icon on the map and the minimap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PoiKind {
    /// The player's farmhouse and barn.
    Home,
    /// Petrol (gas) station: refuel vehicles.
    PetrolStation,
    /// Seeds and fertilizer shop.
    SeedShop,
    /// Tractor (vehicle) dealer.
    TractorShop,
    /// Implements / attachments dealer.
    AttachmentShop,
    /// Mechanic garage (vehicle repairs and storage).
    Garage,
    /// Grain silo: sell wheat and other grain.
    GrainDepot,
    /// Crop intake: sell grass, hay and root crops.
    CropDepot,
    /// Frontier village (houses, barn, shed, fence and gate).
    Village,
    /// Farm windpump on the open world.
    Windpump,
    /// Grain silo of the open world.
    FrontierSilo,
    /// Water tower of the open world.
    WaterTower,
    /// Stamped frontier landmark (large windmill).
    Landmark,
    /// Stamped frontier hamlet (brewery and cottages).
    Hamlet,
}

impl PoiKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Home => "Home farm",
            Self::PetrolStation => "Petrol station",
            Self::SeedShop => "Seeds & fertilizer",
            Self::TractorShop => "Tractor dealer",
            Self::AttachmentShop => "Implement dealer",
            Self::Garage => "Garage",
            Self::GrainDepot => "Grain silo",
            Self::CropDepot => "Crop intake",
            Self::Village => "Village",
            Self::Windpump => "Windpump",
            Self::FrontierSilo => "Grain silo",
            Self::WaterTower => "Water tower",
            Self::Landmark => "Landmark",
            Self::Hamlet => "Hamlet",
        }
    }

    pub const ALL: [PoiKind; 14] = [
        Self::Home,
        Self::PetrolStation,
        Self::SeedShop,
        Self::TractorShop,
        Self::AttachmentShop,
        Self::Garage,
        Self::GrainDepot,
        Self::CropDepot,
        Self::Village,
        Self::Windpump,
        Self::FrontierSilo,
        Self::WaterTower,
        Self::Landmark,
        Self::Hamlet,
    ];
}

/// One place on the map.
#[derive(Debug, Clone, PartialEq)]
pub struct Poi {
    pub kind: PoiKind,
    /// World position (cubes, `x`, `z`).
    pub pos: [f32; 2],
    /// Display name ("Petrol station 3", "Seeds & fertilizer").
    pub name: String,
}

/// Places on the designed farm (fixed layout).
pub fn core_pois() -> Vec<Poi> {
    crate::generate::core_poi_sites()
        .into_iter()
        .map(|(kind, x, z)| Poi {
            kind,
            pos: [x, z],
            name: kind.label().to_string(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn world_contains_the_farm_in_the_middle() {
        assert_eq!(WORLD_BOUNDS_MAX[0] - WORLD_BOUNDS_MIN[0], WORLD_SIZE_X);
        assert!(in_core(0, 0) && in_world(0, 0));
        assert!(!in_core(MAP_BOUNDS_MAX[0], 0));
        assert!(in_world(MAP_BOUNDS_MAX[0] * 5, 0));
        assert_ne!(new_world_seed(), 0);
    }
}
