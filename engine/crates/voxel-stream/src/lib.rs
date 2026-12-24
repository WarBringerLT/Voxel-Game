//! Chunk residency rings and load/unload hysteresis (WP-S01).
//!
//! Keeps a farm-scale map playable without holding every chunk in memory.
//! Radii are in **chunk** Chebyshev distance around one or more foci (player
//! camera, later vehicles). See `docs/architecture/STREAMING.md`.
//!
//! # Non-scope
//!
//! - Async stock file I/O → WP-S02
//! - Delta apply on mount → WP-S03
//! - GPU upload / brick map mutation → WP-E05 / callers
//!
//! # Example
//!
//! ```
//! use voxel_bricks::ChunkPos;
//! use voxel_stream::{Focus, ResidencyConfig, ResidencyEvent, ResidencyTracker, Ring};
//!
//! let mut tracker = ResidencyTracker::new(ResidencyConfig::default());
//! let focus = Focus::at(ChunkPos::new(0, 0, 0));
//! let events = tracker.tick(0, &[focus]);
//! assert!(events.iter().any(|e| {
//!     matches!(e, ResidencyEvent::Mount { chunk, ring: Ring::Hot } if *chunk == focus.chunk)
//! }));
//! assert_eq!(tracker.ring_of(focus.chunk), Ring::Hot);
//! ```

#![forbid(unsafe_code)]

mod config;
mod distance;
pub mod macros;
mod tracker;

pub use config::{ResidencyConfig, ResidencyConfigError};
pub use distance::{chebyshev, chunks_in_radius};
pub use macros::{
    MACRO_BLOCK_BRICKS, MACRO_BLOCK_BYTES, MACRO_BLOCK_CUBES, MACRO_HEIGHT_EMPTY, MACRO_Y_BIAS,
    MacroBlock, MacroBlockKey, MacroGridUpdate, MacroStats, MacroWindow,
};
pub use tracker::{Focus, MountedChunk, ResidencyEvent, ResidencyTracker, Ring};

#[cfg(test)]
mod tests;
