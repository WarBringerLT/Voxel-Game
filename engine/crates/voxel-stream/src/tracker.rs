//! Residency tracker: mount / unmount with hysteresis.

use std::collections::{BTreeMap, BTreeSet};

use voxel_bricks::ChunkPos;

use crate::config::{ResidencyConfig, ResidencyConfigError};
use crate::distance::{chebyshev, chunks_in_radius};

/// Residency tier for a chunk relative to current foci.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Ring {
    /// Inside hot radius: sim + full collision + ring-0 render.
    Hot,
    /// Mounted but outside hot: CPU resident; GPU as budget allows.
    Warm,
    /// Not mounted (outside unload, or never loaded).
    Cold,
}

/// One focus that drives residency (player camera, active vehicle, …).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Focus {
    /// Chunk containing the focus point.
    pub chunk: ChunkPos,
}

impl Focus {
    /// Focus whose chunk is `chunk`.
    pub const fn at(chunk: ChunkPos) -> Self {
        Self { chunk }
    }
}

/// Mount / unmount decision emitted by [`ResidencyTracker::tick`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResidencyEvent {
    /// Chunk entered `R_load` (or was promoted into the desired set).
    Mount { chunk: ChunkPos, ring: Ring },
    /// Chunk left `R_unload` and the time gate elapsed.
    Unmount { chunk: ChunkPos },
    /// Mounted chunk changed Hot ↔ Warm without mount/unmount.
    RingChanged { chunk: ChunkPos, ring: Ring },
}

/// Snapshot of a mounted chunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MountedChunk {
    pub chunk: ChunkPos,
    pub ring: Ring,
}

#[derive(Debug, Clone, Copy)]
struct MountState {
    ring: Ring,
    /// First time (ms) the chunk was continuously outside every focus's
    /// `R_unload`. Cleared when back inside the unload radius.
    outside_unload_since_ms: Option<u64>,
}

/// Tracks which chunks are mounted and applies load/unload hysteresis.
#[derive(Debug, Clone)]
pub struct ResidencyTracker {
    config: ResidencyConfig,
    mounted: BTreeMap<ChunkPos, MountState>,
}

impl ResidencyTracker {
    /// Builds a tracker with `config`, panicking if radii are invalid.
    ///
    /// Prefer [`Self::try_new`] when config comes from settings.
    pub fn new(config: ResidencyConfig) -> Self {
        Self::try_new(config).expect("ResidencyConfig must satisfy hot ≤ load < unload")
    }

    /// Builds a tracker, or returns the config error.
    pub fn try_new(config: ResidencyConfig) -> Result<Self, ResidencyConfigError> {
        let config = config.validated()?;
        Ok(Self {
            config,
            mounted: BTreeMap::new(),
        })
    }

    /// Current radii / hold.
    pub fn config(&self) -> ResidencyConfig {
        self.config
    }

    /// Replaces config (validated). Does not remount; next [`Self::tick`] reconciles.
    pub fn set_config(&mut self, config: ResidencyConfig) -> Result<(), ResidencyConfigError> {
        self.config = config.validated()?;
        Ok(())
    }

    /// Whether `chunk` is currently mounted (Hot or Warm).
    pub fn is_mounted(&self, chunk: ChunkPos) -> bool {
        self.mounted.contains_key(&chunk)
    }

    /// Ring of `chunk`: Hot/Warm if mounted, else Cold.
    pub fn ring_of(&self, chunk: ChunkPos) -> Ring {
        self.mounted
            .get(&chunk)
            .map(|s| s.ring)
            .unwrap_or(Ring::Cold)
    }

    /// Number of mounted chunks.
    pub fn mounted_count(&self) -> usize {
        self.mounted.len()
    }

    /// All mounted chunks in stable `ChunkPos` order.
    pub fn mounted_chunks(&self) -> impl Iterator<Item = MountedChunk> + '_ {
        self.mounted.iter().map(|(&chunk, state)| MountedChunk {
            chunk,
            ring: state.ring,
        })
    }

    /// Minimum Chebyshev distance from `chunk` to any focus.
    pub fn min_distance_to_foci(chunk: ChunkPos, foci: &[Focus]) -> Option<u32> {
        foci.iter().map(|f| chebyshev(chunk, f.chunk)).min()
    }

    /// Classifies `chunk` against `foci` load/hot radii (ignores hysteresis).
    ///
    /// Outside `R_load` → [`Ring::Cold`] even if still mounted in the band.
    pub fn desired_ring(&self, chunk: ChunkPos, foci: &[Focus]) -> Ring {
        match Self::min_distance_to_foci(chunk, foci) {
            Some(d) if d <= self.config.hot_radius_chunks => Ring::Hot,
            Some(d) if d <= self.config.load_radius_chunks => Ring::Warm,
            _ => Ring::Cold,
        }
    }

    /// Advances residency toward `foci` at simulation time `now_ms`.
    ///
    /// - Chunks entering any focus's `R_load` emit [`ResidencyEvent::Mount`].
    /// - Mounted chunks outside every focus's `R_unload` for
    ///   `unload_hold_ms` emit [`ResidencyEvent::Unmount`].
    /// - Hot↔Warm flips emit [`ResidencyEvent::RingChanged`].
    ///
    /// Empty `foci` starts the unload timer on every mounted chunk.
    pub fn tick(&mut self, now_ms: u64, foci: &[Focus]) -> Vec<ResidencyEvent> {
        let load_r = self.config.load_radius_chunks;
        let unload_r = self.config.unload_radius_chunks;
        let hot_r = self.config.hot_radius_chunks;
        let hold = self.config.unload_hold_ms;

        let mut desired: BTreeSet<ChunkPos> = BTreeSet::new();
        for focus in foci {
            for c in chunks_in_radius(focus.chunk, load_r) {
                desired.insert(c);
            }
        }

        let mut events = Vec::new();

        for &chunk in &desired {
            if self.mounted.contains_key(&chunk) {
                continue;
            }
            let ring = match Self::min_distance_to_foci(chunk, foci) {
                Some(d) if d <= hot_r => Ring::Hot,
                _ => Ring::Warm,
            };
            self.mounted.insert(
                chunk,
                MountState {
                    ring,
                    outside_unload_since_ms: None,
                },
            );
            events.push(ResidencyEvent::Mount { chunk, ring });
        }

        let mounted_keys: Vec<ChunkPos> = self.mounted.keys().copied().collect();
        let mut to_unmount = Vec::new();

        for chunk in mounted_keys {
            let dist = Self::min_distance_to_foci(chunk, foci);
            let inside_unload = dist.is_some_and(|d| d <= unload_r);

            // Hot only inside hot radius; otherwise Warm while mounted
            // (including the hysteresis band and the pending-unload window).
            let new_ring = match dist {
                Some(d) if d <= hot_r => Ring::Hot,
                _ => Ring::Warm,
            };

            let state = self
                .mounted
                .get_mut(&chunk)
                .expect("chunk listed from mounted keys");
            let prev_ring = state.ring;
            state.ring = new_ring;

            if inside_unload {
                state.outside_unload_since_ms = None;
            } else {
                let since = *state.outside_unload_since_ms.get_or_insert(now_ms);
                if now_ms.saturating_sub(since) >= hold {
                    to_unmount.push(chunk);
                    continue;
                }
            }

            if prev_ring != new_ring {
                events.push(ResidencyEvent::RingChanged {
                    chunk,
                    ring: new_ring,
                });
            }
        }

        for chunk in to_unmount {
            self.mounted.remove(&chunk);
            events.push(ResidencyEvent::Unmount { chunk });
        }

        events
    }
}
