# voxel-stream

Chunk **residency rings** and **load/unload hysteresis** (WP-S01).

Contracts: [`docs/architecture/STREAMING.md`](../../../docs/architecture/STREAMING.md).

## Scope

| In | Out |
|---|---|
| Hot / warm / cold classification around one or more foci | Async stock file I/O (WP-S02) |
| Mount when focus enters `R_load` | Delta apply on mount (WP-S03) |
| Unmount only after leaving `R_unload` **and** time gate | GPU upload / brick map mutation |
| Union of player + vehicle foci | Vehicle-specific ring policy beyond union (WP-S04) |

This crate is CPU-only. Callers apply mount/unmount events to the live sim on the sim thread; stream workers (later) fill payloads.

## Quick use

```rust
use voxel_bricks::ChunkPos;
use voxel_stream::{Focus, ResidencyConfig, ResidencyEvent, ResidencyTracker, Ring};

let mut tracker = ResidencyTracker::new(ResidencyConfig::default());
let events = tracker.tick(0, &[Focus::at(ChunkPos::new(0, 0, 0))]);
assert!(events.iter().any(|e| matches!(e, ResidencyEvent::Mount { ring: Ring::Hot, .. })));
```

## Defaults

| Knob | Default | Meaning |
|---|---|---|
| `hot_radius_chunks` | 2 | Chebyshev ≤ this → **Hot** |
| `load_radius_chunks` (`R_load`) | 4 | Enter → **Mount** (warm outer) |
| `unload_radius_chunks` (`R_unload`) | 6 | Leave + hold → **Unmount** |
| `unload_hold_ms` | 750 | Time gate outside `R_unload` |

`hot ≤ load < unload` is enforced by [`ResidencyConfig::validated`].
