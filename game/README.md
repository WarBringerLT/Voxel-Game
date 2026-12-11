# game/

Crate `voxel_game`: the game executable (`target/release/voxel_game.exe`). Farming-sim app: menus, splash, A★ loop, delta saves, client net for coop.

Stack: Rust, depends on `engine/` (wgpu). Contracts: `docs/ux/*`, `docs/gameplay/*`, `docs/multiplayer/*`. Packages: `WP-U*`, `WP-G*`, `WP-V*`, `WP-N03+`.

## Current state (WP-E01)

`src/main.rs` is a GPU bring-up check only. It opens the engine's wgpu device, logs every Vulkan adapter and the one selected, runs a headless self-test, and exits. There is no window, splash or menu yet (WP-E04, WP-U01).

```
voxel_game [--require-nvidia] [--adapter <TEXT>]
```

| Option | Effect |
|---|---|
| `--require-nvidia` | Exit 1 unless a discrete NVIDIA GPU is selected |
| `--adapter <TEXT>` | Only consider adapters whose name contains TEXT |

Exit codes: 0 OK, 1 GPU failure, 2 bad arguments. Set `RUST_LOG=debug` for more log detail.

Gameplay source starts with WP-U01 and related claims.
