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

1. WP-N01b session crypto on server + client once Hello client is merged.  
2. Engine wave B (E02 bricks, E04 window) remains the Stage 1 critical path.  
3. When the username-taken reject reason merges on the server, add a named `RejectReason` variant in `voxel-net` (wire code TBD on that PR).
1. Land walkable packages (window → bricks → marcher → player → test map → I01).  
2. Then Stage 1 exit spine (E03/S01/E07–E10/C02/U01/E11).  
3. MP lane continues in parallel (N01b / N03 / N01c when owner locks unique names).

## Claims

| Agent / human | WP | Notes |
|---|---|---|
| _(none yet)_ | | Stage 1 code not started |
| Cloud agent `d5f2` | WP-E01 | Root Cargo workspace + `engine/` GPU bring-up + thin `game/` exe; merged as `edc3cc5`. Owner's exe check passed on the 3060 PC (`build_release.bat`, then `voxel_game.exe --require-nvidia`: RTX 3060 selected, self-test passed). Open: parallel GPU tests failed intermittently there; fix on branch `cursor/wp-e01-serialize-gpu-bringup-d5f2`, waiting for a test run on the 3060 PC |
| Cloud agent `a0ba` | WP-C01 | `assets/blocks.toml` + `engine/crates/voxel-blocks`; branch `cursor/wp-c01-blocks-table-a0ba` |
| Cloud agent `18b3` | WP-T01 | `tools/voxelize/` + `.vmodel` v1 encoding in DATA.md; branch `cursor/wp-t01-voxelize-stub-18b3` |
| Cloud agent `1fc1` | WP-N01 | `server/vxmp_server/` + byte-exact handshake in PACKET_DESIGN.md; branch `cursor/wp-n01-python-tcp-hello-1fc1`; next is WP-N01b |
| Cloud agent `198d` | WP-E02 | `voxel-bricks`; PR #15 `cursor/wp-e02-voxel-bricks-198d` |
| Cloud agent `d5f2` | WP-E01 | **Merged** `edc3cc5`. Owner 3060 check **passed** 2026-12-11 |
| Cloud agent `a0ba` | WP-C01 | **Merged** `b1a0fa4` |
| Cloud agent `18b3` | WP-T01 | **Merged** `fac0f62` |
| Cloud agent `1fc1` | WP-N01 | **Merged** `8d31a9e`; next N01b / N03 |
| Cloud agent `8464` | CI | **Merged** `b87f2b4` (`.github/workflows/ci.yml`) |
| _(PR #12)_ | D27 unique usernames | **Merged** `a534597` — server `USERNAME_TAKEN`; client rename = WP-U05 |
| _(walkable in flight)_ | E04, E12, N03, … | Claim here when starting; cite E02 API after #15 merges |

## Do not

- Start G* before E06 + C02 + U01 (walkable I01 is allowed first without C02/U01)  
- Shrink `homestead_01` envelope below **1280²**  
- Introduce Bevy/Unity as the product stack  
- Edit `.github/` unless you own the CI package  
