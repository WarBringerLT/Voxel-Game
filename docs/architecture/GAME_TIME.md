# Game time (calendar, clock speed, sun)

Contract for everything that depends on in-game time: day / night lighting (done), and later crop growth by season, weather, and the F8 dev menu. Code: crate [`engine/crates/voxel-time`](../../engine/crates/voxel-time/src/lib.rs) (pure Rust, no GPU), game glue in `game/src/clock.rs` (save, launch arguments, HUD text) and `game/src/daylight.rs` (light rig). Decision row: `AI/DECISIONS.md` D42.

## Calendar

| | |
|---|---|
| Year | 12 months × **3 days** = **36 days** (`DAYS_PER_MONTH`, `DAYS_PER_YEAR`) |
| Day | 24 h, minute precision on the HUD |
| Epoch | 1 Jan **2026** 00:00 (`EPOCH_YEAR`); earlier dates do not exist |
| Storage | `f64` game seconds since the epoch (exact for whole seconds far past year 100 000) |
| New save | **1 Jun 2026, 08:00** (`START_DATE`) |
| Seasons | Spring Mar–May, Summer Jun–Aug, Autumn Sep–Nov, Winter Dec–Feb (`Season::from_month`) |

`GameDate { year, month 1–12, day 1–3, hour, minute }` is the broken-down form. It prints as `1 Jun 2026 08:00`; `date_label()` / `time_label()` give the two halves.

## Clock speed

One game day takes **40 real minutes**. The rate is piecewise constant:

| Part | Game time | Real time | Rate (game s / real s) |
|---|---|---|---|
| Sunrise + day + sunset | **05:00 → 21:00** (16 h) | 25 min | `DAY_RATE` = 38.4 |
| Night | **21:00 → 05:00** (8 h) | 15 min | `NIGHT_RATE` = 32 |

Why 05:00 / 21:00: the game starts in June on an English farm, where the sun rises at about 04:45 and sets at about 21:20 (BST), so the boundaries match what a player expects in summer. Solar noon falls at 13:00, as it does under BST. It also gives a long working evening. The night runs only slightly slower per game hour than the day (32 vs 38.4), so the clock never visibly jumps at the boundary. The split is fixed all year: the sun does not change with the season (owner requirement: keep 25 / 15).

`advance(real_dt)` splits a step exactly at 05:00 / 21:00, so the result does not depend on the step size. Very large steps take whole 40-minute days in one go. `time_scale` multiplies the speed (test and dev only; 0 freezes); `paused` stops it. Neither is saved.

## Sun

`sun_position(hour_of_day) -> SunPosition { elevation, azimuth }` (radians; azimuth is a compass bearing, 0 north, π/2 east). `direction()` gives the unit vector toward the sun in world axes (+X east, +Y up, +Z north; D28).

The sun follows a fixed summer arc at 52° N (`LATITUDE_DEG`, declination 23.44°). Game time maps piecewise to the solar hour angle so the sun is on the horizon exactly at 05:00 and 21:00: daylight sweeps the above-horizon part of the arc, and night sweeps the rest.

| Time | Elevation | Azimuth |
|---|---|---|
| 05:00 | 0° | 50° (NE) |
| 07:48 | 24° | 82° |
| 08:00 (start) | 26° | 85° |
| 13:00 | **61.4°** (peak) | 180° (S) |
| 18:12 | 24° | 278° |
| 19:30 | 12° | 293° |
| 21:00 | 0° | 310° (NW) |
| 01:00 | −14.6° (lowest) | 0° (N) |

## Lighting (`game/src/daylight.rs`)

`lighting_for(&clock) -> SceneLighting` is called every frame and fed to the marcher and the vehicle pass. Every value (sun colour and strength, sky horizon / zenith, haze, ambient sky / ground, exposure) is keyed on the **sun elevation** and linearly interpolated between nine rows (−12°, −6°, −2°, 0°, 5°, 24°, 40°, 55°, 90°).

