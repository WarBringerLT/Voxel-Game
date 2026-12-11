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

/// Shadow quality — scales cascade tap count / stride (SETTINGS Medium default).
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

    /// Max heightfield taps along the sun for the near cascade.
    pub fn near_taps(self) -> u32 {
        match self {
            Self::Off => 0,
            Self::Low => 12,
            Self::Medium => 24,
            Self::High => 40,
        }
    }
}

/// Cascade ring distances (cube units from the eye) and XZ step strides.
/// Near = fine (≈1 cube), mid = brick column, far = 2× brick mip.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CascadeSplits {
    pub near_end: f32,
    pub mid_end: f32,
    pub near_stride: f32,
    pub mid_stride: f32,
    pub far_stride: f32,
}

impl Default for CascadeSplits {
    fn default() -> Self {
        Self {
            near_end: 64.0,
            mid_end: 192.0,
            near_stride: 1.0,
            mid_stride: 8.0,
            far_stride: 16.0,
        }
    }
}

impl CascadeSplits {
    pub fn stride_for_distance(self, dist: f32) -> f32 {
        if dist < self.near_end {
            self.near_stride
        } else if dist < self.mid_end {
            self.mid_stride
        } else {
            self.far_stride
        }
    }
}

/// CPU reference: heightfield cascade occlusion along `sun` from `pos`.
/// Returns lit factor in `0..=1` (`1` = fully lit). Mirrors GPU `cascade_lit`.
pub fn heightfield_cascade_lit(
    grid: &ColumnSkipGrid,
    pos: [f32; 3],
    sun: [f32; 3],
    eye: [f32; 3],
    technique: ShadowTechnique,
    quality: ShadowQuality,
    splits: CascadeSplits,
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
            let dx = pos[0] - eye[0];
            let dy = pos[1] - eye[1];
            let dz = pos[2] - eye[2];
            let dist = (dx * dx + dy * dy + dz * dz).sqrt();
            let stride = splits.stride_for_distance(dist);
            let taps = quality.near_taps().max(1);
            // Bias off the surface toward the sun.
            let mut p = [
                pos[0] + sun_n[0] * 0.35,
                pos[1] + sun_n[1] * 0.35,
                pos[2] + sun_n[2] * 0.35,
            ];
            for _ in 0..taps {
                p[0] += sun_n[0] * stride;
                p[1] += sun_n[1] * stride;
                p[2] += sun_n[2] * stride;
                if p[1] > 4096.0 {
                    break;
                }
                let bx = (p[0] / 8.0).floor() as i32;
                let bz = (p[2] / 8.0).floor() as i32;
                let col = grid.column(bx, bz);
                // Column max height: samples above grass/solid skip (no stalk crawl).
                if !col.is_empty() && (col.max_solid_y as f32) + 0.05 > p[1] {
                    return 0.32;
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

    fn pillar_grid() -> ColumnSkipGrid {
        let mut mask = BrickMask::EMPTY;
        for x in 0..8 {
            for z in 0..8 {
                for y in 0..8 {
                    mask.set(x + 8 * z + 64 * y, true);
                }
            }
        }
        // Ground slab at y=0 brick + tall pillar at (1,0,1).
        let mut ground = BrickMask::EMPTY;
        for x in 0..8 {
            for z in 0..8 {
                ground.set(x + 8 * z, true);
            }
        }
        ColumnSkipGrid::from_bricks([
            (BrickPos::new(0, 0, 0), &ground),
            (BrickPos::new(1, 0, 0), &ground),
            (BrickPos::new(0, 0, 1), &ground),
            (BrickPos::new(1, 0, 1), &mask),
        ])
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
    fn cascades_darken_point_in_pillar_shadow() {
        let grid = pillar_grid();
        // Sun from +X / +Y: point west of the pillar on the ground should be dark.
        let sun = [0.55f32, 0.7, 0.0];
        let eye = [4.0, 20.0, 4.0];
        let lit_open = heightfield_cascade_lit(
            &grid,
            [4.0, 1.1, 4.0],
            sun,
            eye,
            ShadowTechnique::Cascades,
            ShadowQuality::Medium,
            CascadeSplits::default(),
        );
        let lit_shadow = heightfield_cascade_lit(
            &grid,
            [4.0, 1.1, 12.0], // toward -sun.x from pillar at brick (1,*,1) ≈ world x 8..16, z 8..16
            [-0.55, 0.7, 0.0],
            eye,
            ShadowTechnique::Cascades,
            ShadowQuality::Medium,
            CascadeSplits::default(),
        );
        // Open ground with sun up-ish stays lit.
        assert!(lit_open > 0.9, "open ground lit={lit_open}");
        // Point that looks into the pillar along the sun should be shadowed.
        // Place receiver on +X side of pillar with sun coming from -X (so pillar occludes).
        let receiver = [20.0, 1.1, 12.0];
        let sun_from_neg_x = [-0.75f32, 0.55, 0.0];
        let shadowed = heightfield_cascade_lit(
            &grid,
            receiver,
            sun_from_neg_x,
            eye,
            ShadowTechnique::Cascades,
            ShadowQuality::High,
            CascadeSplits::default(),
        );
        assert!(
            shadowed < 0.5,
            "expected cascade shadow behind pillar, lit={shadowed} (open={lit_open}, alt={lit_shadow})"
        );
    }

    #[test]
    fn stubs_and_off_do_not_occlude() {
        let grid = pillar_grid();
        let receiver = [20.0, 1.1, 12.0];
        let sun = [-0.75f32, 0.55, 0.0];
        let eye = [4.0, 20.0, 4.0];
        for tech in [ShadowTechnique::Off, ShadowTechnique::RayTaps] {
            let lit = heightfield_cascade_lit(
                &grid,
                receiver,
                sun,
                eye,
                tech,
                ShadowQuality::High,
                CascadeSplits::default(),
            );
            assert_eq!(lit, 1.0, "{tech:?}");
        }
    }
}
