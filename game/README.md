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
| **Settings** | Video, Audio, and Controls. Changes apply immediately. Sliders apply on release. |
| **Quit** | Exit |

Navigate with **Up/Down** (or **W/S**) + **Enter**, or click. **Escape** / Quit exits. Timed/frame-limited runs skip the splash so CI captures the menu. The menu photo is `assets/ui/main_menu.jpg`, cover-scaled to the window.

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
| `--capture-frame <N>` | Presented frame to capture (default: 5 before `--frames`, else 60). Walkable captures after map load need a later frame. |
| `--demo-input` | Script look-down + short WASD / jump / F3 (stays on walkable pad) |
| `--ui-screen` | `menu`, `settings-video`, `settings-audio`, `settings-controls`, `settings-rebind`, or `pause` for captures |
| `--regen-map` | Regenerate the farm instead of loading the stored one (it also rebuilds by itself when the generator or block table changed) |
| `--test-map` | Build only the small landmarks region (spawn yard, tractor, silo, garage, a road) in seconds; never stored. For quick visual checks |
| `--play-shots <DIR>` | After loading, a scripted tour writes PPM shots to DIR (spawn, each implement folded / unfolded, hitching and unfolding the plough, ploughing, sowing and fertilizing a strip, the worked strip) and exits. Works on software Vulkan |

Exit codes: 0 OK, 1 GPU/runtime failure, 2 bad arguments. Set `RUST_LOG=debug` for more log detail.

### Walkable controls (`--walkable` or New Game)

Play HUD: nickname and money at the top left; a compass at the top (Settings → Video can turn it off) with marks for the tractor and implements; field crop, stage `n of m`, fertilized state and grow estimate when you look at or stand on a field.

After the map loads, the window focuses and the mouse locks for interactive play. Unattended `--frames`, `--seconds`, `--capture`, and `--demo-input` runs do not lock the real mouse. **WASD** move, **Shift** sprint, **Space** jump, mouse look. **F3** toggles the perf panel (on by default); **F4** ray-step heatmap; **F5** cycles shadow technique. **Escape** opens pause and frees the mouse; **Escape** again resumes. A second Escape does not quit.

**Map.** A minimap (bottom right) turns with you and shows the tractor and the plot you stand on. **M** opens the full top-down map: every field is numbered with its size (ha, then a and m² when zoomed in); mouse wheel zooms about the cursor, drag pans, click selects a plot (side panel: crop, stage, ha / a / m²). **M** or **Escape** closes it.

**Tractor.** Walk up to it, look at it and press **F**. **E** starts / stops the engine. **W** accelerates; **S** brakes gently, then reverses once stopped (W brakes while rolling back); **A / D** steer (less lock at speed); **Space** brakes hard. **V** switches the cab view and the chase camera; mouse looks around. **F** gets out (slow down first). HUD: speedometer (km/h), tachometer with gear (F / N / R), fuel gauge with litres and a low-fuel warning; an empty tank stops the engine (fuel stations come later). All keys are rebindable under Settings → Controls.

**Implements.** The machinery park east of the barn holds a 6-furrow semi-mounted **plough** (4.0 m), a trailed **seed drill** (4.0 m, wings fold to 3.0 m) and a trailed **fertilizer sprayer** (8.0 m boom). Reverse the tractor's drawbar up to an implement's drawbar eye (the HUD counts down the distance from ~6 m) and press **H** to attach; **H** again detaches when stopped. **X** folds / unfolds (plough 4 s, drill 3.5 s, sprayer 5 s, animated). Implements trail on their own wheels and swing in behind on turns. Weight slows the tractor: folded caps are 25 / 25 / 30 km/h, unfolded working caps 12 / 15 / 18 km/h, and the plough's draft drags hardest. Only an unfolded implement pulled forward works the ground under it: plough → furrowed soil with clods (any field, standing crops too), seed drill → seedbed with drill rows (ploughed or cultivated soil only), sprayer → fertilized soil (dark, with granules). The bottom-right panel shows the hitched implement, its state, width, speed limit and the area worked. With the seed drill attached, **G** picks the seed (wheat, carrots, potatoes, grass, sugarcane, sunflowers); each sown column takes that crop, so one field can carry several crops side by side. Stock fields start with a single crop each. **H**, **X** and **G** are rebindable.

**World cache.** The first New Game generates the farm (multithreaded) and stores it in `saves/cache/walkable_test_01.vxw` (git-ignored; set `VOXEL_WORLD_CACHE` to move it). Later starts load it in seconds. Delete the file or pass `--regen-map` for a fresh farm.

**Render Scale** (Settings → Video, 50–100 %) traces the voxel world at a fraction of the window resolution and upscales with a light sharpen — the biggest GPU knob.

The farm is 234 × 156 m (`walkable_test_01`); you spawn in the south-east farmyard facing north.

### Owner PC / CI smoke

```
# Main Menu present smoke (CI default path)
voxel_game --frames 60 --width 800 --height 600 --capture out.ppm --stats stats.txt

# Walkable smoke
voxel_game --walkable --require-nvidia --seconds 3 --demo-input --capture out.ppm --stats stats.txt
```

On Linux without a display: `xvfb-run -a voxel_game --frames 60 …`.

Homestead fixture is WP-C02; full settings pages are WP-U02.