* The **24° row is the old fixed golden-hour rig** (`SceneLighting::default()`, D19), so that look comes back every evening at about **18:10**, and mirrored at about 07:50. The 08:00 start is close to it.
* Sunrise and sunset are deep warm keys. At the horizon the direct light is 0, with an orange horizon band, then violet dusk.
* Night (sun below about −9°) is a **dark-blue moonlit** rig: blue ambient strong enough that the ground, vehicles and UI stay readable, a dim cool moon key opposite the sun (about 20° high at sunset, 38° at 01:00, from the south), and exposure raised a little.
* The marcher has one directional key light. Above the horizon it is the sun. Below the horizon it is the moon, which fades in from −1° to −9°. Both are dark at the hand-over, so it never pops. The key direction never drops below 3°, and the shader also fades direct light and skips shadow rays as the key reaches the horizon, so low sun has no shadow artifacts. The sky "sun disk" draws the moon at night.

## Runtime: where the clock lives

* `WalkablePlay::clock` (`game/src/session.rs`) is the single authoritative clock of a play session.
* **Each fixed sim step** (60 Hz), while the pause menu is closed: `play.clock.advance(step.dt)`. The full map and shop screens do not stop time, and the world keeps running under them too. Time only moves the calendar and the light: no vehicle, player or physics speed reads it.
* Each `PlaySnapshot` carries a copy (`GameClock` is `Copy`) for the renderer: lighting + HUD.
* **Systems that need game time** (growth, weather, dev menu) read `play.clock` in the same sim step. For "how much time passed", use the monotonic `game_days_elapsed()` (or `elapsed_game_seconds()`), never the difference of two calendar dates: calendar jumps (`set_date_time`, `--date`) do not count as elapsed time, while `advance` and the `add_*` skips do. For "what part of the year", use `season()`, `date().month`, `day_of_year()`, `months_elapsed()`.

## Save (`game/src/clock.rs`)

`clock.json` sits in the save folder beside `wallet.json` and `inventory.json` (`profile::save_dir()`), and is serialized with serde:

```json
{ "seconds": 1324800.0, "elapsed": 0.0 }
```

* **New Game** starts a fresh clock at `START_DATE`. **Continue** loads `clock.json`; when it is missing or invalid, Continue also starts at `START_DATE`. Bad values are repaired by `sanitized()`.
* The clock is written every 60 real seconds of play and when play ends (Main Menu or quit).
* Test runs never write it: launch overrides (`--time`, `--date`, `--time-scale`, the settings overrides, `--camera`), shot tours, and unattended `--frames` / `--seconds` runs. Clock overrides also turn off `settings.json` saving (`settings::NO_SAVE`).

## Launch arguments (tests)

| Argument | Effect |
|---|---|
| `--time HH:MM` | Start at this time of day (on the loaded date) |
| `--date YYYY-MM-DD` | Start on this date (year ≥ 2026, day 1–3), keeping the time |
| `--time-scale X` | Clock speed multiplier, 0–10000 (0 freezes) |

Shot tours (`--lod-shots`, `--play-shots`, `--tractor-shots`, `--camera`, `--ui-screen …`) **freeze** the clock unless `--time-scale` is given, so a slow software-Vulkan tour shows the same light in every shot.

## API summary (`voxel_time`)

| Item | Use |
|---|---|
| `GameClock::default()` / `GameClock::at(GameDate)` | New save / a given moment |
| `advance(real_dt) -> f64` | Sim step; returns game seconds added |
| `date()`, `hour_of_day()`, `day_of_year()`, `season()`, `year()` | Calendar now |
| `days_since_epoch()`, `months_elapsed()` | Calendar indices (jump with `set_*`) |
| `game_days_elapsed()`, `elapsed_game_seconds()` | **Monotonic** time played: growth logic |
| `set_date_time`, `set_date`, `set_time_of_day` | Jumps (`Result`, validated) |
| `add_minutes/hours/days/months(u32)` | Skips forward (count as elapsed) |
| `time_scale()/set_time_scale`, `is_paused()/set_paused` | Dev / test speed |
| `current_rate()`, `is_daylight()`, `sun()` | Rate now, day flag, sun now |
| `sun_position(h)`, `clock_rate(h)`, `is_daylight_hour(h)` | Pure functions of time of day |
| `parse_date`, `parse_time`, `month_name`, `month_short_name` | Text helpers |
| Constants | `DAYS_PER_MONTH`, `DAYS_PER_YEAR`, `SUNRISE_HOUR`, `SUNSET_HOUR`, `SOLAR_NOON_HOUR`, `REAL_SECONDS_DAYLIGHT`, `REAL_SECONDS_NIGHT`, `DAY_RATE`, `NIGHT_RATE`, `START_DATE`, `EPOCH_YEAR` |
