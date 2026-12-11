# Handoff

## Current

- **`main`** tip: walkable wave + **WP-I01** + **WP-S01** + **WP-U01** merged (`7d184c4`).
- Owner 3060: E01 GPU pass OK; I01 walkable capture was **beige / no voxels** (page-table hash + far-plane fog — see blank-render fix). Re-capture after that fix merges.
- In flight: **WP-E07** skips + heatmap (PR #28) · **blank-render** hash/fog fix stacked on #28 (`cursor/fix-blank-walkable-march-a314`, PR #30).
- Next after E07 + blank fix: Stage 1 exit spine (E03/E08–E10/C02/E11); S02 after S01.

## Read first (new agents)

1. [STAGE1_ASTAR_HANDOFF.md](STAGE1_ASTAR_HANDOFF.md)  
2. [../docs/STAGE1_VERTICAL_SLICE.md](../docs/STAGE1_VERTICAL_SLICE.md)  
3. [USER_REQUIREMENTS.md](USER_REQUIREMENTS.md) · [DECISIONS.md](DECISIONS.md)  
4. Claim a WP in the table below before coding.

## Next

1. Land **WP-E07** (PR #28), then **blank-render** hash/fog fix (PR #30); Windows worker re-captures walkable.  
2. Rest of Stage 1 exit spine (E03/E08–E10/C02/E11); S02 after S01.  
3. MP: N01b session crypto; N03 Hello client is on `main`.

## Claims

| Agent / human | WP | Notes |
|---|---|---|
| Cloud agent `814b` | WP-E07 | PR #28 `cursor/wp-e07-skips-heatmap-814b` — skips + heatmap + brick entry `t` |
| Cloud agent `a314` | blank walkable render | PR #30 `cursor/fix-blank-walkable-march-a314` — page-table hash + far-plane fog; stacked on #28 |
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
