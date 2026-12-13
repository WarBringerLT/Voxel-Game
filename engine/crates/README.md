# engine/crates/

Leaf crates on the engine side of the workspace (for example the block table and the brick map). The root `Cargo.toml` includes this directory with the member glob `engine/crates/*`, so a new crate here joins the workspace without any edit to the root manifest.

| Crate | Package | Role |
|---|---|---|
| `voxel-blocks` | WP-C01 | Block table from `assets/blocks.toml` |
| `voxel-bricks` | WP-E02 | Sparse 8³ world map, edits, dirty tracking, solid queries |
| `voxel-homestead` | WP-C02 | `homestead_01` stock fixture (SE campus residency) |
| `voxel-walkable-map` | WP-C06 | Procedural `walkable_test_01` (not homestead) |
| `voxel-player` | WP-P00 | FP capsule controller, voxel collision, camera pose |
| `voxel-upload` | WP-E05 | Budgeted CPU→GPU brick upload (caps, dirty drain, counters) |
| `voxel-march` | WP-E06 | Primary ray marcher (consumes `voxel-upload`) |
| `voxel-stream` | WP-S01 | Chunk residency rings + load/unload hysteresis |
| `voxel-debris` | WP-E09 | Leave-world debris entities + instance draw (no per-frame brick dirty) |
| `voxel-field` | field dirt | Harvest stubs, tillage stamps, tyre sink / drive dirt, crop calendar and growth ([CROPS_AND_SEASONS.md](../../docs/architecture/CROPS_AND_SEASONS.md)) |
| `voxel-time` | game time | Game clock: 36-day calendar, 40-minute days, seasons, sun position ([GAME_TIME.md](../../docs/architecture/GAME_TIME.md)) |
| `voxel-weather` | weather | Seeded weather chain, temperature, wetness, snow depth, forecast, dev API ([WEATHER.md](../../docs/architecture/WEATHER.md)) |
| `voxel-vehicle` | vehicles | Meshed voxel vehicles (tractor), drive physics on the brick world, raster pass over the march depth |
| `voxel-prof` | profiling | F3 timing table: CPU / GPU / sim timers, lag-spike capture |
| `voxel-net` | WP-N03 | VXMP multiplayer framing + cleartext `Hello` client (byte-exact contract, [PACKET_DESIGN.md](../../docs/multiplayer/PACKET_DESIGN.md)) |
| `voxel-perf-hud` | WP-E12 | In-game perf overlay: FPS / 1% low / 99% high, CPU/RAM/GPU samples, WGSL panel ([PERFORMANCE.md](../../docs/architecture/PERFORMANCE.md)) |

Rules:

- **Every subdirectory here must be a Cargo package** (`<name>/Cargo.toml`). Cargo fails every command in the workspace if a glob match has no manifest.
- No `[workspace]` table in the crate's `Cargo.toml`.
- Crates here must not depend on `game`.
- Keep this README: Cargo also rejects a glob that matches nothing, and this file is what keeps the glob valid while the directory has no crates.

See [docs/architecture/REPO_LAYOUT.md](../../docs/architecture/REPO_LAYOUT.md).
