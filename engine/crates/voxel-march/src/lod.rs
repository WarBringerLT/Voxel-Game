//! LOD rings (WP-E08 + sky/grass perf): near 1×, mid 2×, far 4× + hysteresis.
//!
//! Authoritative world stays fine ([`BrickMap`](voxel_bricks::BrickMap)). The
//! primary marcher only coarsens **visibility** sampling when ray distance
//! leaves the near ring. Ring 2 (4×) uses `2 × ring1` enter/exit so GPU
//! uniforms stay two floats.
//!
//! Hysteresis mirrors STREAMING load/unload: promote only past enter; demote
//! only inside exit (`exit < enter`) so the boundary does not thrash.

/// Virtual cube edge in world cubes (ring 0 = 1, ring 1 = 2, ring 2 = 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum LodScale {
    /// Ring 0 — fine gameplay cubes.
    Fine = 1,
    /// Ring 1 — 2× virtual cubes (OR of 2³ fine cells).
    Coarse2 = 2,
    /// Ring 2 — 4× virtual cubes for far outdoor fields.
    Coarse4 = 4,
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

/// Distance rings (cube units) for ring 0 ↔ ring 1 (ring 2 = 2× these).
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
        // Fine cubes out to ~10 m (owner, 2026-12-11: 4× the old 96), 2×
        // to ~20 m, 4× beyond. LOD cells are coverage-tested and clipped to
        // the true top, so the ring edges don't show as steps or blotches.
        Self {
            enabled: true,
            ring1_enter: 384.0,
            ring1_exit: 288.0,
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

    /// Ring 2 (4×) enter — derived so uniforms stay two floats.
    pub fn ring2_enter(self) -> f32 {
        self.ring1_enter * 2.0
    }

    /// Ring 2 (4×) exit — derived hysteresis.
    pub fn ring2_exit(self) -> f32 {
        self.ring1_exit * 2.0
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
    let enter2 = cfg.ring2_enter();
    let exit2 = cfg.ring2_exit();
    match prev {
        LodScale::Fine if d >= enter2 => LodScale::Coarse4,
        LodScale::Fine if d >= cfg.ring1_enter => LodScale::Coarse2,
        LodScale::Coarse2 if d >= enter2 => LodScale::Coarse4,
        LodScale::Coarse2 if d < cfg.ring1_exit => LodScale::Fine,
        LodScale::Coarse4 if d < exit2 => {
            if d < cfg.ring1_exit {
                LodScale::Fine
            } else {
                LodScale::Coarse2
            }
        }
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
    fn ring2_promotes_to_4x() {
        let cfg = LodConfig {
            enabled: true,
            ring1_enter: 100.0,
            ring1_exit: 80.0,
        };
        let mut s = LodScale::Fine;
        s = select_lod(s, 200.0, cfg);
        assert_eq!(s, LodScale::Coarse4);
        // Stay at 4× while d ≥ exit2 (160); demote only below exit2.
        s = select_lod(s, 170.0, cfg);
        assert_eq!(s, LodScale::Coarse4);
        s = select_lod(s, 159.0, cfg);
        assert_eq!(s, LodScale::Coarse2);
        s = select_lod(s, 79.0, cfg);
        assert_eq!(s, LodScale::Fine);
    }

    #[test]
    fn snap_handles_negatives() {
        assert_eq!(snap_voxel(3, 2), 2);
        assert_eq!(snap_voxel(-1, 2), -2);
        assert_eq!(snap_voxel(-2, 2), -2);
        assert_eq!(snap_voxel(5, 1), 5);
        assert_eq!(snap_voxel(9, 4), 8);
    }
}
