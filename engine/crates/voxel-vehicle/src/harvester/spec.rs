//! Combine and header spec tables.
//!
//! ## Adding a header
//!
//! Add a row to [`HEADERS`]: the model is built from its width and
//! [`HeaderStyle`], so no other code changes.

use voxel_bricks::VOXEL_SIZE_M;
use voxel_field::CropKind;

/// One combine model.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CombineSpec {
    pub id: &'static str,
    pub name: &'static str,
    /// Engine power; a header needing more cannot be attached.
    pub engine_kw: f32,
    pub tank_l: f32,
}

/// The farm's starter combine.
pub static STARTER_COMBINE: CombineSpec = CombineSpec {
    id: "starter",
    name: "Harvester",
    engine_kw: 150.0,
    tank_l: 5000.0,
};

/// Which header model is built.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeaderStyle {
    /// Cutter bar, spinning pickup reel and side dividers.
    Grain,
    /// Long snouts with catch pans between them.
    Sunflower,
}

/// One header.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeaderSpec {
    /// Stable id for saves, shop and inventory.
    pub id: &'static str,
    pub name: &'static str,
    pub width_m: f32,
    pub required_kw: f32,
    pub crops: &'static [CropKind],
    pub price_pence: i64,
    pub style: HeaderStyle,
}

impl HeaderSpec {
    /// Half the cutting width in cubes.
    pub fn half_width(&self) -> i32 {
        (self.width_m / VOXEL_SIZE_M * 0.5).round() as i32
    }

    /// Foremost point of the model along the vehicle's z.
    pub(super) fn front_z(&self) -> f32 {
        match self.style {
            HeaderStyle::Grain => 208.0,
            HeaderStyle::Sunflower => 224.0,
        }
    }
}

const GRAIN: &[CropKind] = &[CropKind::Wheat];
const SUNFLOWER: &[CropKind] = &[CropKind::Sunflower];

const fn row(
    id: &'static str,
    name: &'static str,
    width_m: f32,
    required_kw: f32,
    crops: &'static [CropKind],
    price_pence: i64,
    style: HeaderStyle,
) -> HeaderSpec {
    HeaderSpec {
        id,
        name,
        width_m,
        required_kw,
        crops,
        price_pence,
        style,
    }
}

/// Header catalog, in shop order.
#[rustfmt::skip]
pub static HEADERS: [HeaderSpec; 4] = [
    row("grain_3m", "Grain header 3 m", 3.0, 80.0, GRAIN, 450_000, HeaderStyle::Grain),
    row("grain_5m", "Grain header 5 m", 5.0, 130.0, GRAIN, 750_000, HeaderStyle::Grain),
    row("grain_7m", "Grain header 7 m", 7.0, 200.0, GRAIN, 1_150_000, HeaderStyle::Grain),
    row("sunflower_4m", "Sunflower header 4 m", 4.0, 110.0, SUNFLOWER, 850_000, HeaderStyle::Sunflower),
];

/// The header the starter combine is delivered with.
pub const STARTER_HEADER_ID: &str = "grain_5m";

/// Looks a header up by its id.
pub fn header_spec(id: &str) -> Option<&'static HeaderSpec> {
    HEADERS.iter().find(|h| h.id == id)
}
