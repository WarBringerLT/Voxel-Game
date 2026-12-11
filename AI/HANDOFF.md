# Handoff

## Current

- **`main`** tip includes E01 + E02 (`ab00185`) + GPU bring-up lock (#11) + N03 Hello client (#14).
- Owner 3060 check for E01 **passed** (2026-12-11 ~16:14 UTC).
- Next playable gate: **walkable test build** (E04 / E05-min / E06 / P00 / C06 / E12 / I01) — see [../docs/WORK_PACKAGES.md](../docs/WORK_PACKAGES.md).

## Read first (new agents)

1. [STAGE1_ASTAR_HANDOFF.md](STAGE1_ASTAR_HANDOFF.md)  
2. [../docs/STAGE1_VERTICAL_SLICE.md](../docs/STAGE1_VERTICAL_SLICE.md)  
3. [USER_REQUIREMENTS.md](USER_REQUIREMENTS.md) · [DECISIONS.md](DECISIONS.md)  
4. Claim a WP in the table below before coding.

## Next

1. Land walkable packages (window → marcher → player → test map → I01).  
2. Then Stage 1 exit spine (E03/S01/E07–E10/C02/U01/E11).  
3. MP: N01b session crypto; N03 Hello client is on `main`.

## Claims

| Agent / human | WP | Notes |
|---|---|---|
| Cloud agent `ae23` | WP-E12 (crate first) | `engine/crates/voxel-perf-hud`; PR #17. F3/window wire blocked on WP-E04 |
| Cloud agent `198d` | WP-E02 | **Merged** `ab00185` (`voxel-bricks`) |
| Cloud agent `d5f2` | WP-E01 | **Merged** `edc3cc5`; bring-up lock **merged** #11 |
| Cloud agent `a0ba` | WP-C01 | **Merged** `b1a0fa4` |
| Cloud agent `18b3` | WP-T01 | **Merged** `fac0f62` |
| Cloud agent `1fc1` | WP-N01 | **Merged** `8d31a9e`; next N01b |
| Cloud agent `6f8d` | WP-N03 | **Merged** #14 (`voxel-net` Hello client) |
| Cloud agent `8464` | CI | **Merged** `b87f2b4` |
| _(PR #12)_ | D27 unique usernames | **Merged** `a534597` |
| _(walkable in flight)_ | E04, E12 wire, … | Claim here when starting |

## Do not

- Start G* before E06 + C02 + U01 (walkable I01 is allowed first without C02/U01)  
- Shrink `homestead_01` envelope below **1280²**  
- Introduce Bevy/Unity as the product stack  
- Edit `.github/` unless you own the CI package  
