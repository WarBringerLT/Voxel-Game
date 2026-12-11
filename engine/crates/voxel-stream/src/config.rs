//! Tunables for residency rings and hysteresis.

/// Radii (chunk Chebyshev) and unload time gate.
///
/// Invariants after [`Self::validated`]:
/// `hot_radius_chunks ≤ load_radius_chunks < unload_radius_chunks`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResidencyConfig {
    /// Chebyshev ≤ this → [`crate::Ring::Hot`] (sim + full collision).
    pub hot_radius_chunks: u32,
    /// Enter this radius → mount (`R_load`). Warm outer edge.
    pub load_radius_chunks: u32,
    /// Leave this radius to start unload (`R_unload`). Must be `> load`.
    pub unload_radius_chunks: u32,
    /// Milliseconds a chunk must stay outside `R_unload` before unmount.
    pub unload_hold_ms: u64,
}

impl Default for ResidencyConfig {
    fn default() -> Self {
        Self {
            hot_radius_chunks: 2,
            load_radius_chunks: 4,
            unload_radius_chunks: 6,
            unload_hold_ms: 750,
        }
    }
}

impl ResidencyConfig {
    /// Returns `self` if radii form a valid hysteresis stack.
    pub fn validated(self) -> Result<Self, ResidencyConfigError> {
        if self.hot_radius_chunks > self.load_radius_chunks {
            return Err(ResidencyConfigError::HotOutsideLoad {
                hot: self.hot_radius_chunks,
                load: self.load_radius_chunks,
            });
        }
        if self.unload_radius_chunks <= self.load_radius_chunks {
            return Err(ResidencyConfigError::UnloadNotBeyondLoad {
                load: self.load_radius_chunks,
                unload: self.unload_radius_chunks,
            });
        }
        Ok(self)
    }
}

/// Invalid [`ResidencyConfig`] radii.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResidencyConfigError {
    /// `hot_radius_chunks > load_radius_chunks`.
    HotOutsideLoad { hot: u32, load: u32 },
    /// `unload_radius_chunks <= load_radius_chunks` (no hysteresis band).
    UnloadNotBeyondLoad { load: u32, unload: u32 },
}

impl std::fmt::Display for ResidencyConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::HotOutsideLoad { hot, load } => {
                write!(f, "hot radius {hot} exceeds load radius {load}")
            }
            Self::UnloadNotBeyondLoad { load, unload } => {
                write!(
                    f,
                    "unload radius {unload} must be greater than load radius {load}"
                )
            }
        }
    }
}

impl std::error::Error for ResidencyConfigError {}
