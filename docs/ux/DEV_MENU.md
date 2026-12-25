# Developer menu (F8)

A testing overlay for the owner and agents: skip time, spawn and recover machines, teleport, add money, flip debug views. Code: `game/src/dev_menu.rs` (a child module of `game/src/session.rs`, so it can reach the play session). Decision row: `AI/DECISIONS.md` D45.

## Opening it

| | |
|---|---|
| Key | **F8** (`BindAction::DevMenu`, "Developer Menu" on Settings → Controls, rebindable) |
| Close | **F8** again or **Escape** (Escape does not also open pause) |
| Builds | **Dev builds** (the default) only. `voxel_game --production-mode production` gates F8 off entirely — the key is a no-op, `--dev-menu`/`--ui-screen dev-menu` are ignored with their values, and multiplayer guest dev access is refused (host never grants, guest never accepts). Nothing else opens the menu in a dev build either: no other key, menu entry or chord. Option reference: [game/README.md](../../game/README.md) |
| Launch | `--dev-menu` opens it as soon as play starts (implies `--walkable`); `--dev-tab time\|vehicles\|teleport\|misc\|weather` picks the tab |
| Capture | `--ui-screen dev-menu [--dev-tab …] --capture out.ppm --seconds 80` captures it about 2 s after the map shows |

F8 works on foot and while driving, but not while the pause menu or a shop is open. Opening it closes the full map and frees the mouse (like the map and shop screens). The world, the vehicles and the game clock **keep running** under it; use "Pause time" on the Time tab to stop the clock. While it is open, walking, driving input, F (interact) and M (map) are ignored; F3 / F4 / F5 still work.

## Controls inside the menu

| Input | Does |
|---|---|
| Mouse | Hover highlights, click runs a button; click a tab; wheel scrolls long tabs |
| Tab / Shift+Tab, 1–5 | Next / previous tab, or jump to a tab |
| Up / Down (or W / S) | Previous / next row with buttons (scrolls to keep it in view) |
| Left / Right | Previous / next button in the row |
| Enter / Space | Run the selected button |

The line under the title shows the date, time, season, clock speed, paused flag and the monotonic "played game days" counter (what growth uses). The status line at the bottom shows what the last button did. Actions apply at once and are not undone.

## Tabs

### 1. Time & date

Everything goes through the `GameClock` API (`docs/architecture/GAME_TIME.md`).

| Row | Buttons | Clock call |
|---|---|---|
| Skip | +1 hour, +6 hours, +1 day, +1 month, Next morning 06:00 | `add_hours` / `add_days` / `add_months`; next morning = `add_minutes` up to the next 06:00 |
| Skip to | 06:00, 08:00, 12:00, 18:00, 21:00, 00:00 | `add_minutes` forward to the **next** occurrence (a full day when it is that time now) |
| Time HH:MM | ±1 h, ±10 min, ±1 min (wrap round the day), Apply time | `set_time_of_day` |
| Date D Mon YYYY | Day ±, Month ±, Year ± (day 1–3 and month wrap, year ≥ 2026), Apply date, Now | `set_date` (keeps the time); Now resets both drafts to the clock |
| Speed | ×1, ×10, ×60, ×600 (current one highlighted) | `set_time_scale` |
| Time | Pause time / Resume time | `set_paused` |

**Skips count as played time** (growth sees them through `game_days_elapsed`); **Set time / Set date are calendar jumps** and do not. Speed and pause are not saved (same as `--time-scale`).

### 2. Vehicles

| Row | Does |
|---|---|
| Tractors | Spawns each catalog tractor (Mid, Mid Compact 95, Mid Pro 180, Classic 65 Open, Titan 4WD 320) in front of you; walk up and press F to drive it |
| Implements | Spawns each implement (plough, seed drill, fertilizer sprayer, front mower, grass collector, grass trailer) in front of you |
| Farm tractor | "Upright + bring to me": the drivable tractor is put upright, stopped, in front of you (engine and fuel kept). While driving it reads "Put upright here" and rights it in place. Hitched implements are unhitched where they stand first, so nothing is dragged across the map |
| Bring implement | One button per implement in the world (numbered when there are several of a kind): moves it, folded and unhitched, in front of you |
| Spawned N | "Despawn all spawned": removes every machine spawned from this menu. Farm and shop machines stay |

