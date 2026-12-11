# Handoff

## Current

- **`main`** tip includes Stage 0 + map-v1 (PR #4 merged @ `18eada9`).  
- Branch: `cursor/stage1-astar-handoff-82df` — Stage 1 → A★ handoff pack.  
- Tracker: **VG-5** should go **For Review** when PR opens; **VG-4** done (merged).

## Read first (new agents)

1. [STAGE1_ASTAR_HANDOFF.md](STAGE1_ASTAR_HANDOFF.md)  
2. [../docs/STAGE1_VERTICAL_SLICE.md](../docs/STAGE1_VERTICAL_SLICE.md)  
3. [USER_REQUIREMENTS.md](USER_REQUIREMENTS.md) · [DECISIONS.md](DECISIONS.md)

## Next (after handoff PR merges)

1. Owner ack: **start Stage 1 coding** (WP-E01).  
2. First code PR: engine skeleton + wgpu NVIDIA path.  
3. Claim WPs here to avoid lane collisions.

## Claims

| Agent / human | WP | Notes |
|---|---|---|
| _(none yet)_ | | Stage 1 code not started |
| Cloud agent `d5f2` | WP-E01 | Root Cargo workspace + `engine/` GPU bring-up + thin `game/` exe; merged as `edc3cc5`. Owner's exe check passed on the 3060 PC (`build_release.bat`, then `voxel_game.exe --require-nvidia`: RTX 3060 selected, self-test passed). Open: parallel GPU tests failed intermittently there; fix on branch `cursor/wp-e01-serialize-gpu-bringup-d5f2`, waiting for a test run on the 3060 PC |
| Cloud agent `a0ba` | WP-C01 | `assets/blocks.toml` + `engine/crates/voxel-blocks`; branch `cursor/wp-c01-blocks-table-a0ba` |
| Cloud agent `18b3` | WP-T01 | `tools/voxelize/` + `.vmodel` v1 encoding in DATA.md; branch `cursor/wp-t01-voxelize-stub-18b3` |
| Cloud agent `1fc1` | WP-N01 | `server/vxmp_server/` + byte-exact handshake in PACKET_DESIGN.md; branch `cursor/wp-n01-python-tcp-hello-1fc1`; next is WP-N01b |

## Do not

- Start G* before E06 + C02 + U01  
- Shrink `homestead_01` envelope below **1280²**  
- Introduce Bevy/Unity as the product stack
