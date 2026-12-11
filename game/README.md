# game/

Crate `voxel_game`: the game executable (`target/release/voxel_game.exe`). Farming-sim app: menus, splash, A★ loop, delta saves, client net for coop.

Stack: Rust, depends on `engine/` (wgpu). Contracts: `docs/ux/*`, `docs/gameplay/*`, `docs/multiplayer/*`. Packages: `WP-U*`, `WP-G*`, `WP-V*`, `WP-N03+`.

## Splash → Main Menu (WP-U01)

Default boot stays in one process **and one winit EventLoop**: short splash → **Main Menu** (English) → New Game / Continue switches into walkable without recreating the loop (`game/src/session.rs`). A second `EventLoop` per process is impossible on winit and was the menu→Continue crash.

| Entry | Action |
|---|---|
| **New Game** | Opens the walkable test build (WP-I01) until homestead New Game (WP-G01) |
| **Continue** | Same walkable stub (newest-save not implemented yet) |
| **Load Save** | Stub |
| **Multiplayer** | Stub |
| **Settings** | Stub |
| **Quit** | Exit |

Navigate with **Up/Down** (or **W/S**) + **Enter**, or click. **Escape** / Quit exits. Timed/frame-limited runs skip the splash so CI captures the menu.

```
voxel_game [OPTIONS]
```

| Option | Effect |
|---|---|
| *(default)* | Splash → Main Menu |
| `--walkable` | Skip menu; walkable map + player + marcher + F3 overlay (WP-I01) |
| `--march-smoke` | Tiny fly-cam slab (WP-E06 regression only) |
| `--debris-smoke` | Cut ~1k leave-world debris over a slab (WP-E09) |
| `--frames <N>` | Present N frames, then exit 0 |
| `--seconds <N>` | Run N wall-clock seconds, then exit 0 |
| `--width` / `--height` | Window size (default 1920×1080) |
| `--adapter <TEXT>` | Only consider adapters whose name contains TEXT |
| `--require-nvidia` | Exit 1 unless a discrete NVIDIA GPU is selected |
| `--no-vsync` | Prefer Mailbox/Immediate when available |
| `--stats <PATH>` | Write frame-time summary on exit |
| `--capture <PATH>` | Write one presented frame as PPM (needs `--frames` or `--seconds`) |
| `--demo-input` | Script look-down + short WASD / jump / F3 (stays on walkable pad) |

Exit codes: 0 OK, 1 GPU/runtime failure, 2 bad arguments. Set `RUST_LOG=debug` for more log detail.

### Walkable controls (`--walkable` or New Game)

Window title `Voxel-Game (walkable)`. Click to capture the mouse; **WASD** move, **Shift** sprint, **Space** jump, mouse look. **F3** toggles the perf panel; **F4** ray-step heatmap; **F5** cycles shadow technique (Cascades / Ray taps stub / Off — WP-E10). `--shadow cascades|ray-taps|off` sets the start technique. **Escape** releases capture, **Escape** again (or close) exits.

Spawn feet at voxel `(0, 1, −20)` facing north (+Z): flat ground, hill, stairs, wall, overhang.

### Owner PC / CI smoke

```
# Main Menu present smoke (CI default path)
voxel_game --frames 60 --width 800 --height 600 --capture out.ppm --stats stats.txt

# Walkable smoke
voxel_game --walkable --require-nvidia --seconds 3 --demo-input --capture out.ppm --stats stats.txt
```

On Linux without a display: `xvfb-run -a voxel_game --frames 60 …`.

Homestead fixture is WP-C02; full settings pages are WP-U02.