Machinery model: the farm has **one drivable tractor** (`Machinery::tractor`). Extra tractors (shop purchases and dev spawns) are parked models that are drawn and solid but cannot be driven, so a spawned tractor is a parked one. Implements are a list, so spawned implements are full instances: they hitch, fold and work fields like the barn ones. Dev spawns are marked (`Implement::dev_spawned`, `Machinery::dev_tractors`) and never saved (machinery is not saved yet anyway).

**Placement.** The spot is 7 m ahead of you on foot, 13 m ahead of the tractor's rear axle while driving, and the machine stands side-on to you. A 3 × 5 grid of columns over a 5 m × 10 m footprint is searched for ground near your height (climbing out of a bank or dropping onto the ground below, up to 15 m), and the machine rests one cube above the **highest** of them, so no wheel or body starts inside terrain. When any column has no ground in reach (a wall, a hole, outside the loaded map), nothing spawns and the status line says so.

### 3. Teleport

| Row | Target |
|---|---|
| Spawn area | The farmyard spawn |
| Shops | The door apron of each roadside shop (seeds and fertilizer, tractors, attachments) |
| Field plots | Every numbered plot from the map meta (`MapData::plots`), at its area-weighted centre |
| Map marker | The plot selected on the full map (click a plot with **M** open); otherwise a hint |
| X (east) / Z (north) | Coordinate target in metres, stepped by ±1 / ±10 / ±100 m; starts at your position |
| Go | Teleport to X / Z; Use my position |

You land on the top solid cube of the target column (keeping your heading). If you were driving, you get out first; the tractor stays. A target with no ground (outside the loaded map, e.g. most plots with `--test-map`) is refused. There is no typed coordinate box (the UI has no text field yet); the stepper covers the farm in a few clicks.

### 4. Money & misc

| Row | Does |
|---|---|
| Wallet | +£1,000 / +£10,000 / +£100,000 through `profile::add_money` (saved to `wallet.json`, the HUD updates) |
| Perf overlay (F3) | Same as F3 |
| LOD debug tint | Same as Settings → LOD → LOD Debug Tint (saved like the setting) |
| Particles | Toggle field-work particles |
| Residue slabs | Show or hide residue. The saved byte stays |
| Paint / clear | Kind (grass, hay, straw), amount 1–3, radius, paint or clear around your feet |
| Under feet | Residue byte, kind, and amount of the column you stand on |
| Counters | Live particles, spawns this frame, dirty residue bricks, last restamp ms |

Fly / noclip is **not** offered: the player controller has no fly mode, so it is skipped rather than faked.

### 5. Weather

Drives `play.weather` through the `voxel_weather::Weather` dev API (`docs/architecture/WEATHER.md`). Code: `weather_rows` / `apply_weather_action` at the bottom of `dev_menu.rs` (buttons carry `DevAction::Weather(id)`).

| Row | Controls |
|---|---|
| Now | Current sample: kind, temperature, cloud / rain / snow %, ground wetness and snow depth, "held" when locked |
| Clear / Cloudy / Rain / Storm / Snow | Clear: `clear()`. Others: Light (intensity 0.35) / Heavy (1.0) via `set_weather(kind, intensity)`; lasts 6 game hours, then the natural chain resumes. Forced rain stays rain and snow stays snow whatever the temperature |
| Snow depth | 0 / 10 / 30 cm (`set_snow_depth_cm`) |
| Wetness | Dry / Soaked (`set_wetness` 0 / 1) |
| Hold current weather | `set_locked` toggle (not saved): the current event never ends |
| Forecast | Today and the next two days from `forecast_days(clock, 3)`: kind, min–max °C, rain / snow hours, snow lying |

Dev changes are saved with `weather.json` like natural weather (unless the run is a test run that never saves).

## Extending it

Each tab is a `Vec<DevRow>` rebuilt every tick while the menu is open (`build_rows`). A row is a heading, an info line, or a label with `DevButton`s; each button carries a `DevAction`. `layout` places rows and wraps buttons (shared by drawing and mouse hits), long tabs scroll. To add a control: a `DevAction` variant, a button in the tab's row builder, and its arm in `apply` (time actions go through `apply_time_action`, which only uses the `ClockOps` trait so tests can record the calls).

## Layout

The notice board fills small windows (760 × 560 at 800 × 600) and is capped at 960 × 800. Buttons wrap inside the row; tabs that are taller than the board scroll with a bar on the right. Unit tests check that the board, tabs and buttons fit at 800 × 600 and 1920 × 1080, and that the whole Time tab fits at 1080p.
