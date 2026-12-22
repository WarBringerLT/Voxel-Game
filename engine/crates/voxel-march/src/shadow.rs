//! WP-E10 cascade shadow default + technique stubs.
//!
//! **Default:** cascaded heightfield / brick-mip shadows sampled from the
//! interim [`ColumnSkipGrid`] (max solid Y). Not uncapped cube shadow rays.
//!
//! **Settings → Shadow technique** ([`ShadowTechnique`]):
//! `Cascades` (default) | `RayTaps` (stub) | `Off`.
//! Full settings UI is WP-U02; here the enum is selectable via API / CLI / F5.

use crate::skip::ColumnSkipGrid;

/// Shadow technique — SETTINGS.md / PERFORMANCE.md contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[repr(u32)]
pub enum ShadowTechnique {
    /// Cascaded heightfield / brick-mip maps (LOCKED default).
    #[default]
    Cascades = 0,
    /// Budgeted ray taps — **stub** until a later package fills it in.
    RayTaps = 1,
    /// No shadow occlusion (Lambert only).
    Off = 2,
}

impl ShadowTechnique {
    pub const ALL: [Self; 3] = [Self::Cascades, Self::RayTaps, Self::Off];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cascades => "cascades",
            Self::RayTaps => "ray-taps",
            Self::Off => "off",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Cascades => "Cascades (default)",
            Self::RayTaps => "Budgeted ray taps (stub)",
            Self::Off => "Off",
        }
    }

    pub fn pack(self) -> u32 {
        self as u32
    }

    pub fn from_packed(bits: u32) -> Option<Self> {
        match bits {
            0 => Some(Self::Cascades),
            1 => Some(Self::RayTaps),
            2 => Some(Self::Off),
            _ => None,
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "cascades" | "cascade" | "default" => Some(Self::Cascades),
            "ray-taps" | "ray_taps" | "raytaps" | "taps" => Some(Self::RayTaps),
            "off" | "none" => Some(Self::Off),
            _ => None,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Cascades => Self::RayTaps,
            Self::RayTaps => Self::Off,
            Self::Off => Self::Cascades,
        }
    }

    /// True when this technique applies heightfield cascade occlusion.
    pub fn uses_cascades(self) -> bool {
        matches!(self, Self::Cascades)
    }

    /// Stub techniques are selectable but do not run real alternate shadows yet.
    pub fn is_stub(self) -> bool {
        matches!(self, Self::RayTaps)
    }
}

/// Shadow quality — scales the shadow tap budgets (SETTINGS Medium default).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[repr(u32)]
pub enum ShadowQuality {
    Off = 0,
    Low = 1,
    #[default]
    Medium = 2,
    High = 3,
}

impl ShadowQuality {
    pub fn pack(self) -> u32 {
        self as u32
    }

    pub fn from_packed(bits: u32) -> Option<Self> {
        match bits {
            0 => Some(Self::Off),
            1 => Some(Self::Low),
            2 => Some(Self::Medium),
            3 => Some(Self::High),
            _ => None,
        }
    }

    /// Heightfield taps along the sun, mirroring the GPU `hf_taps` mapping in
    /// `sun_visibility` (march.wgsl).
    pub fn heightfield_taps(self) -> u32 {
        match self {
            Self::Off => 0,
            Self::Low => 16,
            Self::Medium => 28,
            Self::High => 36,
        }
    }
}

/// Cube side of a brick column (`shaders/march.wgsl` `BRICK_SIZE`).
const BRICK_SIZE: f32 = voxel_bricks::BRICK_SIZE as f32;

