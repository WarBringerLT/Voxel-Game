# game/

Crate `voxel_game`: the game executable (`target/release/voxel_game.exe`). Farming-sim app: menus, splash, A★ loop, delta saves, client net for coop.

Stack: Rust, depends on `engine/` (wgpu). Contracts: `docs/ux/*`, `docs/gameplay/*`, `docs/multiplayer/*`. Packages: `WP-U*`, `WP-G*`, `WP-V*`, `WP-N03+`.

## Walkable test build (WP-I01)

Default run loads procedural map **`walkable_test_01`** (WP-C06), uploads bricks to the GPU, ray-marches the world (WP-E06), and runs the first-person player (WP-P00) at 60 Hz with gravity and voxel collision. The F3 performance overlay (WP-E12) is **on by default**.

```
voxel_game [OPTIONS]
```

| Option | Effect |
|---|---|
| *(default)* | Walkable map + player + marcher + F3 overlay |
| `--march-smoke` | Tiny fly-cam slab (WP-E06 regression only) |
| `--frames <N>` | Present N frames, then exit 0 |
| `--seconds <N>` | Run N wall-clock seconds, then exit 0 |
| `--width` / `--height` | Window size (default 1920×1080) |
| `--adapter <TEXT>` | Only consider adapters whose name contains TEXT |
| `--require-nvidia` | Exit 1 unless a discrete NVIDIA GPU is selected |
| `--no-vsync` | Prefer Mailbox/Immediate when available |
| `--stats <PATH>` | Write frame-time summary on exit |
| `--capture <PATH>` | Write one presented frame as PPM (needs `--frames` or `--seconds`) |
| `--demo-input` | Script WASD, look, jump, F3 tap (no mouse grab) |

Exit codes: 0 OK, 1 GPU/runtime failure, 2 bad arguments. Set `RUST_LOG=debug` for more log detail.

### Interactive

Window title `Voxel-Game (walkable)`. Click to capture the mouse; **WASD** move, **Shift** sprint, **Space** jump, mouse look. **F3** toggles the perf panel. **Escape** releases capture, **Escape** again (or close) exits.

Spawn feet at voxel `(0, 1, −20)` facing north (+Z): flat ground, hill, stairs, wall, overhang.

### Owner PC / CI smoke

```
voxel_game --require-nvidia --seconds 3 --demo-input --capture out.ppm --stats stats.txt
```

On Linux without a display: `xvfb-run -a voxel_game --frames 60 --demo-input …`.

Splash and main menu are WP-U01; homestead fixture is WP-C02.