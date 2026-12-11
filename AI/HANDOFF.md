# Handoff

## Current

- **`main`** tip includes WP-N01 server + CI (`b87f2b4` area).  
- Branch: `cursor/wp-n03-hello-client-6f8d` — Rust VXMP Hello client (`engine/crates/voxel-net`).

## Read first (new agents)

1. [STAGE1_ASTAR_HANDOFF.md](STAGE1_ASTAR_HANDOFF.md)  
2. [../docs/STAGE1_VERTICAL_SLICE.md](../docs/STAGE1_VERTICAL_SLICE.md)  
3. [USER_REQUIREMENTS.md](USER_REQUIREMENTS.md) · [DECISIONS.md](DECISIONS.md)

## Next

1. WP-N01b session crypto on server + client once Hello client is merged.  
2. Engine wave B (E02 bricks, E04 window) remains the Stage 1 critical path.  
3. When the username-taken reject reason merges on the server, add a named `RejectReason` variant in `voxel-net` (wire code TBD on that PR).

## Claims

| Agent / human | WP | Notes |
|---|---|---|
| Cloud agent `6f8d` | WP-N03 (Hello slice) | `engine/crates/voxel-net` + `vxmp_hello` CLI; branch `cursor/wp-n03-hello-client-6f8d`. Crypto / menus out of scope. |
| Cloud agent `d5f2` | WP-E01 follow-up | Serialise Vulkan bring-up; PR #11 |
| Cloud agent `1fc1` | WP-N01 | Merged; next WP-N01b |

## Do not

- Start G* before E06 + C02 + U01  
- Shrink `homestead_01` envelope below **1280²**  
- Introduce Bevy/Unity as the product stack  
- Edit `docs/WORK_PACKAGES.md` while another worker is rewriting it — pass entry text via HANDOFF/PR instead