/// CPU reference: the GPU `heightfield_lit` (march.wgsl) exactly — the far
/// cascade's column heightfield taps. Same 0.5 sun bias, `BRICK_SIZE` stride
/// growing ×1.18 per tap, receiver's own column skipped, short cover (grass /
/// wheat, tops under 48 cubes above the receiver) ignored, `0.0` when
/// occluded. `reach` is the shadow distance the GPU traces to; the technique
/// / quality gates mirror `sun_visibility`.
///
/// Not a mirror of the full `sun_visibility`: the near-cascade DDA, the HQ
/// ground band and the crop-lift origin live only on the GPU, as does the
/// receiver-distance gate (beyond the shadow distance the GPU is lit).
pub fn heightfield_cascade_lit(
    grid: &ColumnSkipGrid,
    pos: [f32; 3],
    sun: [f32; 3],
    technique: ShadowTechnique,
    quality: ShadowQuality,
    reach: f32,
) -> f32 {
    match technique {
        ShadowTechnique::Off | ShadowTechnique::RayTaps => 1.0,
        ShadowTechnique::Cascades => {
            if quality == ShadowQuality::Off {
                return 1.0;
            }
            let sun_len = (sun[0] * sun[0] + sun[1] * sun[1] + sun[2] * sun[2]).sqrt();
            if sun_len < 1e-6 {
                return 1.0;
            }
            let sun_n = [sun[0] / sun_len, sun[1] / sun_len, sun[2] / sun_len];
            // Step off the surface toward the sun.
            let mut p = [
                pos[0] + sun_n[0] * 0.5,
                pos[1] + sun_n[1] * 0.5,
                pos[2] + sun_n[2] * 0.5,
            ];
            let start_bx = (pos[0] / BRICK_SIZE).floor() as i32;
            let start_bz = (pos[2] / BRICK_SIZE).floor() as i32;
            let mut stride = BRICK_SIZE;
            let mut travelled = 0.0;
            for _ in 0..quality.heightfield_taps() {
                p[0] += sun_n[0] * stride;
                p[1] += sun_n[1] * stride;
                p[2] += sun_n[2] * stride;
                travelled += stride;
                stride *= 1.18;
                if p[1] > 4096.0 || travelled > reach {
                    break;
                }
                let bx = (p[0] / BRICK_SIZE).floor() as i32;
                let bz = (p[2] / BRICK_SIZE).floor() as i32;
                // The receiver's own brick column is the surface we left,
                // not an occluder.
                if bx == start_bx && bz == start_bz {
                    continue;
                }
                let col = grid.column(bx, bz);
                if !col.is_empty() && (col.max_solid_y as f32) + 1.0 > p[1] {
                    // Short cover (grass, wheat) is not a cascade occluder.
                    if (col.max_solid_y as f32) + 1.0 - pos[1] < 48.0 {
                        continue;
                    }
                    return 0.0;
                }
            }
            1.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skip::ColumnSkipGrid;
    use voxel_bricks::{BrickMask, BrickPos};

    fn ground() -> BrickMask {
        let mut ground = BrickMask::EMPTY;
        for x in 0..8 {
            for z in 0..8 {
                ground.set(x + 8 * z, true);
            }
        }
        ground
    }

    fn full_brick() -> BrickMask {
        let mut mask = BrickMask::EMPTY;
        for x in 0..8 {
            for z in 0..8 {
                for y in 0..8 {
                    mask.set(x + 8 * z + 64 * y, true);
                }
            }
        }
        mask
    }

    /// Ground slab + an 8-cube pillar at brick column (1, 1): short cover the
    /// GPU crop exemption ignores.
    fn pillar_grid() -> ColumnSkipGrid {
        let ground = ground();
        let pillar = full_brick();
        ColumnSkipGrid::from_bricks([
            (BrickPos::new(0, 0, 0), &ground),
            (BrickPos::new(1, 0, 0), &ground),
            (BrickPos::new(0, 0, 1), &ground),
            (BrickPos::new(1, 0, 1), &pillar),
        ])
    }

    /// Ground slab + an 8·`stacks`-cube tower at brick column (2, 0): tall
    /// enough (top ≥ 48 cubes up) to cast a cascade shadow.
    fn tower_grid(stacks: i32) -> ColumnSkipGrid {
        let ground = ground();
        let full = full_brick();
        let mut bricks = vec![
            (BrickPos::new(0, 0, 0), &ground),
            (BrickPos::new(1, 0, 0), &ground),
        ];
        for y in 0..stacks {
            bricks.push((BrickPos::new(2, y, 0), &full));
        }
        ColumnSkipGrid::from_bricks(bricks)
    }

    #[test]
    fn technique_default_is_cascades() {
        assert_eq!(ShadowTechnique::default(), ShadowTechnique::Cascades);
        assert_eq!(
            ShadowTechnique::parse("cascades"),
            Some(ShadowTechnique::Cascades)
        );
        assert_eq!(
            ShadowTechnique::parse("ray-taps"),
            Some(ShadowTechnique::RayTaps)
        );
        assert_eq!(ShadowTechnique::parse("off"), Some(ShadowTechnique::Off));
        assert!(ShadowTechnique::RayTaps.is_stub());
        assert!(!ShadowTechnique::Cascades.is_stub());
    }

    #[test]
    fn technique_cycles_and_packs() {
        let mut t = ShadowTechnique::Cascades;
        t = t.next();
        assert_eq!(t, ShadowTechnique::RayTaps);
        t = t.next();
        assert_eq!(t, ShadowTechnique::Off);
        t = t.next();
        assert_eq!(t, ShadowTechnique::Cascades);
        assert_eq!(ShadowTechnique::from_packed(t.pack()), Some(t));
    }

    #[test]
    fn cascades_darken_point_in_tower_shadow() {
        let grid = tower_grid(8);
        // Open ground with the sun pointing away from the tower stays lit.
        let lit_open = heightfield_cascade_lit(
            &grid,
            [4.0, 1.1, 4.0],
            [-0.55f32, 0.7, 0.0],
            ShadowTechnique::Cascades,
            ShadowQuality::Medium,
            192.0,
        );
        assert!(lit_open > 0.9, "open ground lit={lit_open}");
        // Receiver looks along the sun into the 64-cube tower (x 16..24):
        // its top is far above the 48-cube crop exemption, so it occludes.
        let shadowed = heightfield_cascade_lit(
            &grid,
            [4.0, 1.1, 4.0],
            [1.0f32, 0.35, 0.0],
            ShadowTechnique::Cascades,
            ShadowQuality::Medium,
            192.0,
        );
        assert_eq!(shadowed, 0.0, "tower should occlude, lit={shadowed}");
    }

    #[test]
    fn short_cover_is_not_an_occluder() {
        let grid = pillar_grid();
        // Same line of sight into the pillar (top 8 cubes), but short cover
        // is below the 48-cube exemption: the receiver stays lit.
        let lit = heightfield_cascade_lit(
            &grid,
            [20.0, 1.1, 12.0],
            [-0.75f32, 0.55, 0.0],
            ShadowTechnique::Cascades,
            ShadowQuality::High,
            192.0,
        );
        assert_eq!(lit, 1.0, "crop-height pillar must not occlude");
    }

    #[test]
    fn own_column_is_not_an_occluder() {
        let grid = tower_grid(8);
        // Receiver inside the tower's own column with the sun straight up:
        // every tap samples that column, which the GPU skips as the surface
        // we left, so the receiver stays lit.
        let lit = heightfield_cascade_lit(
            &grid,
            [20.0, 10.0, 4.0],
            [0.0f32, 1.0, 0.0],
            ShadowTechnique::Cascades,
            ShadowQuality::Medium,
            4096.0,
        );
        assert_eq!(lit, 1.0, "own column must be skipped");
    }

    #[test]
    fn reach_stops_the_march() {
        let grid = tower_grid(8);
        let sun = [1.0f32, 0.0, 0.0];
        // Horizontal sun: the tower sits two strides out. A short reach
        // breaks before it; the GPU shadow distance decides occlusion.
        let short = heightfield_cascade_lit(
            &grid,
            [4.0, 1.1, 4.0],
            sun,
            ShadowTechnique::Cascades,
            ShadowQuality::Medium,
            12.0,
        );
        assert_eq!(short, 1.0, "march must break before the tower");
        let long = heightfield_cascade_lit(
            &grid,
            [4.0, 1.1, 4.0],
            sun,
            ShadowTechnique::Cascades,
            ShadowQuality::Medium,
            192.0,
        );
        assert_eq!(long, 0.0, "tower within reach must occlude");
    }

    #[test]
    fn stubs_and_off_do_not_occlude() {
        let grid = tower_grid(8);
        let receiver = [4.0, 1.1, 4.0];
        let sun = [1.0f32, 0.35, 0.0];
        for tech in [ShadowTechnique::Off, ShadowTechnique::RayTaps] {
            let lit =
                heightfield_cascade_lit(&grid, receiver, sun, tech, ShadowQuality::High, 192.0);
            assert_eq!(lit, 1.0, "{tech:?}");
        }
    }
}
