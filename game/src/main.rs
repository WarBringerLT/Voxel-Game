//! Voxel-Game executable.
//!
//! **WP-U01 (default):** in-process splash → Main Menu (New/Continue/Load/Settings
//! stubs; Quit exits). New Game / Continue open the walkable test build inside
//! the **same** winit EventLoop (see `session`).
//!
//! **`--walkable`:** skip the menu and enter WP-I01 walkable directly.
//! **`--march-smoke`:** tiny fly-cam slab for WP-E06 regression only.
//! **`--debris-smoke`:** cut ~1k leave-world cubes (WP-E09) over a small slab.

mod build_mode;
mod changelog;
mod changelog_ui;
mod character;
mod character_select;
mod clipboard;
mod clock;
mod combine;
mod condition;
mod crop_growth;
mod daylight;
mod drive;
mod economy;
mod farm;
mod farms_ui;
mod field_hud;
mod frontier;
mod game_data;
mod gpu_timer;
mod hud;
mod invite_ui;
mod loading;
mod lod_shots;
mod machinery;
mod map_ui;
mod menu;
mod menu_mp;
mod menu_saves;
mod mp_cache;
mod nametags;
mod net;
mod overlay;
mod pause;
mod profile;
mod saves;
mod session;
mod settings;
mod settings_ui;
mod shop;
mod shots;
mod story;
mod text_field;
mod theme;
mod tractor_shots;
mod ui_draw;
mod ui_fx;
mod vehicle_net;
mod version;
mod walls;
mod weather;
mod world_seed;
mod world_sync;

use std::process::ExitCode;
use std::sync::Arc;
#[cfg(test)]
use std::sync::atomic::Ordering;
use std::sync::atomic::{AtomicBool, AtomicU32};
use std::sync::mpsc::{Receiver, Sender};
use std::time::Duration;

use voxel_blocks::BlockTable;
use voxel_bricks::BrickMap;
use voxel_debris::{
    CutQuery, DebrisConfig, DebrisDrawer, DebrisInstance, DebrisStore, E09_AIRBORNE_ACCEPTANCE,
};
use voxel_engine::app::{
    self, AppConfig, Frame, InputScript, Renderer, Simulation, StepContext, SurfaceInfo,
};
use voxel_engine::gpu::AdapterPolicy;
use voxel_engine::input::KeyCode;
use voxel_march::{
    CameraSnapshot, FlyCamera, MarchView, ShadowTechnique, UPLOAD_CHUNK_BRICKS, UploadQueue,
    batch_all_bricks, batch_brick_positions, upload_channel,
};
use voxel_player::PlayerController;
use voxel_walkable_map::{WalkableMap, build_walkable_map};

use crate::build_mode::BuildMode;
use overlay::{
    MarchOverlayRenderer, handle_debug_toggles, new_overlay_flag, player_input_from_step,
};

const USAGE: &str = "\
Usage: voxel_game [OPTIONS]

Default (WP-U01): in-process splash → Main Menu. New Game / Continue open the
walkable test map (WP-I01). Load Save / Multiplayer / Settings are stubs. Quit
exits. English UI.

Options:
  --frames <N>         Present N frames, then exit 0
  --seconds <N>        Run for N wall-clock seconds, then exit 0
  --width <PX>         Window width in physical pixels (default 1920)
  --height <PX>        Window height in physical pixels (default 1080)
  --adapter <TEXT>     Only consider adapters whose name contains TEXT
  --require-nvidia     Exit with an error unless a discrete NVIDIA GPU is selected
  --no-vsync           Prefer Mailbox/Immediate present when available
  --stats <PATH>       Write frame-time summary to PATH on exit
  --capture <PATH>     Write one presented frame (PPM); needs --frames or --seconds
  --capture-frame <N>  Capture this presented frame (default: 5 before --frames, else 60)
  --demo-input         Script WASD / look / jump (for unattended walkable tests)
  --walkable           Skip menu; enter walkable test build directly (WP-I01)
  --regen-map          Regenerate the farm instead of loading the stored one
                       (saves/cache/; rebuilt automatically when stale)
  --test-map           Build only a small landmarks region (fast; not stored)
  --mow-field          After the window loads, mow every growing hay column
  --play-shots <DIR>   Scripted tour after loading (spawn, tractor, cab, chase,
                       map); writes PPM shots to DIR, then exits
  --tractor-shots <DIR>  Park each new tractor and write PPM shots to DIR,
                       then exit. Implies --walkable
  --march-smoke        Fly over a tiny test slab (WP-E06 smoke; not the walkable map)
  --shadow <MODE>      Shadow technique: cascades (default) | ray-taps | off (WP-E10)
  --debris-smoke       Cut ~1k leave-world debris over a slab (WP-E09)
  --far-lod <on|off>   Both far LODs (brick boxes + field proxy) for this run
  --brick-lod <on|off> Far ring 3: distant bricks drawn as one box each
  --field-proxy <on|off>  Far fields / ground drawn as one surface per column
  --far-lod-distance <X>  Scale where far LODs start (0.5–2.0, default 1)
  --lod-tint           Tint pixels by LOD (blue 2×, green 4×, orange boxes,
                       magenta field proxy)
  --render-distance <X>   View distance scale (0.5–2.0; scales the clip,
                       GPU budget and land together; 1 = preset as labelled)
  --lod-distance <X>   LOD ring scale (0.5–2.0)
  --render-scale <X>   Trace at X × window resolution (0.5–1.0)
  --no-overlay         Hide the F3 perf panel
  --upscaling <MODE>   temporal (TAAU, default) | spatial (FXAA)
  --view-distance <V>  auto | near | normal | mid | far | very-far | extreme
  --world-cache <GB|auto>  RAM for generated open-world land: auto (25% of
                       RAM, 1–16 GB) or 1 | 2 | 4 | 8 | 16
  --camera <dx,dy,dz,yaw,pitch>
                       Free camera: meters from the spawn feet (+X east, +Y
                       up, +Z north), yaw/pitch in degrees (yaw 0 north, 90
                       east). Implies --walkable
  --lod-shots <DIR>    After loading, A/B tour of the far LOD settings over
                       4 views: PPM per view × config + DIR/lod_report.txt
                       (ms/frame each), then exit. Implies --walkable
  --lod-views <LIST>   Only these tour views: eye_north,eye_west,rise_25m,aerial_70m
  --lod-configs <LIST> Only these tour configs: off,boxes,proxy,both,tint
                       Settings overrides above are never saved.
  --time <HH:MM>       Start the game clock at this time of day (05:00 sunrise,
                       21:00 sunset)
  --date <YYYY-MM-DD>  Start on this date (year 2026+, month 1-12, day 1-3)
  --skip-days <N>      Skip N game days forward after loading (crops grow;
                       test only, never saved)
  --time-scale <X>     Clock speed multiplier (0 freezes; test only). Shot
                       tours freeze the clock unless this is given.
                       Clock overrides are never saved (nor is settings.json).
  --weather <KIND>     Force and hold the weather: clear|cloudy|rain|storm|snow
  --snow-depth <CM>    Snow lying on the ground, 0-60 cm
  --wetness <X>        Ground wetness, 0-1
                       Weather overrides are never saved (nor is the clock).
  --ui-screen <NAME>   Force menu|settings-video|settings-effects|settings-lod|settings-audio|settings-controls|settings-rebind|changelog|pause|pause-invite|load-saves|load-saves-delete|mp-choice|mp-host|mp-join|shop-seeds|shop-tractors|shop-attachments|dev-menu for captures
  --dev-menu           Open the F8 developer menu as soon as play starts.
                       Implies --walkable
  --dev-tab <TAB>      Developer menu tab for --dev-menu / --ui-screen dev-menu:
                       time (default) | vehicles | teleport | misc | weather
  --production-mode <MODE>
                        devbuild (default) | production. Production silently
                        ignores every dev/test argument (values included) and
                        disables the F8 developer menu.
  -h, --help           Print this help

Exit codes: 0 = OK, 1 = GPU/runtime failure, 2 = bad arguments

Main Menu: hover / click, or Up/Down + Enter. Escape / Quit exits.
Settings: Video, LOD, Audio, and Controls. Sliders apply on release. Keys rebind.

Walkable controls: after the map loads the window focuses and the mouse locks.
WASD move, Shift sprint, Space jump, mouse look, M full map (wheel zoom,
drag pan, click a plot), J opens the quest log, F3 toggles the perf overlay (on by default), F4
toggles the ray-step heatmap, F5 cycles shadows. F8 opens the developer menu
(time skips, spawn vehicles, teleport, money; see docs/ux/DEV_MENU.md).
Tractor: look at it up close and press F. W/S throttle / brake then reverse,
A/D steer, Space hard brake, E engine on/off, V cab / chase camera, F exit.
Escape opens pause and frees the mouse; Escape again resumes and re-locks.
A second Escape does not quit. Close the window to quit.

