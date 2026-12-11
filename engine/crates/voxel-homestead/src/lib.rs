//! Stock map fixture for [`STOCK_MAP_ID`] (`homestead_01`, WP-C02).
//!
//! Authors a Stage 1 **SE + N campus window** inside the locked **1280×1280 m**
//! envelope. Full-map density, shipping foliage, and plot-purchase polygons are
//! out of scope (WP-C04 / Stage 2+).
//!
//! # Example
//!
//! ```
//! use voxel_homestead::{HomesteadMap, STOCK_MAP_ID, load_stock_map};
//! use voxel_bricks::AIR;
//!
//! let HomesteadMap { world, meta } = load_stock_map(STOCK_MAP_ID).unwrap();
//! assert_eq!(meta.stock_map_id, STOCK_MAP_ID);
//! assert_eq!(world.get(meta.landmarks.spawn_air), AIR);
//! assert!(world.is_solid_at(meta.landmarks.spawn_solid_under));
//! ```

#![forbid(unsafe_code)]

mod generate;

pub use generate::{
    HomesteadMap, HomesteadMeta, Landmarks, ResidencyWindow, SpawnPose, build_homestead_01,
};

/// Locked stock map id ([WORLD_AND_SAVES](../../../docs/architecture/WORLD_AND_SAVES.md)).
pub const STOCK_MAP_ID: &str = "homestead_01";

/// Stock fixture content version (independent of `blocks.toml` `content_version`).
pub const STOCK_CONTENT_VERSION: u32 = 1;

/// Half-extent of the playable horizontal envelope on X and Z (**metres**).
/// Full span is **1280 m** (D14).
pub const ENVELOPE_HALF_METERS: f32 = 640.0;

/// Why [`load_stock_map`] rejected an id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StockMapError {
    /// No fixture is registered for this id.
    UnknownStockMap { id: String },
}

impl std::fmt::Display for StockMapError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownStockMap { id } => write!(f, "unknown stock map id `{id}`"),
        }
    }
}

impl std::error::Error for StockMapError {}

/// Loads a stock map by id. Stage 1 only registers [`STOCK_MAP_ID`].
pub fn load_stock_map(id: &str) -> Result<HomesteadMap, StockMapError> {
    if id == STOCK_MAP_ID {
        Ok(build_homestead_01())
    } else {
        Err(StockMapError::UnknownStockMap { id: id.to_owned() })
    }
}
