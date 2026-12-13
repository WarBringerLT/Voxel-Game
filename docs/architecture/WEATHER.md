# Weather (rain, storm, snow, wet ground, snow cover)

Contract for the weather and how it reaches the screen. Code: crate
[`engine/crates/voxel-weather`](../../engine/crates/voxel-weather/src/lib.rs)
(pure Rust, serde, no GPU), game glue `game/src/weather.rs` (save, launch
arguments, light-rig modifier, HUD text), rendering in `voxel-march`
(`shaders/march.wgsl`, `src/precip.rs`, `shaders/precip.wgsl`). Built on the
game clock: [GAME_TIME.md](GAME_TIME.md). Decision row: `AI/DECISIONS.md` D43.

## Model (`voxel_weather::Weather`)

* **Time.** `update(&clock)` advances to `clock.elapsed_game_seconds()` in
  steps of at most 10 game minutes, so a time skip (`add_days`, a high time
  scale) gives the same weather as playing through. Calendar jumps
  (`set_date`, `--date`) are not time passing: they only change the month
  used for the next events and the temperature.
* **Events.** A chain of events, each `{kind, start, end, intensity, wind}`.
  The next event is rolled from the save's seed and its index
  (deterministic), with `month_odds(month)`; the current kind is 1.6× likelier
  to repeat. Durations: clear 4–12 h, cloudy 3–9 h, rain 2–6 h, storm
  1.5–4 h, snow 3–8 h. Events blend over **45 game minutes**; precipitation
  also breathes ±25 % over ~40 minutes (showers).

  | Months | clear | cloudy | rain | storm | snow |
  |---|---|---|---|---|---|
  | Dec–Feb | .25 | .30 | .12 | .03 | .30 |
  | Mar | .25 | .30 | .30 | .05 | .10 |
  | Apr–May | .30 | .28 | .35 | .07 | 0 |
  | Jun–Aug | .50 | .25 | .17 | .08 | 0 |
  | Sep–Oct | .30 | .30 | .32 | .08 | 0 |
  | Nov | .25 | .30 | .30 | .07 | .08 |

* **Temperature** `temperature_at(seed, calendar_s, cloud)`: seasonal curve
  8.5 − 9 cos(…) °C (≈ −0.5 °C mean mid January, ≈ 17.5 °C mid July), a
  day / night swing of ±4.5 °C (max 15:00, damped 60 % by cloud), a smooth
  per-day anomaly ±3 °C, minus 1.5 °C × precipitation.
* **Rain or snow.** Precipitation is all snow at ≤ 0 °C, all rain at
  ≥ 2.5 °C, mixed between, and can only be snow in **Nov–Mar**
  (`snow_months`). Forced events (dev API) keep their type.
* **Ground.** Wetness 0..1: +1.5/h × rain, + melt water; dries
  0.05/h + 0.3/h × sun + 0.01/h/°C (not while raining; slower under snow).
  Snow depth (cm, cap 60): +1.8 cm/h × snowfall at ≤ 1.5 °C; melts
  0.12 cm/h/°C above 0, + rain, + sun. Visible cover = 1 − e^(−depth/3 cm).
* **Sample** `sample(&clock) -> WeatherSample { kind, cloud, rain, snow,
  wind, temperature_c, wetness, snow_depth_cm }`, `snow_cover()`.
* **Forecast** `forecast_hours(&clock, n)` and `forecast_days(&clock, n)`
  (kind, min / max °C, rain / snow hours, snow depth at day end) simulate a
  copy, so the forecast is exactly what will happen unless the dev API or a
  calendar jump intervenes.

### Dev API (F8 menu)

| Call | Effect |
|---|---|
| `set_weather(kind, intensity)` | Switch now, no ramp; holds 6 game h, then the chain resumes |
| `set_weather_for(kind, intensity, hours)` | Same, for `hours` |
| `clear()` | Clear sky now (ground state kept) |
| `set_snow_depth_cm(cm)`, `set_wetness(x)` | Ground state |
| `set_locked(bool)` | Hold the current event (not saved) |
| `current_event()`, `forecast_days(..)` | Read |

## Game

* `WalkablePlay::weather` (`game/src/session.rs`) next to the clock; updated
  right after `clock.advance` each sim step; `PlaySnapshot::weather` carries a
  `WeatherSample`.
* Saved as `weather.json` in `profile::save_dir()` with `clock.json` (every
  60 s, and when play ends). New Game: fresh seed, starts with a few hours of
  clear sky, dry ground. Test runs never write it (same rule as the clock;
  any weather launch argument also turns saving off).
* **No mechanics read the weather** (vehicle speeds, growth untouched).
* HUD: a small panel left of the clock: icon (sun / moon, cloud, rain,
  lightning, snow), temperature and kind.

| Argument | Effect |
|---|---|
| `--weather clear\|cloudy\|rain\|storm\|snow` | Force and hold for the run |
| `--snow-depth CM` | Snow on the ground (0–60) |
| `--wetness X` | Ground wetness (0–1) |

## Rendering

* **Light rig** (`weather::lighting`, on top of `daylight::lighting_for`):
  cloud cover (smoothstep 0.3 → 1) cuts the key light by up to 88 % (fewer,
  fainter shadows), greys the sky and the fill (keeping 30 % of the hue so
  night stays blue), returns some lost light as diffuse fill, raises
  exposure up to 20 %. Rain / snow pull haze in (start 120 cubes, ~95 % at
  3500 cubes in rain, 2200 in snow). Lying snow brightens the ground bounce.
  Vehicles use the same rig.
* **Marcher uniforms** (`FrameUniforms` 304 → **336** bytes):
  `weather = (snow_cover, wetness, cloud, rain)`,
  `weather_anim = (cloud drift x, z, seconds, 0)`.
* **Sky:** a cloud layer (3 octaves of value noise on a flat projection,
  drifting with the wind) whose cover follows `cloud`; it hides the sun disk.
* **Snow on surfaces** (`snow_amount` in `shade()`, near and far paths):
  only faces with shading normal y > 0.5, only when the hit is within a few
  cubes of the **top of its brick column** (`column_top`), so nothing under
  roofs or tree crowns; patches from two noise octaves (fine one faded with
  distance) thresholded by the cover. No extra rays.
* **Wet surfaces:** albedo × (1 − 0.4 wet), less on walls; up faces get a
  Fresnel reflection of the (cloudless) sky and a tight sun glint, stronger
  in puddles from a low-frequency noise mask.
* Under a key dimmer than 0.12 (sum of RGB) the shadow ray is skipped.
* **Particles** (`precip.rs`): one instanced quad per particle, no vertex
  buffers, 20 000 rain streaks / 14 000 flakes at intensity 1, in a box of
  800 cubes (≈ 20 m) around the eye, world-fixed (wrapped drift offsets
  computed in f64 on the CPU). Rain streaks follow fall + wind velocity,
  ≥ 1 px wide with alpha fading by pixel footprint; flakes flutter. Drawn
  after the vehicles into the march target with the march's reverse-Z depth
  (`Greater`, no depth write, alpha blend); particles below the top of their
  brick column are dropped (shelter). Nothing is drawn when nothing falls.

## Not done / open

* Rain shows inside the tractor cab (the cab is a raster mesh; the column
  test does not see it).
* Snow on crop tops in winter fields (the test map keeps crops all year).
* No puddle geometry, splashes, wet vehicles, thunder or sound.
* Seen only on software Vulkan (lavapipe); tune densities on the 3060.