Unattended menu smoke (CI):
  voxel_game --frames 60 --width 800 --height 600 --capture out.ppm

Unattended walkable smoke (owner PC):
  voxel_game --walkable --require-nvidia --seconds 3 --demo-input --capture out.ppm --stats stats.txt

WP-E06 march regression:
  voxel_game --march-smoke --require-nvidia --seconds 3 --capture out.ppm

WP-E09 leave-world debris:
  voxel_game --debris-smoke --frames 120 --width 800 --height 600 --capture out.ppm";

#[derive(Debug)]
struct Cli {
    policy: AdapterPolicy,
    frames: Option<u64>,
    seconds: Option<f64>,
    width: u32,
    height: u32,
    vsync: bool,
    stats: Option<String>,
    capture: Option<String>,
    capture_frame: Option<u64>,
    demo_input: bool,
    walkable: bool,
    march_smoke: bool,
    shadow: ShadowTechnique,
    debris_smoke: bool,
    ui_screen: UiScreen,
    /// Launch-argument settings overrides (never saved).
    overrides: crate::settings::SettingsOverrides,
    /// `--time` / `--date` / `--time-scale` (never saved).
    clock: crate::clock::ClockArgs,
    /// `--weather` / `--snow-depth` / `--wetness` (never saved).
    weather: crate::weather::WeatherArgs,
    /// `--dev-menu`: open the developer menu when play starts.
    dev_menu: bool,
    /// `--dev-tab`: its starting tab.
    dev_tab: crate::session::dev_menu::DevTab,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum UiScreen {
    #[default]
    Default,
    SettingsVideo,
    SettingsEffects,
    SettingsLod,
    SettingsAudio,
    SettingsControls,
    SettingsRebind,
    Changelog,
    Pause,
    PauseInvite,
    LoadSaves,
    LoadSavesDelete,
    MpChoice,
    MpHost,
    MpJoin,
    ShopSeeds,
    ShopTractors,
    ShopAttachments,
    DevMenu,
    FarmsVisitor,
    FarmsMine,
    FarmsInvites,
    FarmsConfirm,
    MapLand,
    DevLocked,
    Nametags,
}

impl Default for Cli {
    fn default() -> Self {
        Self {
            policy: AdapterPolicy::default(),
            frames: None,
            seconds: None,
            width: app::DEFAULT_WIDTH,
            height: app::DEFAULT_HEIGHT,
            vsync: true,
            stats: None,
            capture: None,
            capture_frame: None,
            demo_input: false,
            walkable: false,
            march_smoke: false,
            shadow: ShadowTechnique::Cascades,
            debris_smoke: false,
            ui_screen: UiScreen::Default,
            overrides: crate::settings::SettingsOverrides::default(),
            clock: crate::clock::ClockArgs::default(),
            weather: crate::weather::WeatherArgs::default(),
            dev_menu: false,
            dev_tab: crate::session::dev_menu::DevTab::Time,
        }
    }
}

#[derive(Debug)]
enum Command {
    Run(Box<Cli>),
    Help,
}

/// True when `arg` is a dev/test argument that consumes the next argv
/// element as its value. Used to skip dev arguments **together with their
/// value** in production mode (R1.2, design D3). Keep in sync with USAGE.
fn takes_value(arg: &str) -> bool {
    matches!(
        arg,
        "--frames"
            | "--seconds"
            | "--width"
            | "--height"
            | "--adapter"
            | "--stats"
            | "--capture"
            | "--capture-frame"
            | "--play-shots"
            | "--tractor-shots"
            | "--shadow"
            | "--far-lod"
            | "--brick-lod"
            | "--field-proxy"
            | "--far-lod-distance"
            | "--render-distance"
            | "--lod-distance"
            | "--render-scale"
            | "--upscaling"
            | "--view-distance"
            | "--world-cache"
            | "--camera"
            | "--lod-views"
            | "--lod-configs"
            | "--lod-shots"
            | "--time"
            | "--date"
            | "--skip-days"
            | "--time-scale"
            | "--weather"
            | "--snow-depth"
            | "--wetness"
            | "--ui-screen"
            | "--dev-tab"
    )
}

/// Parses argv. `production` (from the [`build_mode::prescan`] pass in
/// `main()`) makes every dev/test argument silently ignored together with
/// its value; only `-h/--help` and `--production-mode` act. Devbuild
/// behavior is unchanged.
fn parse_args(args: impl IntoIterator<Item = String>, production: bool) -> Result<Command, String> {
    let mut cli = Cli::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        // Production (R1.2, D3): skip every dev/test argument together
        // with its value — no statics set, no dirs created, nothing
        // written. Unknown arguments are ignored too.
        if production {
            match arg.as_str() {
                "-h" | "--help" => return Ok(Command::Help),
                "--production-mode" => {
                    let value = args
                        .next()
                        .ok_or("--production-mode needs devbuild|production")?;
                    BuildMode::parse(&value).ok_or_else(|| {
                        format!("--production-mode expected devbuild|production, got {value:?}")
                    })?;
                }
                other => {
                    if takes_value(other) {
                        let _ = args.next();
                    }
                    continue;
                }
            }
            continue;
        }
        match arg.as_str() {
            "-h" | "--help" => return Ok(Command::Help),
            "--require-nvidia" => cli.policy.require_nvidia_discrete = true,
            "--no-vsync" => cli.vsync = false,
            "--demo-input" => cli.demo_input = true,
            "--walkable" => cli.walkable = true,
            "--regen-map" => {
                crate::loading::REGEN_MAP.store(true, std::sync::atomic::Ordering::Relaxed)
            }
            "--play-shots" => {
                let dir = args.next().ok_or("--play-shots needs a folder")?;
                let _ = std::fs::create_dir_all(&dir);
                let _ = crate::shots::PLAY_SHOTS.set(dir);
                cli.walkable = true;
            }
            "--tractor-shots" => {
                let dir = args.next().ok_or("--tractor-shots needs a folder")?;
                let _ = std::fs::create_dir_all(&dir);
                let _ = crate::tractor_shots::TRACTOR_SHOTS.set(dir);
                cli.walkable = true;
            }
            "--test-map" => {
                crate::loading::TEST_MAP.store(true, std::sync::atomic::Ordering::Relaxed)
            }
            "--mow-field" => {
                crate::loading::MOW_FIELD.store(true, std::sync::atomic::Ordering::Relaxed);
                cli.walkable = true;
            }
            "--march-smoke" => cli.march_smoke = true,
            "--shadow" => {
                let value = args.next().ok_or("--shadow needs cascades|ray-taps|off")?;
                cli.shadow = ShadowTechnique::parse(&value).ok_or_else(|| {
                    format!("--shadow expected cascades|ray-taps|off, got {value:?}")
                })?;
            }
            "--debris-smoke" => cli.debris_smoke = true,
            "--far-lod" => {
                let v = args.next().ok_or("--far-lod needs on|off")?;
                let on = crate::settings::parse_on_off("--far-lod", &v)?;
                cli.overrides.far_brick_lod = Some(on);
                cli.overrides.field_proxy = Some(on);
            }
            "--brick-lod" => {
                let v = args.next().ok_or("--brick-lod needs on|off")?;
                cli.overrides.far_brick_lod =
                    Some(crate::settings::parse_on_off("--brick-lod", &v)?);
            }
            "--field-proxy" => {
                let v = args.next().ok_or("--field-proxy needs on|off")?;
                cli.overrides.field_proxy =
                    Some(crate::settings::parse_on_off("--field-proxy", &v)?);
            }
            "--far-lod-distance" => {
                let v = args.next().ok_or("--far-lod-distance needs a value")?;
                cli.overrides.far_lod_distance = Some(crate::settings::parse_ranged(
                    "--far-lod-distance",
                    &v,
                    0.5,
                    2.0,
                )?);
            }
            "--lod-tint" => cli.overrides.lod_debug_tint = Some(true),
            "--render-distance" => {
                let v = args.next().ok_or("--render-distance needs a value")?;
                cli.overrides.view_distance_scale = Some(crate::settings::parse_ranged(
                    "--render-distance",
                    &v,
                    0.5,
                    2.0,
                )?);
            }
            "--lod-distance" => {
                let v = args.next().ok_or("--lod-distance needs a value")?;
                cli.overrides.lod_distance = Some(crate::settings::parse_ranged(
                    "--lod-distance",
                    &v,
                    0.5,
                    2.0,
                )?);
            }
            "--render-scale" => {
                let v = args.next().ok_or("--render-scale needs a value")?;
                cli.overrides.render_scale = Some(crate::settings::parse_ranged(
                    "--render-scale",
                    &v,
                    0.5,
                    1.5,
                )?);
            }
            "--no-overlay" => cli.overrides.show_overlay = Some(false),
            "--upscaling" => {
                let v = args.next().ok_or("--upscaling needs temporal|spatial")?;
                cli.overrides.upscaling =
                    Some(crate::settings::Upscaling::parse(&v).ok_or_else(|| {
                        format!("--upscaling expected temporal|spatial, got {v:?}")
                    })?);
            }
            "--view-distance" => {
                let v = args.next().ok_or("--view-distance needs a value")?;
                cli.overrides.view_distance =
                    Some(crate::settings::ViewDistance::parse(&v).ok_or_else(|| {
                        format!(
                            "--view-distance expected auto|near|normal|mid|far|very-far|extreme, got {v:?}"
                        )
                    })?);
            }
            "--world-cache" => {
                let v = args
                    .next()
                    .ok_or("--world-cache needs auto or a size in GB")?;
                cli.overrides.world_cache_gb = Some(crate::settings::parse_world_cache(&v)?);
            }
            "--camera" => {
                let v = args.next().ok_or("--camera needs dx,dy,dz,yaw,pitch")?;
                let cam = crate::lod_shots::CameraArg::parse(&v)?;
                *crate::lod_shots::CAMERA
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) = Some(cam);
                cli.walkable = true;
            }
            "--lod-views" => {
                let v = args.next().ok_or("--lod-views needs a comma list")?;
                let known: Vec<&str> = crate::lod_shots::VIEWS.iter().map(|v| v.0).collect();
                let _ = crate::lod_shots::VIEW_FILTER.set(crate::lod_shots::parse_names(
                    "--lod-views",
                    &v,
                    &known,
                )?);
            }
            "--lod-configs" => {
                let v = args.next().ok_or("--lod-configs needs a comma list")?;
                let known: Vec<&str> = crate::lod_shots::CONFIGS.iter().map(|c| c.0).collect();
                let _ = crate::lod_shots::CONFIG_FILTER.set(crate::lod_shots::parse_names(
                    "--lod-configs",
                    &v,
                    &known,
                )?);
            }
            "--lod-shots" => {
                let dir = args.next().ok_or("--lod-shots needs a folder")?;
                let _ = std::fs::create_dir_all(&dir);
                let _ = crate::lod_shots::LOD_SHOTS.set(dir);
                cli.walkable = true;
            }
            "--time" => {
                let v = args.next().ok_or("--time needs HH:MM")?;
                cli.clock.time =
                    Some(voxel_time::parse_time(&v).map_err(|e| format!("--time: {e}"))?);
            }
            "--date" => {
                let v = args.next().ok_or("--date needs YYYY-MM-DD")?;
                cli.clock.date =
                    Some(voxel_time::parse_date(&v).map_err(|e| format!("--date: {e}"))?);
            }
            "--skip-days" => {
                let v = args.next().ok_or("--skip-days needs a number of days")?;
                let days: u32 = v
                    .trim()
                    .parse()
                    .map_err(|_| format!("--skip-days needs a whole number, got {v:?}"))?;
                if days > 36 * 100 {
                    return Err(format!("--skip-days must be at most 3600, got {days}"));
                }
                cli.clock.skip_days = Some(days);
            }
            "--time-scale" => {
                let v = args.next().ok_or("--time-scale needs a number")?;
                cli.clock.scale = Some(crate::clock::ClockArgs::parse_scale(&v)?);
            }
            "--weather" => {
                let v = args
                    .next()
                    .ok_or("--weather needs clear|cloudy|rain|storm|snow")?;
                cli.weather.kind = Some(crate::weather::WeatherArgs::parse_kind(&v)?);
            }
            "--snow-depth" => {
                let v = args.next().ok_or("--snow-depth needs centimetres")?;
                cli.weather.snow_depth_cm =
                    Some(crate::weather::WeatherArgs::parse_snow_depth(&v)?);
            }
            "--wetness" => {
                let v = args.next().ok_or("--wetness needs a number 0-1")?;
                cli.weather.wetness = Some(crate::weather::WeatherArgs::parse_wetness(&v)?);
            }
            "--ui-screen" => {
                let value = args.next().ok_or(
                    "--ui-screen needs menu|settings-video|settings-effects|settings-lod|settings-audio|settings-controls|settings-rebind|changelog|pause|pause-invite|load-saves|load-saves-delete|mp-choice|mp-host|mp-join",
                )?;
                cli.ui_screen = match value.as_str() {
                    "menu" => UiScreen::Default,
                    "settings-video" => UiScreen::SettingsVideo,
                    "settings-effects" => UiScreen::SettingsEffects,
                    "settings-lod" => UiScreen::SettingsLod,
                    "settings-audio" => UiScreen::SettingsAudio,
                    "settings-controls" => UiScreen::SettingsControls,
                    "settings-rebind" => UiScreen::SettingsRebind,
                    "changelog" => UiScreen::Changelog,
                    "pause" => UiScreen::Pause,
                    "pause-invite" => UiScreen::PauseInvite,
                    "load-saves" => UiScreen::LoadSaves,
                    "load-saves-delete" => UiScreen::LoadSavesDelete,
                    "mp-choice" => UiScreen::MpChoice,
                    "mp-host" => UiScreen::MpHost,
                    "mp-join" => UiScreen::MpJoin,
                    "shop-seeds" => UiScreen::ShopSeeds,
                    "shop-tractors" => UiScreen::ShopTractors,
                    "shop-attachments" => UiScreen::ShopAttachments,
                    "dev-menu" => UiScreen::DevMenu,
                    "farms-visitor" => UiScreen::FarmsVisitor,
                    "farms-mine" => UiScreen::FarmsMine,
                    "farms-invites" => UiScreen::FarmsInvites,
                    "farms-confirm" => UiScreen::FarmsConfirm,
                    "map-land" => UiScreen::MapLand,
                    "dev-locked" => UiScreen::DevLocked,
                    "nametags" => UiScreen::Nametags,
                    other => {
                        return Err(format!(
                            "--ui-screen expected menu|settings-video|settings-effects|settings-lod|settings-audio|settings-controls|settings-rebind|changelog|pause|pause-invite|load-saves|load-saves-delete|mp-choice|mp-host|mp-join|shop-seeds|shop-tractors|shop-attachments|dev-menu, got {other:?}"
                        ));
                    }
                };
            }
            "--dev-menu" => {
                cli.dev_menu = true;
                cli.walkable = true;
            }
            "--dev-tab" => {
                let v = args
                    .next()
                    .ok_or("--dev-tab needs time|vehicles|teleport|misc|weather")?;
                cli.dev_tab = crate::session::dev_menu::DevTab::parse(&v).ok_or_else(|| {
                    format!("--dev-tab expected time|vehicles|teleport|misc|weather, got {v:?}")
                })?;
            }
            "--adapter" => {
                cli.policy.name_filter = Some(args.next().ok_or("--adapter needs a value")?);
            }
            "--frames" => {
                let value = args.next().ok_or("--frames needs a value")?;
                cli.frames = Some(
                    value
                        .parse()
                        .map_err(|_| format!("--frames needs an integer, got {value:?}"))?,
                );
            }
            "--seconds" => {
                let value = args.next().ok_or("--seconds needs a value")?;
                let seconds: f64 = value
                    .parse()
                    .map_err(|_| format!("--seconds needs a number, got {value:?}"))?;
                if seconds <= 0.0 {
                    return Err("--seconds must be > 0".to_owned());
                }
                cli.seconds = Some(seconds);
            }
            "--width" => {
                let value = args.next().ok_or("--width needs a value")?;
                cli.width = value
                    .parse()
                    .map_err(|_| format!("--width needs an integer, got {value:?}"))?;
            }
            "--height" => {
                let value = args.next().ok_or("--height needs a value")?;
                cli.height = value
                    .parse()
                    .map_err(|_| format!("--height needs an integer, got {value:?}"))?;
            }
            "--stats" => {
                cli.stats = Some(args.next().ok_or("--stats needs a path")?);
            }
            "--capture" => {
                cli.capture = Some(args.next().ok_or("--capture needs a path")?);
            }
            "--capture-frame" => {
                let value = args.next().ok_or("--capture-frame needs a frame index")?;
                cli.capture_frame = Some(
                    value
                        .parse()
                        .map_err(|_| format!("--capture-frame needs an integer, got {value:?}"))?,
                );
            }
            "--production-mode" => {
                let value = args
                    .next()
                    .ok_or("--production-mode needs devbuild|production")?;
                BuildMode::parse(&value).ok_or_else(|| {
                    format!("--production-mode expected devbuild|production, got {value:?}")
                })?;
                // The global flag was already set from the pre-scan in
                // main(); re-validating here keeps direct parse_args()
                // calls (tests) honest.
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    if cli.capture.is_some() && cli.frames.is_none() && cli.seconds.is_none() {
        return Err(
            "--capture requires --frames or --seconds so the run ends on its own".to_owned(),
        );
    }
    Ok(Command::Run(Box::new(cli)))
}

fn init_logging() {
    env_logger::Builder::new()
        .filter_level(log::LevelFilter::Info)
        .filter_module("wgpu_core", log::LevelFilter::Warn)
        .filter_module("wgpu_hal", log::LevelFilter::Warn)
        .filter_module("naga", log::LevelFilter::Warn)
        .parse_default_env()
        .init();
}

fn build_script(cli: &Cli) -> Option<InputScript> {
    if !cli.demo_input {
        return None;
    }
    // Walkable pad is only ~9.75 m across (~384 voxels). Real walk speed is
    // ~4.5 m/s, so a long W hold walks off the +Z edge into empty sky.
    //
    // Horizon-level FP: keep pitch at 0 (no scripted look-down). Standing eye
    // is ~1.6 m above feet; with VFOV 70° the upper ~half of the frame must be
    // sky and the lower half nearby grass. Any look-down reintroduces the
    // bird's-eye grid. Short strafe + late jump; F3 off before capture.
    //
    // Pair with --seconds ≥ 3 (or --frames past the capture index).
    Some(
        InputScript::new()
            .hold_key(
                Duration::from_millis(200),
                Duration::from_millis(200),
                KeyCode::KeyW,
            )
            .hold_key(
                Duration::from_millis(500),
                Duration::from_millis(120),
                KeyCode::KeyD,
            )
            .hold_key(
                Duration::from_millis(900),
                Duration::from_millis(50),
                KeyCode::F3,
            )
            .hold_key(
                Duration::from_millis(2200),
                Duration::from_millis(80),
                KeyCode::Space,
            ),
    )
}

fn capture_frame_index(cli: &Cli) -> Option<(u64, String)> {
    let path = cli.capture.as_ref()?.clone();
    let index = cli
        .capture_frame
        .unwrap_or_else(|| cli.frames.map(|n| n.saturating_sub(5).max(1)).unwrap_or(60));
    Some((index, path))
}

fn app_config_from_cli(cli: &Cli, title: &str) -> AppConfig {
    let shop_shot = matches!(
        cli.ui_screen,
        UiScreen::ShopSeeds
            | UiScreen::ShopTractors
            | UiScreen::ShopAttachments
            | UiScreen::DevMenu
    );
    // Shop and developer-menu shots capture from play after the map has loaded. A fixed frame
    // index fires during the loading screen on a slow software adapter.
    let capture_frame = if shop_shot {
        None
    } else {
        capture_frame_index(cli)
    };
    let mut config = AppConfig {
        title: title.to_owned(),
        width: cli.width.max(64),
        height: cli.height.max(64),
        vsync: cli.vsync,
        adapter: cli.policy.clone(),
        frame_limit: cli.frames,
        time_limit: cli.seconds.map(Duration::from_secs_f64),
        capture_frame,
        stats_path: cli.stats.clone(),
        script: build_script(cli),
        ..AppConfig::default()
    };
    if cli.frames.is_some() || cli.seconds.is_some() {
        config.capture_cursor = false;
        config.fullscreen = false;
    }
    config
}

fn run(cli: Cli) -> ExitCode {
    if cli.debris_smoke {
        return run_debris_smoke(cli);
    }
    if cli.march_smoke {
        return run_march_smoke(cli);
    }
    // Launch-argument overrides apply for this run only and never reach
    // settings.json (test runs must not clobber the player's settings).
    let testing = crate::lod_shots::LOD_SHOTS.get().is_some()
        || crate::lod_shots::camera_override().is_some()
        || crate::tractor_shots::TRACTOR_SHOTS.get().is_some();
    if !cli.overrides.is_empty() || !cli.clock.is_empty() || !cli.weather.is_empty() || testing {
        crate::settings::NO_SAVE.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    // The game clock follows the same rule, and unattended runs never
    // write `clock.json` either. Shot tours freeze it so a slow software
    // adapter does not drift the light between shots.
    let shot_tour = testing
        || crate::shots::PLAY_SHOTS.get().is_some()
        || !matches!(cli.ui_screen, UiScreen::Default);
    if !cli.clock.is_empty()
        || !cli.weather.is_empty()
        || testing
        || shot_tour
        || cli.frames.is_some()
        || cli.seconds.is_some()
    {
        crate::clock::NO_SAVE.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if shot_tour {
        crate::clock::FREEZE.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    let _ = crate::clock::ARGS.set(cli.clock);
    let _ = crate::weather::ARGS.set(cli.weather);
    if !cli.overrides.is_empty() {
        let _ = crate::settings::OVERRIDES.set(cli.overrides.clone());
    }
    // Default and --walkable share one EventLoop session so pause / settings /
    // mouse lock stay on the same path. --walkable skips the menu.
    let config = app_config_from_cli(&cli, "Voxel-Game");
    let mut menu_config = config;
    if !cli.walkable {
        menu_config.script = None;
        menu_config.capture_cursor = false;
    }
    let shot = match cli.ui_screen {
        UiScreen::SettingsVideo => crate::menu::MenuShot::SettingsVideo,
        UiScreen::SettingsEffects => crate::menu::MenuShot::SettingsEffects,
        UiScreen::SettingsLod => crate::menu::MenuShot::SettingsLod,
        UiScreen::SettingsAudio => crate::menu::MenuShot::SettingsAudio,
        UiScreen::SettingsControls => crate::menu::MenuShot::SettingsControls,
        UiScreen::SettingsRebind => crate::menu::MenuShot::SettingsRebind,
        UiScreen::Changelog => crate::menu::MenuShot::Changelog,
        UiScreen::LoadSaves => crate::menu::MenuShot::LoadSaves,
        UiScreen::LoadSavesDelete => crate::menu::MenuShot::LoadSavesDelete,
        UiScreen::MpChoice => crate::menu::MenuShot::MpChoice,
        UiScreen::MpHost => crate::menu::MenuShot::MpHost,
        UiScreen::MpJoin => crate::menu::MenuShot::MpJoin,
        UiScreen::PauseInvite => crate::menu::MenuShot::PauseInvite,
        _ => crate::menu::MenuShot::Main,
    };
    use crate::ui_fx::DemoScreen;
    let demo = match cli.ui_screen {
        UiScreen::FarmsVisitor => Some(DemoScreen::FarmsVisitor),
        UiScreen::FarmsMine => Some(DemoScreen::FarmsMine),
        UiScreen::FarmsInvites => Some(DemoScreen::FarmsInvites),
        UiScreen::FarmsConfirm => Some(DemoScreen::FarmsConfirm),
        UiScreen::MapLand => Some(DemoScreen::MapLand),
        UiScreen::DevLocked => Some(DemoScreen::DevLocked),
        UiScreen::Nametags => Some(DemoScreen::Nametags),
        _ => None,
    };
    if let Some(d) = demo {
        let _ = crate::ui_fx::DEMO.set(d);
    }
    let pause_shot = cli.ui_screen == UiScreen::Pause;
    let shop_shot = match cli.ui_screen {
        UiScreen::ShopSeeds => Some(crate::shop::ShopKind::Seeds),
        UiScreen::ShopTractors => Some(crate::shop::ShopKind::Tractors),
        UiScreen::ShopAttachments => Some(crate::shop::ShopKind::Attachments),
        _ => None,
    };
    if let Some(kind) = shop_shot {
        let _ = crate::shop::SHOP_SHOT.set(kind);
        if let Some(path) = cli.capture.clone() {
            let _ = crate::shop::SHOP_CAPTURE.set(path);
        }
    }
    let dev_shot = cli.ui_screen == UiScreen::DevMenu;
    if cli.dev_menu || dev_shot {
        let _ = crate::session::dev_menu::DEV_MENU_START.set(cli.dev_tab);
    }
    if dev_shot && let Some(path) = cli.capture.clone() {
        let _ = crate::session::dev_menu::DEV_MENU_CAPTURE.set(path);
    }
    let allow_mouse_lock =
        cli.frames.is_none() && cli.seconds.is_none() && !cli.demo_input && cli.capture.is_none();
    let direct_play = cli.walkable || pause_shot || shop_shot.is_some() || dev_shot;
    session::run_boot(
        menu_config,
        cli.shadow,
        shot,
        pause_shot,
        allow_mouse_lock,
        direct_play,
    )
}

#[allow(dead_code)]
fn run_walkable(cli: Cli) -> ExitCode {
    log::info!(
        "Voxel-Game {} walkable test build (WP-I01)",
        env!("CARGO_PKG_VERSION")
    );

    let WalkableMap { world, meta } = build_walkable_map(0);
    log::info!(
        "map id={} bricks={} spawn feet={:?} yaw={:.2}",
        meta.stock_map_id,
        world.brick_count(),
        meta.spawn.position_voxels,
        meta.spawn.yaw_radians
    );

    let streamer = voxel_march::BrickStreamer::new(
        &world,
        meta.spawn.position_voxels,
        crate::loading::GPU_BRICK_WINDOW,
    );
    let gpu_bricks = streamer.window_positions(&world);
    let initial = batch_brick_positions(
        &world,
        &gpu_bricks[..gpu_bricks.len().min(UPLOAD_CHUNK_BRICKS)],
    );
    let (upload_tx, upload_rx) = upload_channel();
    for chunk in gpu_bricks.chunks(UPLOAD_CHUNK_BRICKS).skip(1) {
        let _ = upload_tx.send(batch_brick_positions(&world, chunk));
    }

    let spawn = meta.spawn;
    let mut player =
        PlayerController::with_default_config(spawn.position_voxels, spawn.yaw_radians);
    player.snap_to_world(&world);
    log::info!(
        "walkable spawn grounded={} feet_y={:.3} solid_under={}",
        player.is_grounded(),
        player.feet_position()[1],
        world.is_solid_at(meta.landmarks.spawn_solid_under)
    );

    struct WalkableSim {
        world: BrickMap,
        player: PlayerController,
        upload_tx: Sender<voxel_march::BrickUploadBatch>,
        upload_queue: UploadQueue,
        overlay_enabled: Arc<AtomicBool>,
        heatmap_enabled: Arc<AtomicBool>,
        shadow_technique: Arc<AtomicU32>,
        logged_motion: bool,
        streamer: voxel_march::BrickStreamer,
        garage_door: voxel_walkable_map::GarageDoorSpec,
        garage_open: f32,
    }

    impl Simulation for WalkableSim {
        type Snapshot = CameraSnapshot;

        fn fixed_update(&mut self, step: &StepContext<'_>) {
            handle_debug_toggles(
                step,
                &self.overlay_enabled,
                &self.heatmap_enabled,
                &self.shadow_technique,
                false,
                &crate::settings::ControlBinds::default(),
            );
            let input =
                player_input_from_step(step, &crate::settings::ControlBinds::default(), 1.0);
            self.player.fixed_update(step.dt, &input, &self.world);
            let feet = self.player.feet_position();
            let target = if self.garage_door.contains_xz(feet[0], feet[2], 280.0) {
                1.0
            } else {
                0.0
            };
            let next_open = voxel_walkable_map::spring_step(self.garage_open, target, step.dt);
            if (next_open - self.garage_open).abs() > 0.002 {
                self.garage_open = next_open;
                voxel_walkable_map::apply_garage_door(
                    &mut self.world,
                    self.garage_door,
                    self.garage_open,
                );
            }
            self.streamer.update(feet);
            if let Some(batch) = self
                .streamer
                .take_batch(&self.world, crate::loading::STREAM_BRICKS_PER_TICK)
            {
                let _ = self.upload_tx.send(batch);
            }
            self.upload_queue.enqueue_dirty(&mut self.world);
            let batch = self.streamer.filter(self.upload_queue.take_budgeted());
            if !batch.is_empty() {
                let _ = self.upload_tx.send(batch);
            }
            let (mx, mz) = (input.move_x, input.move_z);
            let (dx, dy) = input.look_delta;
            if (mx != 0.0 || mz != 0.0 || dx != 0.0 || dy != 0.0) && !self.logged_motion {
                log::info!(
                    "walkable input ok: move=({mx:.0},{mz:.0}) look=({dx:.1},{dy:.1}) tick {}",
                    step.tick
                );
                self.logged_motion = true;
            }
            // Periodic grounded/feet log for fall-through triage (and after demo settles).
            // Positions are inch-voxels (D29); also log metres so eye≈64 is not read as 64 m.
            if step.tick == 1
                || step.tick == 60
                || step.tick == 120
                || (step.tick > 0 && step.tick.is_multiple_of(300))
            {
                let pose = self.player.camera_pose();
                let feet = self.player.feet_position();
                let eye_m = voxel_bricks::voxels_to_meters(pose.eye[1] - feet[1]);
                let forward =
                    voxel_march::CameraSnapshot::from_pose(pose.eye, pose.yaw, pose.pitch)
                        .forward();
                log::info!(
                    "walkable physics @ tick {}: grounded={} feet=[{:.3},{:.3},{:.3}] vy={:.3} eye_y={:.3} eye_above_feet_m={:.3} yaw={:.3} pitch={:.3} fwd_y={:.3}",
                    step.tick,
                    self.player.is_grounded(),
                    feet[0],
                    feet[1],
                    feet[2],
                    self.player.velocity()[1],
                    pose.eye[1],
                    eye_m,
                    pose.yaw,
                    pose.pitch,
                    forward.y
                );
            }
        }

        fn snapshot(&self) -> Self::Snapshot {
            let pose = self.player.camera_pose();
            CameraSnapshot::from_pose(pose.eye, pose.yaw, pose.pitch)
        }
    }

    let config = app_config_from_cli(&cli, "Voxel-Game (walkable)");
    let overlay_enabled = new_overlay_flag();
    let heatmap_enabled = Arc::new(AtomicBool::new(false));
    let shadow_technique = Arc::new(AtomicU32::new(cli.shadow.pack()));
    let initial_shadow = cli.shadow;
    let overlay_for_sim = Arc::clone(&overlay_enabled);
    let heatmap_for_sim = Arc::clone(&heatmap_enabled);
    let shadow_for_sim = Arc::clone(&shadow_technique);

    let result = app::run(
        config,
        WalkableSim {
            world,
            player,
            upload_tx,
            upload_queue: UploadQueue::with_default_budget(),
            overlay_enabled: overlay_for_sim,
            heatmap_enabled: heatmap_for_sim,
            shadow_technique: shadow_for_sim,
            logged_motion: false,
            streamer,
            garage_door: meta.garage_door,
            garage_open: 0.0,
        },
        move |surface: &SurfaceInfo<'_>| {
            log::info!(
                "Renderer factory: {}×{} {:?} adapter={}",
                surface.width,
                surface.height,
                surface.format,
                surface.gpu.adapter_summary().name
            );
            MarchOverlayRenderer::new(
                surface,
                upload_rx,
                initial,
                Arc::clone(&overlay_enabled),
                Arc::clone(&heatmap_enabled),
                Arc::clone(&shadow_technique),
                initial_shadow,
            )
        },
    );

    match result {
        Ok(reason) => {
            log::info!("Exited: {reason:?}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            log::error!("{error}");
            ExitCode::from(1)
        }
    }
}

/// Snapshot for WP-E09 debris smoke: camera + leave-world instances.
#[derive(Clone)]
struct DebrisSmokeView {
    camera: CameraSnapshot,
    instances: Arc<[DebrisInstance]>,
    dirty_count: u32,
    airborne: u32,
}

impl MarchView for DebrisSmokeView {
    fn march_camera(&self) -> CameraSnapshot {
        self.camera
    }
}

struct DebrisSmokeRenderer {
    base: MarchOverlayRenderer,
    debris: DebrisDrawer,
    logged: bool,
}

impl DebrisSmokeRenderer {
    fn new(
        surface: &SurfaceInfo<'_>,
        upload_rx: Receiver<voxel_march::BrickUploadBatch>,
        initial: voxel_march::BrickUploadBatch,
        overlay_enabled: Arc<AtomicBool>,
        heatmap_enabled: Arc<AtomicBool>,
        shadow_technique: Arc<AtomicU32>,
        initial_shadow: ShadowTechnique,
    ) -> Self {
        let mut debris = DebrisDrawer::new(surface.device, surface.format, BlockTable::builtin());
        debris.resize(surface.device, surface.width, surface.height);
        Self {
            base: MarchOverlayRenderer::new(
                surface,
                upload_rx,
                initial,
                overlay_enabled,
                heatmap_enabled,
                shadow_technique,
                initial_shadow,
            ),
            debris,
            logged: false,
        }
    }
}

impl Renderer<DebrisSmokeView> for DebrisSmokeRenderer {
    fn resize(&mut self, surface: &SurfaceInfo<'_>) {
        self.debris
            .resize(surface.device, surface.width, surface.height);
    }

    fn render(&mut self, frame: &mut Frame<'_, DebrisSmokeView>) {
        self.base.render(frame);

        let view = &frame.sim.current;
        let aspect = frame.target.width as f32 / frame.target.height.max(1) as f32;
        let view_proj = view.camera.view_projection(aspect, 70.0_f32.to_radians());
        self.debris
            .draw(&mut frame.target, view_proj, &view.instances);

        if !self.logged && frame.index == 1 {
            self.logged = true;
            log::info!(
                "debris smoke: airborne={} dirty={} instances={}",
                view.airborne,
                view.dirty_count,
                view.instances.len()
            );
        }
    }
}

fn run_debris_smoke(cli: Cli) -> ExitCode {
    use voxel_bricks::{VoxelBox, VoxelPos};

    log::info!(
        "Voxel-Game {} debris smoke (WP-E09 leave-world)",
        env!("CARGO_PKG_VERSION")
    );

    let blocks = BlockTable::builtin();
    let mut world = BrickMap::new();
    if let Err(error) = world.fill(
        VoxelBox::from_min_size(VoxelPos::new(-48, 0, -48), [96, 1, 96]),
        1,
    ) {
        log::error!("ground fill failed: {error}");
        return ExitCode::from(1);
    }
    // Cuttable carpet above the slab.
    if let Err(error) = world.fill(
        VoxelBox::from_min_size(VoxelPos::new(-40, 1, -40), [80, 1, 80]),
        13,
    ) {
        log::error!("crop fill failed: {error}");
        return ExitCode::from(1);
    }

    let mut debris = DebrisStore::new();
    let stats = debris.cut_and_leave(
        &mut world,
        blocks,
        &CutQuery::box_cuttable(
            VoxelBox::from_min_size(VoxelPos::new(-40, 1, -40), [80, 1, 80]),
            E09_AIRBORNE_ACCEPTANCE as u32,
        ),
        [0.0, 14.0, 0.0],
    );
    log::info!(
        "cut: removed={} spawned={} surplus={} dirty_bricks={}",
        stats.removed,
        stats.spawned,
        stats.surplus,
        world.dirty_count()
    );
    let _ = world.drain_dirty();

    let initial = batch_all_bricks(&world);
    let (upload_tx, upload_rx) = upload_channel();

    struct DebrisSim {
        world: BrickMap,
        debris: DebrisStore,
        config: DebrisConfig,
        cam: FlyCamera,
        upload_tx: Sender<voxel_march::BrickUploadBatch>,
        upload_queue: UploadQueue,
        overlay_enabled: Arc<AtomicBool>,
        heatmap_enabled: Arc<AtomicBool>,
        shadow_technique: Arc<AtomicU32>,
        logged_clean: bool,
    }

    impl Simulation for DebrisSim {
        type Snapshot = DebrisSmokeView;

        fn fixed_update(&mut self, step: &StepContext<'_>) {
            handle_debug_toggles(
                step,
                &self.overlay_enabled,
                &self.heatmap_enabled,
                &self.shadow_technique,
                false,
                &crate::settings::ControlBinds::default(),
            );
            self.cam.integrate(step.input, step.dt);
            self.debris.fixed_update(step.dt, &self.world, &self.config);
            self.upload_queue.enqueue_dirty(&mut self.world);
            let batch = self.upload_queue.take_budgeted();
            if !batch.is_empty() {
                let _ = self.upload_tx.send(batch);
            }
            if !self.logged_clean && step.tick == 60 {
                self.logged_clean = true;
                log::info!(
                    "debris tick 60: airborne={} dirty={} (must stay 0 after cut)",
                    self.debris.airborne_count(),
                    self.world.dirty_count()
                );
            }
        }

        fn snapshot(&self) -> Self::Snapshot {
            DebrisSmokeView {
                camera: self.cam.snapshot(),
                instances: self.debris.instances().into(),
                dirty_count: self.world.dirty_count() as u32,
                airborne: self.debris.airborne_count() as u32,
            }
        }
    }

    let cam = FlyCamera {
        eye: [0.0, 28.0, -55.0],
        yaw: 0.0,
        pitch: -0.4,
        ..FlyCamera::default()
    };

    let config = app_config_from_cli(&cli, "Voxel-Game (debris smoke)");
    let overlay_enabled = new_overlay_flag();
    let heatmap_enabled = Arc::new(AtomicBool::new(false));
    let shadow_technique = Arc::new(AtomicU32::new(cli.shadow.pack()));
    let initial_shadow = cli.shadow;
    let overlay_for_sim = Arc::clone(&overlay_enabled);
    let heatmap_for_sim = Arc::clone(&heatmap_enabled);
    let shadow_for_sim = Arc::clone(&shadow_technique);

    let result = app::run(
        config,
        DebrisSim {
            world,
            debris,
            config: DebrisConfig::default(),
            cam,
            upload_tx,
            upload_queue: UploadQueue::with_default_budget(),
            overlay_enabled: overlay_for_sim,
            heatmap_enabled: heatmap_for_sim,
            shadow_technique: shadow_for_sim,
            logged_clean: false,
        },
        move |surface: &SurfaceInfo<'_>| {
            DebrisSmokeRenderer::new(
                surface,
                upload_rx,
                initial,
                Arc::clone(&overlay_enabled),
                Arc::clone(&heatmap_enabled),
                Arc::clone(&shadow_technique),
                initial_shadow,
            )
        },
    );

    match result {
        Ok(reason) => {
            log::info!("Exited: {reason:?}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            log::error!("{error}");
            ExitCode::from(1)
        }
    }
}

fn run_march_smoke(cli: Cli) -> ExitCode {
    use voxel_bricks::{BrickMap, VoxelBox, VoxelPos};

    log::info!(
        "Voxel-Game {} march smoke (WP-E06)",
        env!("CARGO_PKG_VERSION")
    );

    let mut world = BrickMap::new();
    if let Err(error) = world.fill(
        VoxelBox::from_min_size(VoxelPos::new(0, 0, 0), [96, 8, 96]),
        2,
    ) {
        log::error!("test map fill failed: {error}");
        return ExitCode::from(1);
    }
    let _ = world.fill(
        VoxelBox::from_min_size(VoxelPos::new(40, 8, 40), [8, 12, 8]),
        5,
    );

    let initial = batch_all_bricks(&world);
    let (upload_tx, upload_rx) = upload_channel();

    struct MarchSim {
        cam: FlyCamera,
        _upload_tx: Sender<voxel_march::BrickUploadBatch>,
        overlay_enabled: Arc<AtomicBool>,
        heatmap_enabled: Arc<AtomicBool>,
        shadow_technique: Arc<AtomicU32>,
        logged_motion: bool,
    }

    impl Simulation for MarchSim {
        type Snapshot = CameraSnapshot;

        fn fixed_update(&mut self, step: &StepContext<'_>) {
            handle_debug_toggles(
                step,
                &self.overlay_enabled,
                &self.heatmap_enabled,
                &self.shadow_technique,
                false,
                &crate::settings::ControlBinds::default(),
            );
            self.cam.integrate(step.input, step.dt);
            let move_x = step.input.axis(KeyCode::KeyA, KeyCode::KeyD);
            let move_z = step.input.axis(KeyCode::KeyS, KeyCode::KeyW);
            let (mx, my) = step.input.mouse_delta();
            if (move_x != 0.0 || move_z != 0.0 || mx != 0.0 || my != 0.0) && !self.logged_motion {
                log::info!("march smoke input ok at tick {}", step.tick);
                self.logged_motion = true;
            }
        }

        fn snapshot(&self) -> Self::Snapshot {
            self.cam.snapshot()
        }
    }

    let config = app_config_from_cli(&cli, "Voxel-Game (march smoke)");
    let overlay_enabled = new_overlay_flag();
    let heatmap_enabled = Arc::new(AtomicBool::new(false));
    let shadow_technique = Arc::new(AtomicU32::new(cli.shadow.pack()));
    let initial_shadow = cli.shadow;
    let overlay_for_sim = Arc::clone(&overlay_enabled);
    let heatmap_for_sim = Arc::clone(&heatmap_enabled);
    let shadow_for_sim = Arc::clone(&shadow_technique);

    let result = app::run(
        config,
        MarchSim {
            cam: FlyCamera::default(),
            _upload_tx: upload_tx,
            overlay_enabled: overlay_for_sim,
            heatmap_enabled: heatmap_for_sim,
            shadow_technique: shadow_for_sim,
            logged_motion: false,
        },
        move |surface: &SurfaceInfo<'_>| {
            MarchOverlayRenderer::new(
                surface,
                upload_rx,
                initial,
                Arc::clone(&overlay_enabled),
                Arc::clone(&heatmap_enabled),
                Arc::clone(&shadow_technique),
                initial_shadow,
            )
        },
    );

    match result {
        Ok(reason) => {
            log::info!("Exited: {reason:?}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            log::error!("{error}");
            ExitCode::from(1)
        }
    }
}

fn main() -> ExitCode {
    init_logging();
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Pre-scan (D3): the build mode is extracted before the main parse loop
    // so production filtering can run; the global flag is set once, before
    // run() executes. An invalid value exits 2 like any bad argument.
    let mode = match build_mode::prescan(&args) {
        Ok(mode) => mode,
        Err(message) => {
            eprintln!("error: {message}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    build_mode::set(mode);
    match parse_args(args, build_mode::is_production()) {
        Ok(Command::Run(cli)) => run(*cli),
        Ok(Command::Help) => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("error: {message}\n\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxel_walkable_map::STOCK_MAP_ID;

    fn parse(args: &[&str]) -> Result<Command, String> {
        parse_args(args.iter().map(|arg| (*arg).to_owned()), false)
    }

    /// Parses as if `--production-mode production` had been pre-scanned.
    fn parse_production(args: &[&str]) -> Result<Command, String> {
        parse_args(args.iter().map(|arg| (*arg).to_owned()), true)
    }

    #[test]
    fn clock_args_parse() {
        let Command::Run(cli) = parse(&[
            "--time",
            "19:30",
            "--date",
            "2027-03-2",
            "--time-scale",
            "60",
            "--skip-days",
            "9",
        ])
        .unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(cli.clock.skip_days, Some(9));
        assert!(parse(&["--skip-days", "x"]).is_err());
        assert_eq!(cli.clock.time, Some((19, 30)));
        assert_eq!(cli.clock.date, Some((2027, 3, 2)));
        assert_eq!(cli.clock.scale, Some(60.0));
        assert!(parse(&["--time", "25:00"]).is_err());
        assert!(parse(&["--date", "2026-06-04"]).is_err());
        assert!(parse(&["--time-scale", "-2"]).is_err());
        assert!(parse(&["--time"]).is_err());
    }

    #[test]
    fn weather_args_parse() {
        let Command::Run(cli) =
            parse(&["--weather", "snow", "--snow-depth", "8", "--wetness", "0.4"]).unwrap()
        else {
            panic!("expected Run");
        };
        assert_eq!(cli.weather.kind, Some(voxel_weather::WeatherKind::Snow));
        assert_eq!(cli.weather.snow_depth_cm, Some(8.0));
        assert_eq!(cli.weather.wetness, Some(0.4));
        assert!(parse(&["--weather", "hail"]).is_err());
        assert!(parse(&["--snow-depth", "-3"]).is_err());
        assert!(parse(&["--wetness", "2"]).is_err());
        assert!(parse(&["--weather"]).is_err());
    }

    #[test]
    fn frames_seconds_and_capture_parse() {
        let Command::Run(cli) = parse(&[
            "--frames",
            "90",
            "--seconds",
            "2.5",
            "--capture",
            "out.ppm",
            "--stats",
            "stats.txt",
            "--demo-input",
            "--width",
            "800",
            "--height",
            "600",
            "--no-vsync",
        ])
        .unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(cli.frames, Some(90));
        assert_eq!(cli.seconds, Some(2.5));
        assert_eq!(cli.capture.as_deref(), Some("out.ppm"));
        assert_eq!(cli.stats.as_deref(), Some("stats.txt"));
        assert!(cli.demo_input);
        assert!(!cli.walkable);
        assert!(!cli.march_smoke);
        assert!(!cli.debris_smoke);
        assert_eq!((cli.width, cli.height), (800, 600));
        assert!(!cli.vsync);
        assert_eq!(capture_frame_index(&cli), Some((85, "out.ppm".to_owned())));
    }

    #[test]
    fn capture_without_a_limit_is_rejected() {
        assert!(parse(&["--capture", "x.ppm"]).is_err());
        assert!(parse(&["--capture", "x.ppm", "--seconds", "1"]).is_ok());
    }

    #[test]
    fn help_and_legacy_flags() {
        assert!(matches!(parse(&["--help"]).unwrap(), Command::Help));
        let Command::Run(cli) = parse(&["--require-nvidia", "--adapter", "RTX"]).unwrap() else {
            panic!("expected Run");
        };
        assert!(cli.policy.require_nvidia_discrete);
        assert_eq!(cli.policy.name_filter.as_deref(), Some("RTX"));
        let Command::Run(cli) = parse(&["--march-smoke"]).unwrap() else {
            panic!("expected Run");
        };
        assert!(cli.march_smoke);
        let Command::Run(cli) = parse(&["--walkable"]).unwrap() else {
            panic!("expected Run");
        };
        assert!(cli.walkable);
        assert_eq!(cli.shadow, ShadowTechnique::Cascades);
        let Command::Run(cli) = parse(&["--shadow", "off"]).unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(cli.shadow, ShadowTechnique::Off);
        let Command::Run(cli) = parse(&["--shadow", "ray-taps"]).unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(cli.shadow, ShadowTechnique::RayTaps);
        assert!(parse(&["--shadow", "nope"]).is_err());
        let Command::Run(cli) = parse(&["--debris-smoke"]).unwrap() else {
            panic!("expected Run");
        };
        assert!(cli.debris_smoke);
        let Command::Run(cli) = parse(&["--ui-screen", "shop-seeds"]).unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(cli.ui_screen, UiScreen::ShopSeeds);
        assert!(parse(&["--ui-screen", "shop-tractors"]).is_ok());
        assert!(parse(&["--ui-screen", "shop-attachments"]).is_ok());
    }

    #[test]
    fn dev_menu_arguments_parse() {
        use crate::session::dev_menu::DevTab;
        let Command::Run(cli) = parse(&["--dev-menu", "--dev-tab", "teleport"]).unwrap() else {
            panic!("expected Run");
        };
        assert!(cli.dev_menu && cli.walkable);
        assert_eq!(cli.dev_tab, DevTab::Teleport);
        let Command::Run(cli) = parse(&["--ui-screen", "dev-menu"]).unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(cli.ui_screen, UiScreen::DevMenu);
        assert_eq!(cli.dev_tab, DevTab::Time);
        assert!(parse(&["--dev-tab", "nope"]).is_err());
    }

    #[test]
    fn production_mode_argument_parse() {
        // R1.1: the flag itself parses in both modes; invalid values fail.
        let Command::Run(cli) = parse(&["--production-mode", "devbuild"]).unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(cli.frames, None);
        assert!(parse(&["--production-mode", "production"]).is_ok());
        assert!(parse(&["--production-mode", "PRODUCTION"]).is_ok());
        assert!(parse(&["--production-mode", "nope"]).is_err());
        assert!(parse(&["--production-mode"]).is_err());
        // The value may not look like another flag.
        assert!(parse(&["--production-mode", "--frames", "5"]).is_err());
    }

    #[test]
    fn production_silently_ignores_dev_args_with_their_values() {
        // R1.2: every dev/test argument is ignored together with its value;
        // zero side effects — nothing is stored, nothing is created.
        let Command::Run(cli) = parse_production(&[
            "--production-mode",
            "production",
            "--frames",
            "90",
            "--seconds",
            "2.5",
            "--capture",
            "out.ppm",
            "--capture-frame",
            "3",
            "--stats",
            "stats.txt",
            "--width",
            "800",
            "--height",
            "600",
            "--demo-input",
            "--walkable",
            "--dev-menu",
            "--dev-tab",
            "teleport",
            "--ui-screen",
            "dev-menu",
            "--regen-map",
            "--test-map",
            "--mow-field",
            "--shadow",
            "off",
            "--camera",
            "0,2,0,90,0",
            "--lod-views",
            "aerial_70m",
            "--lod-configs",
            "both",
            "--time",
            "19:30",
            "--date",
            "2027-03-2",
            "--skip-days",
            "9",
            "--time-scale",
            "60",
            "--weather",
            "snow",
            "--snow-depth",
            "8",
            "--wetness",
            "0.4",
            "--upscaling",
            "spatial",
            "--view-distance",
            "far",
            "--world-cache",
            "4",
            "--far-lod",
            "on",
            "--brick-lod",
            "off",
            "--field-proxy",
            "on",
            "--far-lod-distance",
            "1.5",
            "--render-distance",
            "1.5",
            "--lod-distance",
            "1.5",
            "--render-scale",
            "0.75",
            "--lod-tint",
            "--no-overlay",
            "--no-vsync",
            "--require-nvidia",
            "--adapter",
            "RTX",
            "--march-smoke",
            "--debris-smoke",
            "--totally-unknown-flag",
        ])
        .unwrap() else {
            panic!("expected Run");
        };
        // Everything stayed at its devbuild default.
        assert_eq!(cli.frames, None);
        assert_eq!(cli.seconds, None);
        assert!(cli.capture.is_none());
        assert!(cli.capture_frame.is_none());
        assert!(cli.stats.is_none());
        assert!(!cli.demo_input);
        assert!(!cli.walkable);
        assert!(!cli.dev_menu);
        assert!(!cli.march_smoke);
        assert!(!cli.debris_smoke);
        // `--no-vsync` was ignored: vsync stays at its default.
        assert!(cli.vsync);
        assert!(!cli.policy.require_nvidia_discrete);
        assert!(cli.policy.name_filter.is_none());
        assert_eq!(cli.shadow, ShadowTechnique::Cascades);
        assert_eq!(cli.ui_screen, UiScreen::Default);
        assert_eq!(cli.width, app::DEFAULT_WIDTH);
        assert_eq!(cli.height, app::DEFAULT_HEIGHT);
        assert!(cli.overrides.is_empty());
        assert!(cli.clock.is_empty());
        assert!(cli.weather.is_empty());
        // No dev-only statics were touched (zero side effects).
        assert!(!crate::loading::REGEN_MAP.load(Ordering::Relaxed));
        assert!(!crate::loading::TEST_MAP.load(Ordering::Relaxed));
        assert!(!crate::loading::MOW_FIELD.load(Ordering::Relaxed));
        assert!(crate::shots::PLAY_SHOTS.get().is_none());
        assert!(crate::tractor_shots::TRACTOR_SHOTS.get().is_none());
        assert!(crate::lod_shots::LOD_SHOTS.get().is_none());
        assert!(crate::lod_shots::VIEW_FILTER.get().is_none());
        assert!(crate::lod_shots::CONFIG_FILTER.get().is_none());
    }

    #[test]
    fn production_does_not_create_shot_dirs() {
        // R1.2: `--play-shots` / `--lod-shots` create their folder while
        // parsing in devbuild; in production they must not.
        let dir = std::env::temp_dir().join(format!(
            "voxel_prod_ignore_shots_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let dir_str = dir.to_str().expect("temp path is UTF-8");
        let _ = std::fs::remove_dir_all(&dir);
        let Command::Run(_) =
            parse_production(&["--play-shots", dir_str, "--lod-shots", dir_str]).unwrap()
        else {
            panic!("expected Run");
        };
        assert!(
            !dir.exists(),
            "production must not create the shots folder {dir_str:?}"
        );
    }

    #[test]
    fn production_help_and_mode_still_act() {
        // R1.2: only -h/--help and --production-mode act in production.
        assert!(matches!(
            parse_production(&["--help"]).unwrap(),
            Command::Help
        ));
        assert!(matches!(parse_production(&["-h"]).unwrap(), Command::Help));
        assert!(matches!(
            parse_production(&["--frames", "5", "--help"]).unwrap(),
            Command::Help
        ));
        let Command::Run(_) = parse_production(&["--production-mode", "production"]).unwrap()
        else {
            panic!("expected Run");
        };
        assert!(parse_production(&["--production-mode", "nope"]).is_err());
        assert!(parse_production(&["--production-mode"]).is_err());
    }

    #[test]
    fn takes_value_covers_the_dev_arg_list() {
        for arg in [
            "--frames",
            "--capture",
            "--camera",
            "--lod-shots",
            "--ui-screen",
            "--time",
            "--dev-tab",
            "--adapter",
        ] {
            assert!(takes_value(arg), "{arg} takes a value");
        }
        for arg in [
            "--walkable",
            "--dev-menu",
            "--regen-map",
            "--test-map",
            "--mow-field",
            "--no-vsync",
            "--lod-tint",
            "--no-overlay",
            "--march-smoke",
            "--debris-smoke",
            "--demo-input",
            "--require-nvidia",
        ] {
            assert!(!takes_value(arg), "{arg} takes no value");
        }
        assert!(!takes_value("--help"));
        assert!(!takes_value("--production-mode"));
    }

    #[test]
    fn f3_toggles_overlay_flag_on_by_default() {
        use overlay::apply_f3_toggle;
        let flag = new_overlay_flag();
        assert!(flag.load(Ordering::SeqCst));
        assert!(!apply_f3_toggle(&flag, true));
        assert!(!flag.load(Ordering::SeqCst));
        assert!(apply_f3_toggle(&flag, true));
        assert!(flag.load(Ordering::SeqCst));
        assert!(apply_f3_toggle(&flag, false));
    }

    #[test]
    fn demo_script_includes_f3_tap() {
        let cli = Cli {
            demo_input: true,
            ..Cli::default()
        };
        let script = build_script(&cli).expect("demo script");
        let debug = format!("{script:?}");
        assert!(
            debug.contains("F3") || debug.contains("f3"),
            "expected F3 in script debug: {debug}"
        );
    }

    #[test]
    fn demo_script_level_pitch_and_stays_on_pad() {
        use voxel_player::{PlayerConfig, PlayerController, PlayerInput};

        let cli = Cli {
            demo_input: true,
            ..Cli::default()
        };
        let script = build_script(&cli).expect("demo script");
        let debug = format!("{script:?}");
        assert!(
            !debug.contains("MouseMotion") && !debug.contains("dy:"),
            "horizon FP demo must not script look-down: {debug}"
        );

        // Integrate the same W hold duration against realistic walk speed.
        let config = PlayerConfig::default();
        let walk_vps = config.walk_speed;
        let hold_s = 0.200_f32;
        let north = walk_vps * hold_s;
        // Spawn is in the flat farmyard (z = −4810); the yard's north edge is z = −4760.
        let end_z = -4810.0 + north;
        assert!(
            end_z < -4760.0,
            "demo W hold must stay in the flat farmyard (end_z={end_z}, walk={walk_vps} vox/s)"
        );

        let eye_m = voxel_bricks::voxels_to_meters(config.eye_height);
        assert!(
            (1.55..1.65).contains(&eye_m),
            "expected ~1.6 m eye height, got {eye_m} m ({} voxels)",
            config.eye_height
        );

        // Level pitch: upper FOV looks at sky, lower FOV hits the pad.
        let player = PlayerController::with_default_config([0.0, 1.0, -20.0], 0.0);
        assert_eq!(player.pitch(), 0.0);
        let pose = player.camera_pose();
        let cam = voxel_march::CameraSnapshot::from_pose(pose.eye, pose.yaw, pose.pitch);
        let aspect = 16.0 / 9.0;
        let fov = 70.0_f32.to_radians();
        let top = cam.primary_ray_dir(0.0, 1.0, aspect, fov);
        let bottom = cam.primary_ray_dir(0.0, -1.0, aspect, fov);
        assert!(
            top.y > 0.3,
            "top FOV must look up at pitch=0, elev={}",
            top.y.asin().to_degrees()
        );
        assert!(
            bottom.y < -0.3,
            "bottom FOV must look down, elev={}",
            bottom.y.asin().to_degrees()
        );

        let map = shared_map();
        let mut grounded =
            PlayerController::with_default_config(map.meta.spawn.position_voxels, 0.0);
        grounded.fixed_update(1.0 / 60.0, &PlayerInput::default(), &map.world);
        let down = voxel_march::CameraSnapshot::from_pose(
            grounded.camera_pose().eye,
            grounded.yaw(),
            -0.55,
        );
        assert!(
            voxel_march::trace_camera_center(&map.world, down, aspect).is_some(),
            "standing eye looking down must hit walkable ground"
        );
    }

    /// One farm build shared by this module's tests. The full farm needs
    /// ~2.5 GB of RAM, so this builds the landmarks region (farmyard, spawn,
    /// garage, silo; cubes match the full map).
    fn shared_map() -> &'static WalkableMap {
        static MAP: std::sync::OnceLock<WalkableMap> = std::sync::OnceLock::new();
        MAP.get_or_init(|| {
            voxel_walkable_map::build_walkable_map_region(
                0,
                voxel_walkable_map::MapRegion::landmarks(),
            )
        })
    }

    #[test]
    fn walkable_map_stock_id() {
        let map = shared_map();
        assert_eq!(map.meta.stock_map_id, STOCK_MAP_ID);
        assert!(map.world.brick_count() > 100);
        let l = map.meta.landmarks;
        let feet = map.meta.spawn.position_voxels;
        assert_eq!(
            [
                feet[0].floor() as i32,
                feet[1] as i32,
                feet[2].floor() as i32
            ],
            [l.spawn_air.x, l.spawn_air.y, l.spawn_air.z]
        );
    }
}
