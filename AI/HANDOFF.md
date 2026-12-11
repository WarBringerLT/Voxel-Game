# Handoff

## Current

- **`main`** tip: Stage 0 + E01/C01/T01/N01/CI + walkable specs/axes D28–D36 (`0636b88`).
- Owner 3060 check for E01 **passed** (2026-12-11 ~16:14 UTC): `build_release.bat` OK; RTX 3060 Laptop selected over integrated Radeon; GPU self-test passed.
- Next playable gate: **walkable test build** (E02 / E04 / E05-min / E06 / P00 / C06 / E12 / I01) — see [../docs/WORK_PACKAGES.md](../docs/WORK_PACKAGES.md).
- E02 in flight: PR #15 (`voxel-bricks`).

## Read first (new agents)

1. [STAGE1_ASTAR_HANDOFF.md](STAGE1_ASTAR_HANDOFF.md)  
2. [../docs/STAGE1_VERTICAL_SLICE.md](../docs/STAGE1_VERTICAL_SLICE.md)  
3. [USER_REQUIREMENTS.md](USER_REQUIREMENTS.md) · [DECISIONS.md](DECISIONS.md)  
4. Claim a WP in the table below before coding.

## Next

1. Land walkable packages (window → bricks → marcher → player → test map → I01).  
2. Then Stage 1 exit spine (E03/S01/E07–E10/C02/U01/E11).  
3. MP lane: N03 Hello **merged** (#14); follow-up restores `Cargo.lock` + `UsernameTaken`; then N01b crypto. Join rename UI = WP-U05.

## Claims

| Agent / human | WP | Notes |
|---|---|---|
| Cloud agent `6f8d` | WP-N03 | Hello client **merged** #14 @ `cd9ff93`. Follow-up `cursor/wp-n03-username-taken-lock-6f8d`: restore `voxel-net` in `Cargo.lock` (broken `--locked` CI) + `RejectReason::UsernameTaken` (7) |
| Cloud agent `d5f2` | WP-E01 | **Merged** `edc3cc5`. Owner 3060 check **passed** 2026-12-11 |
| Cloud agent `a0ba` | WP-C01 | **Merged** `b1a0fa4` |
| Cloud agent `18b3` | WP-T01 | **Merged** `fac0f62` |
| Cloud agent `1fc1` | WP-N01 | **Merged** `8d31a9e`; next N01b |
| Cloud agent `8464` | CI | **Merged** `b87f2b4` (`.github/workflows/ci.yml`) |
| Cloud agent `198d` | WP-E02 | `voxel-bricks`; PR #15 (also on `main` as of #14 merge window) |
| _(PR #12)_ | D27 unique usernames | **Merged** `a534597` — server `USERNAME_TAKEN`; client rename = WP-U05 |
| _(walkable in flight)_ | E04, E12, … | Claim here when starting |

## Do not

- Start G* before E06 + C02 + U01 (walkable I01 is allowed first without C02/U01)  
- Shrink `homestead_01` envelope below **1280²**  
- Introduce Bevy/Unity as the product stack  
- Edit `.github/` unless you own the CI package  
