# game/

Crate `voxel_game`: the game executable (`target/release/voxel_game.exe`). Farming-sim app: menus, splash, A★ loop, delta saves, client net for coop.

Stack: Rust, depends on `engine/` (wgpu). Contracts: `docs/ux/*`, `docs/gameplay/*`, `docs/multiplayer/*`. Packages: `WP-U*`, `WP-G*`, `WP-V*`, `WP-N03+`.

**Portable data:** everything the game writes (saves, `settings.json`, `profile.json`, world cache, `map_templates/`, `multiplayer_cache/`) lives in `game_data/` next to the executable, created on first run. `VOXEL_GAME_DATA=<dir>` overrides the location. Migration from the old `%APPDATA%` folder: [docs/ux/SAVES.md](../docs/ux/SAVES.md#migration).

## Splash → Main Menu (WP-U01)

Default boot stays in one process **and one winit EventLoop**: short splash → **Main Menu** (English) → New Game / Continue switches into walkable without recreating the loop (`game/src/session.rs`). A second `EventLoop` per process is impossible on winit and was the menu→Continue crash.

| Entry | Action |
|---|---|
| **New Game** | Opens the walkable test build (WP-I01) until homestead New Game (WP-G01) |
| **Continue** | Same walkable stub (newest-save not implemented yet) |
| **Load Save** | Stub |
| **Multiplayer** | Stub |
| **Settings** | Video, LOD, Audio, and Controls. Changes apply immediately. Sliders apply on release. |
| **Changelog** | Update list panel; auto-opens once per update. See [docs/ux/INGAME_CHANGELOG.md](../docs/ux/INGAME_CHANGELOG.md) |
| **Quit** | Exit |

Navigate with **Up/Down** (or **W/S**) + **Enter**, or click. **Escape** / Quit exits. Timed/frame-limited runs skip the splash so CI captures the menu. The menu photo is `assets/ui/main_menu.jpg`, cover-scaled to the window.

```
voxel_game [OPTIONS]
```

| Option | Effect |
|---|---|
| `--production-mode <devbuild\|production>` | Release mode. Default `devbuild` (everything below acts). In `production` every dev/test argument is **silently ignored together with its value** (no captures, no shot dirs, no statics set), only `-h/--help` and `--production-mode` act, and F8 / the developer menu / guest dev access are gated off. Invalid value exits 2. |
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
| `--ui-screen` | `menu`, `settings-video`, `settings-audio`, `settings-controls`, `settings-rebind`, `pause`, `shop-seeds`, `shop-tractors`, `shop-attachments`, or `dev-menu` for captures |
| `--dev-menu` | Open the F8 developer menu as soon as play starts (implies `--walkable`) |
| `--dev-tab <TAB>` | Developer menu tab for `--dev-menu` / `--ui-screen dev-menu`: `time` (default), `vehicles`, `teleport`, `misc`, `weather` |
| `--regen-map` | Regenerate the farm instead of loading the stored one (it also rebuilds by itself when the generator or block table changed) |
| `--test-map` | Build only the small landmarks region (spawn yard, tractor, silo, garage, a road) in seconds; never stored. For quick visual checks |
| `--play-shots <DIR>` | After loading, a scripted tour writes PPM shots to DIR (spawn, each implement folded / unfolded, hitching and unfolding the plough, ploughing, sowing and fertilizing a strip, the worked strip) and exits. Works on software Vulkan |
| `--tractor-shots <DIR>` | Parks each new tractor (utility, mower, field) and writes PPM shots, including the mower tractor's front hitch. Implies `--walkable`. Does not change the map. |
| `--far-lod on\|off` | Both far LODs (brick boxes + field proxy) for this run |
| `--brick-lod on\|off` / `--field-proxy on\|off` | One far LOD at a time |
| `--far-lod-distance <0.5–2>` / `--lod-distance <0.5–2>` / `--render-distance <0.5–2>` / `--render-scale <0.5–1>` | Same as the settings sliders (`--render-distance` sets the **View distance** scale: clip, GPU budget and land together) |
| `--view-distance <V>` | `auto` \| `near` \| `normal` \| `mid` \| `far` \| `very-far` \| `extreme`: the distance preset (resets the View distance scale to 100 %) |
| `--lod-tint` | Tint pixels by LOD (blue 2×, green 4×, orange brick boxes, magenta field proxy) |
| `--no-overlay` | Hide the F3 panel |
| `--camera dx,dy,dz,yaw,pitch` | Free camera, meters from the spawn feet, degrees (implies `--walkable`) |
| `--lod-shots <DIR>` (+ `--lod-views`, `--lod-configs`) | Far-LOD A/B tour: PPM + `lod_report.txt` timings, then exit (implies `--walkable`) |
| `--time HH:MM` | Start the game clock at this time of day (sunrise 05:00, sunset 21:00) |
| `--date YYYY-MM-DD` | Start on this date (year 2026+, month 1–12, **day 1–3**) |
| `--time-scale <X>` | Clock speed multiplier, test only (0 freezes; 1 = 40 real min per game day) |
| `--skip-days <N>` | Skip N game days forward after loading; counts as played time, so crops grow (test only, never saved) |
| `--weather clear\|cloudy\|rain\|storm\|snow` | Force and hold this weather for the run (test only, never saved) |
| `--snow-depth <CM>` | Snow lying on the ground, 0–60 cm (test only, never saved) |
| `--wetness <X>` | Ground wetness 0–1 (test only, never saved) |

Exit codes: 0 OK, 1 GPU/runtime failure, 2 bad arguments. Set `RUST_LOG=debug` for more log detail.

### Walkable controls (`--walkable` or New Game)

Play HUD: nickname and money at the top left; game date and time at the top right (`08:00` over `1 Jun 2026 · Summer`) with a weather panel beside it; a rounded compass at the top (Settings → Video can turn it off) with tick marks, heading, and marks for the tractor and implements; field crop, stage `n of m`, fertilized state and grow estimate when you look at or stand on a field.

After the map loads, the window focuses and the mouse locks for interactive play. Unattended `--frames`, `--seconds`, `--capture`, and `--demo-input` runs do not lock the real mouse. **WASD** move, **Shift** sprint, **Space** jump, mouse look. **F3** toggles the perf panel (on by default); **F4** ray-step heatmap; **F5** cycles shadow technique. **F8** opens the developer menu (below). **Escape** opens pause and frees the mouse; **Escape** again resumes. A second Escape does not quit.

**Map.** A minimap (bottom right) turns with you and shows the tractor and the plot you stand on. **M** opens the full top-down map: every field is numbered with its size (ha, then a and m² when zoomed in); mouse wheel zooms about the cursor, drag pans, click selects a plot (side panel: crop, stage, ha / a / m²). **M** or **Escape** closes it.

**Tractor.** Walk up to it, look at it and press **F**. **E** starts / stops the engine. **W** accelerates; **S** brakes gently, then reverses once stopped (W brakes while rolling back); **A / D** steer (less lock at speed); **Space** brakes hard. **V** switches the cab view and the chase camera; mouse looks around. **F** gets out (slow down first). HUD: speedometer (km/h), tachometer with gear (F / N / R), fuel gauge with litres and a low-fuel warning; an empty tank stops the engine (fuel stations come later). All keys are rebindable under Settings → Controls.

**Implements.** The machinery park east of the barn holds a 6-furrow semi-mounted **plough** (4.0 m), a trailed **seed drill** (4.0 m, wings fold to 3.0 m) and a trailed **fertilizer sprayer** (8.0 m boom). Reverse the tractor's drawbar up to an implement's drawbar eye (the HUD counts down the distance from ~6 m) and press **H** to attach; **H** again detaches when stopped. **X** folds / unfolds (plough 4 s, drill 3.5 s, sprayer 5 s, animated). Implements trail on their own wheels and swing in behind on turns. Weight slows the tractor: folded caps are 25 / 25 / 30 km/h, unfolded working caps 12 / 15 / 18 km/h, and the plough's draft drags hardest. Only an unfolded implement pulled forward works the ground under it: plough → furrowed soil with clods (any field, standing crops too), seed drill → seedbed with drill rows (ploughed or cultivated soil only), sprayer → fertilized soil (dark, with granules). The bottom-right panel shows the hitched implement, its state, width, speed limit and the area worked. With the seed drill attached, **G** picks the seed (wheat, carrots, potatoes, grass, sugarcane, sunflowers); each sown column takes that crop, so one field can carry several crops side by side. Stock fields start with a single crop each. **H**, **X** and **G** are rebindable.

**Game time.** A game day lasts 40 real minutes: 05:00–21:00 (sunrise, day, sunset) takes 25 minutes, the night 15. Months have 3 days (36-day year). New Game starts on 1 Jun 2026 at 08:00; Continue picks up the saved date (`clock.json` beside the wallet, written every minute and when you leave play). The pause menu stops the clock. The sun, sky and light follow the clock: warm sunrise and sunset, the golden-hour look at about 18:10, a dark-blue moonlit night. See `docs/architecture/GAME_TIME.md`.

**Developer menu (F8).** In **dev builds** (the default; `--production-mode production` gates it off — F8, `--dev-menu` and guest dev access all become no-ops), opened only by **F8** (rebindable: Settings → Controls → Developer Menu). Tabs: **Time & date** (skip +1 h / +6 h / +1 day / +1 month / next morning, skip to 06/08/12/18/21/00, set time and date, speed ×1 / ×10 / ×60 / ×600, pause time), **Vehicles** (spawn any tractor or implement in front of you, recover the farm tractor, bring an implement to you, despawn spawned machines), **Teleport** (spawn, shops, every field plot, the plot selected on the map, an X / Z stepper), **Money & misc** (+£1k / £10k / £100k, perf overlay, LOD tint) and **Weather** (clear / cloudy / rain / storm / snow at light or heavy, snow depth 0 / 10 / 30 cm, dry / soaked ground, hold, 3-day forecast). Mouse or Up/Down, Left/Right, Enter; Tab or 1–5 switch tabs; F8 or Escape closes. The world and the clock keep running while it is open. Details: `docs/ux/DEV_MENU.md`.

**World cache.** The first New Game generates the farm (multithreaded) and stores it in `game_data/world_cache/walkable_test_01.vxw` (created next to the exe on first run; set `VOXEL_WORLD_CACHE` to move it). Later starts load it in seconds. Delete the file or pass `--regen-map` for a fresh farm.

**Render Scale** (Settings → Video, 50–100 %) traces the voxel world at a fraction of the window resolution and upscales with a light sharpen — the biggest GPU knob.

The farm is about 304 × 203 m (`walkable_test_01`); you spawn in the south-east farmyard facing north. Walk up to a roadside shop and press **F** to buy seeds and fertilizer, tractors, or vehicle attachments. The notice-board catalog shows the price; Confirm spends the wallet, and the top-left money HUD updates. Escape cancels a pending confirm, then closes the shop. Prices are placeholders: seed bags £40–£60, fertilizer £35, utility / mower / mid / field tractors £8,500 / £9,200 / £12,000 / £22,000, attachments £1,600–£2,400. Bought tractors and attachments keep the current tractor look and park on that shop's apron.

### Launch arguments for quick tests (people and AI agents)

Settings overrides apply to **this run only** and are never written to
`settings.json` (any override, `--camera` or `--lod-shots` turns saving off,
logged once as `settings not saved`). The game clock follows the same rule:
`--time`, `--date` and `--time-scale` (and every override, shot tour or
`--frames` / `--seconds` run) never write `clock.json`, and the weather
arguments (`--weather`, `--snow-depth`, `--wetness`) turn off writing
`weather.json`, `clock.json` and `settings.json`. All runs below end on their own.

| Goal | Command |
|---|---|
| Fast map (seconds), 640×360, no vsync | `voxel_game --walkable --test-map --no-vsync --width 640 --height 360 --seconds 20 --stats st.txt` |
| A/B far LOD on vs off | same + `--far-lod off` (or `on`), compare `frame_ms avg` in `st.txt` |
| See which LOD draws what | `--lod-tint` (blue 2×, green 4×, orange brick boxes, magenta field proxy) |
| Look from somewhere else | `--camera 0,25,0,-45,-10` = 25 m above spawn, facing north-west, 10° down. Axes: +X east, +Y up, +Z north; yaw 0 north, 90 east |
| Full A/B tour with shots + timings | `voxel_game --test-map --no-vsync --width 640 --height 360 --lod-shots out/` → `out/<view>_<config>.ppm`, `out/lod_report.txt` |
| Shorter tour | add `--lod-views rise_25m,aerial_70m --lod-configs off,both,tint` |
| Look at a time of day | `voxel_game --test-map --no-vsync --width 960 --height 540 --time 21:00 --lod-shots out/ --lod-views eye_north --lod-configs both` (shot tours freeze the clock unless `--time-scale` is given) |
| Look at weather | `voxel_game --test-map --no-vsync --width 960 --height 540 --date 2027-01-2 --time 11:00 --weather snow --snow-depth 15 --lod-shots out/ --lod-views eye_north --lod-configs both` |
| Watch a day pass fast | `voxel_game --walkable --test-map --time 04:30 --time-scale 60` (one game day ≈ 40 s) |
| Settings tab screenshot | `voxel_game --frames 60 --width 1280 --height 720 --ui-screen settings-lod --capture lod.ppm` |
| Changelog panel screenshot | `voxel_game --frames 60 --width 1280 --height 720 --ui-screen changelog --capture changelog.ppm` |
| Developer menu screenshot | `voxel_game --test-map --width 800 --height 600 --ui-screen dev-menu --dev-tab vehicles --seconds 80 --capture dev.ppm` |

Tour views (offsets from spawn): `eye_north`, `eye_west` (standing), `rise_25m`
(25 m up, NW), `aerial_70m` (70 m up, 20 m south), and four views of the
tutorial hay field beside the driveway for field-edge checks: `field_edge_side`
(low, along the road), `field_edge_face` (facing the road-side edge),
`field_edge_road` (south edge 12–15 m away, the 2× ring) and `field_edge_rise`
(6 m up). Configs: `off`, `boxes`,
`proxy`, `both`, `tint`. On software Vulkan (lavapipe, Linux CI) a full tour
takes ~5 min with `--test-map`; frame times are only comparable within one
run. Captures are PPM; convert with any image tool.

### Owner PC / CI smoke

```
# Main Menu present smoke (CI default path)
voxel_game --frames 60 --width 800 --height 600 --capture out.ppm --stats stats.txt

# Walkable smoke
voxel_game --walkable --require-nvidia --seconds 3 --demo-input --capture out.ppm --stats stats.txt
```

On Linux without a display: `xvfb-run -a voxel_game --frames 60 …`.

Homestead fixture is WP-C02; full settings pages are WP-U02.
