# game/

Crate `voxel_game`: the game executable (`target/release/voxel_game.exe`). Farming-sim app: menus, splash, A★ loop, delta saves, client net for coop.

Stack: Rust, depends on `engine/` (wgpu). Contracts: `docs/ux/*`, `docs/gameplay/*`, `docs/multiplayer/*`. Packages: `WP-U*`, `WP-G*`, `WP-V*`, `WP-N03+`.

## Current state (WP-E04)

`src/main.rs` opens a window through `voxel_engine::app::run`, presents a pulsing clear colour (until WP-E06), runs the locked thread model, and exits cleanly. Splash and menus are WP-U01.

```
voxel_game [OPTIONS]
```

| Option | Effect |
|---|---|
| `--frames <N>` | Present N frames, then exit 0 |
| `--seconds <N>` | Run N wall-clock seconds, then exit 0 |
| `--width` / `--height` | Window size (default 1920×1080) |
| `--adapter <TEXT>` | Only consider adapters whose name contains TEXT |
| `--require-nvidia` | Exit 1 unless a discrete NVIDIA GPU is selected |
| `--no-vsync` | Prefer Mailbox/Immediate when available |
| `--stats <PATH>` | Write frame-time summary on exit |
| `--capture <PATH>` | Write one presented frame as PPM (needs `--frames` or `--seconds`) |
| `--demo-input` | Script WASD + mouse look (no real keyboard/mouse grab) |

Exit codes: 0 OK, 1 GPU/runtime failure, 2 bad arguments. Set `RUST_LOG=debug` for more log detail.

### Interactive

A window titled `Voxel-Game` with FPS in the title bar. Click to capture the mouse; Escape releases capture, Escape again (or close) exits. WASD/mouse are read by the input layer (no player controller yet — WP-P00).

### Owner PC / CI smoke

```
voxel_game --require-nvidia --seconds 3 --demo-input --capture out.ppm --stats stats.txt
```

On Linux without a display: `xvfb-run -a … --frames 60 …`.

Gameplay source continues with WP-U01 and related claims.
