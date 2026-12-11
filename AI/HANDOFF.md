# Handoff

## Current

- **`main`** tip: walkable wave + I01/S01/U01 + E07 + blank hash/fog (#30) + demo-camera (#34) + **WP-E05** (#32) + **WP-E08** LOD ring 1 (#36, `e5ecd03`).
- Owner 3060 capture after #34: terrain visible but **upside-down** (ground upper FOV). Fix in flight: `cursor/fix-fp-orientation-ndc-y-3439` (VG-40) — march NDC Y only; **not** player fall-through (VG-41 / `bc-623a8387`).
- After orientation merges: Windows re-capture walkable; collision worker owns ground separately.

## Read first (new agents)

1. [STAGE1_ASTAR_HANDOFF.md](STAGE1_ASTAR_HANDOFF.md)  
2. [../docs/STAGE1_VERTICAL_SLICE.md](../docs/STAGE1_VERTICAL_SLICE.md)  
3. [USER_REQUIREMENTS.md](USER_REQUIREMENTS.md) · [DECISIONS.md](DECISIONS.md)  
4. Claim a WP in the table below before coding.

## Next

1. Land **FP orientation / NDC Y** fix (VG-40); Windows re-capture `--walkable --demo-input --capture`.  
2. Land **player ground collision** (VG-41) — separate from orientation.  
3. Rest of Stage 1 exit spine (E03/E09/E10/C02/E11); S02 after S01.  
4. MP: N01b session crypto; N03 Hello client is on `main`.

## Claims

| Agent / human | WP | Notes |
|---|---|---|
| Cloud agent `3439` | FP orientation / NDC Y | `cursor/fix-fp-orientation-ndc-y-3439` — VG-40; no voxel-player |
| Cloud agent `623a` | player ground collision | VG-41 fall-through; owns `voxel-player` |
| Cloud agent `8acc` | WP-E08 | **Merged** #36 (`e5ecd03`) — LOD ring 1 (2×/1× + hysteresis) |
| Cloud agent `bad4` | WP-E05 (full) | **Merged** #32 (`e6c72bf`) — `engine/crates/voxel-upload` |
| Cloud agent `1af5` | walkable camera miss | **Merged** #34 (`232573f`) — demo off-map + look-down; VG-38 |
| Cloud agent `814b` | WP-E07 | **Merged** #28 |
| Cloud agent `a314` | blank walkable render | **Merged** #30 (`8ca7e9ef`) — page-table hash + far-plane fog |
| Cloud agent `9acf` | WP-S01 | **Merged** #24 (`6fea59b`, `voxel-stream`) |
| Cloud agent `6fba` | WP-U01 | **Merged** #26 (`0e6e772`) |
| Cloud agent `ae23` | WP-E12 (crate first) | `engine/crates/voxel-perf-hud`; PR #17. F3/window wire blocked on WP-E04 |
| Cloud agent `198d` | WP-E02 | **Merged** `ab00185` (`voxel-bricks`) |
| Cloud agent `d5f2` | WP-E01 | **Merged** `edc3cc5`; bring-up lock **merged** #11 |
| Cloud agent `a0ba` | WP-C01 | **Merged** `b1a0fa4` |
| Cloud agent `18b3` | WP-T01 | **Merged** `fac0f62` |
| Cloud agent `1fc1` | WP-N01 | **Merged** `8d31a9e`; next N01b |
| Cloud agent `6f8d` | WP-N03 | **Merged** #14 (`voxel-net` Hello client) |
| Cloud agent `8464` | CI | **Merged** `b87f2b4` |
| _(PR #12)_ | D27 unique usernames | **Merged** `a534597` |
| Cloud agent `7095` | WP-I01 | **Merged** #23 (`004907f`) |

## Do not

- Start G* before E06 + C02 + U01 (walkable I01 is allowed first without C02/U01)  
- Shrink `homestead_01` envelope below **1280²**  
- Introduce Bevy/Unity as the product stack  
- Edit `.github/` unless you own the CI package  
