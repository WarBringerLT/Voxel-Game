//! LOD ring 1 (WP-E08): near 1× cubes, mid/far 2× virtual cubes + hysteresis.
//!
//! Authoritative world stays fine ([`BrickMap`](voxel_bricks::BrickMap)). The
//! primary marcher only coarsens **visibility** sampling when ray distance
//! leaves the near ring. Rings 2–3 (4× / heightfield) stay later packages.
//!
//! Hysteresis mirrors STREAMING load/unload: promote to 2× only past
//! [`LodConfig::ring1_enter`]; demote to 1× only inside [`LodConfig::ring1_exit`]
//! (`exit < enter`) so the boundary does not thrash.

/// Virtual cube edge in world cubes (ring 0 = 1, ring 1 = 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum LodScale {
    /// Ring 0 — fine gameplay cubes.
    Fine = 1,
    /// Ring 1 — 2× virtual cubes (OR of 2³ fine cells).
    Coarse2 = 2,
}

impl LodScale {
    pub fn as_i32(self) -> i32 {
        self as i32
    }

    pub fn as_f32(self) -> f32 {
        self as u8 as f32
    }

    pub fn as_u32(self) -> u32 {
        self as u8 as u32
    }
}

/// Distance rings (cube units) for ring 0 ↔ ring 1.
///
/// Invariant after [`Self::validated`]: `enabled` ⇒ `ring1_exit < ring1_enter`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LodConfig {
    pub enabled: bool,
    /// Promote to 2× when ray distance ≥ this (going far).
    pub ring1_enter: f32,
    /// Demote to 1× when ray distance < this (coming near).
    pub ring1_exit: f32,
}

impl Default for LodConfig {
    fn default() -> Self {
        // ~6.5 m / ~4.9 m — mid ring before haze owns the field; tests override.
        Self {
            enabled: true,
            ring1_enter: 256.0,
            ring1_exit: 192.0,
        }
    }
}

impl LodConfig {
    /// LOD disabled — always fine cubes (E06/E07 baseline behaviour).
    pub const OFF: Self = Self {
        enabled: false,
        ring1_enter: 0.0,
        ring1_exit: 0.0,
    };

    /// Returns `self` when radii form a valid hysteresis band (or LOD is off).
    pub fn validated(self) -> Result<Self, LodConfigError> {
        if !self.enabled {
            return Ok(self);
        }
        if self
            .ring1_exit
            .partial_cmp(&self.ring1_enter)
            .is_none_or(|o| o != std::cmp::Ordering::Less)
        {
            return Err(LodConfigError::ExitNotInsideEnter {
                enter: self.ring1_enter,
                exit: self.ring1_exit,
            });
        }
        if self.ring1_enter <= 0.0 || self.ring1_exit < 0.0 {
            return Err(LodConfigError::NonPositiveRadius);
        }
        Ok(self)
    }

    /// Pack enter/exit for GPU uniforms (`enabled` ⇒ positive enter).
    pub fn gpu_radii(self) -> (f32, f32) {
        if self.enabled {
            (self.ring1_enter, self.ring1_exit)
        } else {
            (0.0, 0.0)
        }
    }
}

/// Invalid [`LodConfig`] radii.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LodConfigError {
    /// `ring1_exit >= ring1_enter` (no hysteresis band).
    ExitNotInsideEnter { enter: f32, exit: f32 },
    /// Enabled with non-positive enter (or negative exit).
    NonPositiveRadius,
}

impl std::fmt::Display for LodConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ExitNotInsideEnter { enter, exit } => {
                write!(
                    f,
                    "LOD ring1 exit {exit} must be strictly less than enter {enter}"
                )
            }
            Self::NonPositiveRadius => write!(f, "LOD ring1 radii must be positive when enabled"),
        }
    }
}

impl std::error::Error for LodConfigError {}

/// Selects ring scale from prior scale + distance (hysteresis).
pub fn select_lod(prev: LodScale, distance: f32, cfg: LodConfig) -> LodScale {
    if !cfg.enabled || cfg.ring1_enter <= 0.0 {
        return LodScale::Fine;
    }
    let d = if distance.is_finite() {
        distance.max(0.0)
    } else {
        0.0
    };
    match prev {
        LodScale::Fine if d >= cfg.ring1_enter => LodScale::Coarse2,
        LodScale::Coarse2 if d < cfg.ring1_exit => LodScale::Fine,
        other => other,
    }
}

/// Snap a fine voxel coordinate to the min corner of its virtual cell.
pub fn snap_voxel(v: i32, scale: i32) -> i32 {
    debug_assert!(scale >= 1);
    v.div_euclid(scale) * scale
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_validates() {
        LodConfig::default().validated().unwrap();
        LodConfig::OFF.validated().unwrap();
    }

    #[test]
    fn invalid_when_exit_not_inside_enter() {
        let cfg = LodConfig {
            enabled: true,
            ring1_enter: 100.0,
            ring1_exit: 100.0,
        };
        assert!(matches!(
            cfg.validated(),
            Err(LodConfigError::ExitNotInsideEnter { .. })
        ));
    }

    #[test]
    fn hysteresis_promotes_and_demotes_without_band_thrash() {
        let cfg = LodConfig {
            enabled: true,
            ring1_enter: 100.0,
            ring1_exit: 80.0,
        };
        let mut s = LodScale::Fine;
        // Climb through the band — stay fine until enter.
        s = select_lod(s, 90.0, cfg);
        assert_eq!(s, LodScale::Fine);
        s = select_lod(s, 100.0, cfg);
        assert_eq!(s, LodScale::Coarse2);
        // Oscillate inside the band — stay coarse.
        s = select_lod(s, 90.0, cfg);
        assert_eq!(s, LodScale::Coarse2);
        s = select_lod(s, 85.0, cfg);
        assert_eq!(s, LodScale::Coarse2);
        // Leave below exit — demote.
        s = select_lod(s, 79.0, cfg);
        assert_eq!(s, LodScale::Fine);
        // Oscillate in band while fine — stay fine.
        s = select_lod(s, 90.0, cfg);
        assert_eq!(s, LodScale::Fine);
    }

    #[test]
    fn snap_handles_negatives() {
        assert_eq!(snap_voxel(3, 2), 2);
        assert_eq!(snap_voxel(-1, 2), -2);
        assert_eq!(snap_voxel(-2, 2), -2);
        assert_eq!(snap_voxel(5, 1), 5);
    }
}
