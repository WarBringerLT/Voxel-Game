# Handoff

## Current

- **`main`** tip: Stage 0 + E01 + C01 + T01 + N01 + CI (see `git log origin/main`).
- Branch: `cursor/wp-e04-window-threads-ffbb` — **WP-E04** window + threads + present + hooks.
- Depends on WP-E01 serialise bring-up (`cursor/wp-e01-serialize-gpu-bringup-d5f2` / PR #11) when not yet on `main`.

## Read first (new agents)

1. [STAGE1_ASTAR_HANDOFF.md](STAGE1_ASTAR_HANDOFF.md)  
2. [../docs/STAGE1_VERTICAL_SLICE.md](../docs/STAGE1_VERTICAL_SLICE.md)  
3. [USER_REQUIREMENTS.md](USER_REQUIREMENTS.md) · [DECISIONS.md](DECISIONS.md)  
4. Claim a WP in the table below before coding.

## Claims

| Agent / human | WP | Notes |
|---|---|---|
| Cloud agent `d5f2` | WP-E01 | Merged `edc3cc5`. Serialise bring-up fix: PR #11 / `cursor/wp-e01-serialize-gpu-bringup-d5f2` |
| Cloud agent (this) | WP-E04 | Window + threads + present + input + hooks; branch `cursor/wp-e04-window-threads-ffbb` |
| Cloud agent `a0ba` | WP-C01 | merged |
| Cloud agent `18b3` | WP-T01 | merged |
| Cloud agent `1fc1` | WP-N01 | merged; next N01b / N03 |

## Do not

- Start G* before E06 + C02 + U01  
- Shrink `homestead_01` envelope below **1280²**  
- Introduce Bevy/Unity as the product stack  
- Call `wgpu::Instance::new` / `enumerate_adapters` outside `voxel_engine::gpu`
