//! Persistent player settings (`settings.json` in the OS config dir).
//!
//! Video knobs apply live where the engine already exposes them. Audio
//! volumes persist even though playback is not wired yet.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use voxel_engine::input::KeyCode;
use voxel_march::{ShadowQuality, ShadowTechnique, VisualFx};

/// Default vertical FOV used by the marcher.
pub const DEFAULT_FOV: f32 = 70.0;
/// Owner cap: FOV up to +20%.
pub const MAX_FOV: f32 = 84.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SettingsCategory {
    #[default]
    Video,
    /// Colour, anti-aliasing, sun rays and clouds.
    Effects,
    /// Far LOD switches (brick boxes, field proxy, distance, debug tint).
    Lod,
    Audio,
    Controls,
    Controller,
    SteeringWheel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TransmissionMode {
    #[default]
    Automatic,
    Sequential,
    HShifter,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WheelSettings {
    pub selected_device: Option<String>,
    pub steering_axis: Option<u8>,
    pub accelerator_axis: Option<u8>,
    pub brake_axis: Option<u8>,
    pub clutch_axis: Option<u8>,
    pub steering_offset: f32,
    pub steering_invert: bool,
    pub button_bindings: Vec<voxel_input::wheel::WheelButtonBinding>,
    pub accelerator: voxel_input::bindings::PedalConfig,
    pub brake: voxel_input::bindings::PedalConfig,
    pub clutch: voxel_input::bindings::PedalConfig,
    pub steering: voxel_input::bindings::SteerConfig,
    pub transmission: TransmissionMode,
    pub ffb: voxel_input::ffb::FfbSettings,
}

impl WheelSettings {
    pub fn profile(&self) -> voxel_input::wheel::WheelProfile {
        voxel_input::wheel::WheelProfile {
            selected_device: self.selected_device.clone(),
            steering_axis: self.steering_axis,
            accelerator_axis: self.accelerator_axis,
            brake_axis: self.brake_axis,
            clutch_axis: self
                .clutch_axis
                .filter(|_| self.transmission == TransmissionMode::HShifter),
            accelerator: self.accelerator,
            brake: self.brake,
            clutch: self.clutch,
            steering: self.steering,
            steering_offset: self.steering_offset,
            steering_invert: self.steering_invert,
            button_bindings: self.button_bindings.clone(),
        }
    }
}

// Steering defaults to X. Pedals deliberately remain unbound until captured.
impl Default for WheelSettings {
    fn default() -> Self {
        Self {
            selected_device: None,
            steering_axis: Some(0),
            accelerator_axis: None,
            brake_axis: None,
            clutch_axis: None,
            steering_offset: 0.0,
            steering_invert: false,
            button_bindings: Vec::new(),
            accelerator: Default::default(),
            brake: Default::default(),
            clutch: Default::default(),
            steering: Default::default(),
            transmission: Default::default(),
            ffb: Default::default(),
        }
    }
}

/// One rebindable action shown on the Controls tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BindAction {
    MoveForward,
    MoveBack,
    MoveLeft,
    MoveRight,
    Sprint,
    Jump,
    Pause,
    Overlay,
    Heatmap,
    CycleShadows,
    Map,
    Interact,
    Engine,
    VehicleCamera,
    Hitch,
    Fold,
    SeedType,
    /// Harvester header on / off.
    Header,
    /// Harvester unloading auger.
    Auger,
    /// Harvester header down / up.
    LowerHeader,
    /// Pour the harvester tank through the auger, or swing the grass
    /// collector's discharge elevator out / in.
    Dump,
    /// At the house: skip forward until the wheat is ripe.
    WaitRipe,
    /// Per-field progress panel.
    FarmPanel,
    /// The full quest chain.
    QuestLog,
    MenuUp,
    MenuDown,
    MenuUpAlt,
    MenuDownAlt,
    Confirm,
    ConfirmAlt,
    SettingsTab,
    /// F8 developer menu (`docs/ux/DEV_MENU.md`).
    DevMenu,
}

impl BindAction {
    pub const ALL: [BindAction; 32] = [
        BindAction::MoveForward,
        BindAction::MoveBack,
        BindAction::MoveLeft,
        BindAction::MoveRight,
        BindAction::Sprint,
        BindAction::Jump,
        BindAction::Pause,
        BindAction::Overlay,
        BindAction::Heatmap,
        BindAction::CycleShadows,
        BindAction::Map,
        BindAction::Interact,
        BindAction::Engine,
        BindAction::VehicleCamera,
        BindAction::Hitch,
        BindAction::Fold,
        BindAction::SeedType,
        BindAction::Header,
        BindAction::Auger,
        BindAction::LowerHeader,
        BindAction::Dump,
        BindAction::WaitRipe,
        BindAction::FarmPanel,
        BindAction::QuestLog,
        BindAction::MenuUp,
        BindAction::MenuDown,
        BindAction::MenuUpAlt,
        BindAction::MenuDownAlt,
        BindAction::Confirm,
        BindAction::ConfirmAlt,
        BindAction::SettingsTab,
        BindAction::DevMenu,
    ];

    pub fn label(self) -> &'static str {
        match self {
            BindAction::MoveForward => "Move Forward",
            BindAction::MoveBack => "Move Back",
            BindAction::MoveLeft => "Move Left",
            BindAction::MoveRight => "Move Right",
            BindAction::Sprint => "Sprint",
            BindAction::Jump => "Jump",
            BindAction::Pause => "Pause",
            BindAction::Overlay => "Performance Overlay",
            BindAction::Heatmap => "Ray-step Heatmap",
            BindAction::CycleShadows => "Cycle Shadows",
            BindAction::Map => "Map",
            BindAction::Interact => "Enter / Exit Vehicle",
            BindAction::Engine => "Vehicle Engine On / Off",
            BindAction::VehicleCamera => "Vehicle Camera",
            BindAction::Hitch => "Attach / Detach Implement or Header",
            BindAction::Fold => "Fold / Unfold (Raise / Lower) Implement",
            BindAction::SeedType => "Seed Type (Seed Drill)",
            BindAction::Header => "Harvester Header / Implement On / Off",
            BindAction::Auger => "Harvester Unloading Auger",
            BindAction::LowerHeader => "Harvester Header Lower / Raise",
            BindAction::Dump => "Unload (Harvester Dump / Collector Elevator)",
            BindAction::WaitRipe => "Wait Until Ripe (House)",
            BindAction::FarmPanel => "Farm Panel",
            BindAction::QuestLog => "Quest Log",
            BindAction::MenuUp => "Menu Up",
            BindAction::MenuDown => "Menu Down",
            BindAction::MenuUpAlt => "Menu Up (alternate)",
            BindAction::MenuDownAlt => "Menu Down (alternate)",
            BindAction::Confirm => "Confirm",
            BindAction::ConfirmAlt => "Confirm (alternate)",
            BindAction::SettingsTab => "Next Settings Tab",
            BindAction::DevMenu => "Developer Menu",
        }
    }
}

/// Keyboard bindings. Stored as KeyCode debug names so the file stays readable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControlBinds {
    pub move_forward: String,
    pub move_back: String,
    pub move_left: String,
    pub move_right: String,
    pub sprint: String,
    pub jump: String,
    pub pause: String,
    pub overlay: String,
    pub heatmap: String,
    pub cycle_shadows: String,
    #[serde(default = "default_map_key")]
    pub map: String,
    #[serde(default = "default_interact_key")]
    pub interact: String,
    #[serde(default = "default_engine_key")]
    pub engine: String,
    #[serde(default = "default_vehicle_camera_key")]
    pub vehicle_camera: String,
    #[serde(default = "default_hitch_key")]
    pub hitch: String,
    #[serde(default = "default_fold_key")]
    pub fold: String,
    #[serde(default = "default_seed_key")]
    pub seed_type: String,
    #[serde(default = "default_header_key")]
    pub header: String,
    #[serde(default = "default_auger_key")]
    pub auger: String,
    #[serde(default = "default_lower_header_key")]
    pub lower_header: String,
    #[serde(default = "default_dump_key")]
    pub dump: String,
    #[serde(default = "default_wait_ripe_key")]
    pub wait_ripe: String,
    #[serde(default = "default_farm_panel_key")]
    pub farm_panel: String,
    #[serde(default = "default_quest_log_key")]
    pub quest_log: String,
    pub menu_up: String,
    pub menu_down: String,
    pub menu_up_alt: String,
    pub menu_down_alt: String,
    pub confirm: String,
    pub confirm_alt: String,
    pub settings_tab: String,
    #[serde(default = "default_dev_menu_key")]
    pub dev_menu: String,
}

impl Default for ControlBinds {
    fn default() -> Self {
        Self {
            move_forward: key_id(KeyCode::KeyW),
            move_back: key_id(KeyCode::KeyS),
            move_left: key_id(KeyCode::KeyA),
            move_right: key_id(KeyCode::KeyD),
            sprint: key_id(KeyCode::ShiftLeft),
            jump: key_id(KeyCode::Space),
            pause: key_id(KeyCode::Escape),
            overlay: key_id(KeyCode::F3),
            heatmap: key_id(KeyCode::F4),
            cycle_shadows: key_id(KeyCode::F5),
            map: default_map_key(),
            interact: default_interact_key(),
            engine: default_engine_key(),
            vehicle_camera: default_vehicle_camera_key(),
            hitch: default_hitch_key(),
            fold: default_fold_key(),
            seed_type: default_seed_key(),
            header: default_header_key(),
            auger: default_auger_key(),
            lower_header: default_lower_header_key(),
            dump: default_dump_key(),
            wait_ripe: default_wait_ripe_key(),
            farm_panel: default_farm_panel_key(),
            quest_log: default_quest_log_key(),
            menu_up: key_id(KeyCode::ArrowUp),
            menu_down: key_id(KeyCode::ArrowDown),
            menu_up_alt: key_id(KeyCode::KeyW),
            menu_down_alt: key_id(KeyCode::KeyS),
            confirm: key_id(KeyCode::Enter),
            confirm_alt: key_id(KeyCode::Space),
            settings_tab: key_id(KeyCode::Tab),
            dev_menu: default_dev_menu_key(),
        }
    }
}

impl ControlBinds {
    pub fn key(&self, action: BindAction) -> KeyCode {
        key_from_id(self.id(action)).unwrap_or_else(|| Self::fallback_key(action))
    }

    fn fallback_key(action: BindAction) -> KeyCode {
        match action {
            BindAction::MoveForward => KeyCode::KeyW,
            BindAction::MoveBack => KeyCode::KeyS,
            BindAction::MoveLeft => KeyCode::KeyA,
            BindAction::MoveRight => KeyCode::KeyD,
            BindAction::Sprint => KeyCode::ShiftLeft,
            BindAction::Jump => KeyCode::Space,
            BindAction::Pause => KeyCode::Escape,
            BindAction::Overlay => KeyCode::F3,
            BindAction::Heatmap => KeyCode::F4,
            BindAction::CycleShadows => KeyCode::F5,
            BindAction::Map => KeyCode::KeyM,
            BindAction::Interact => KeyCode::KeyF,
            BindAction::Engine => KeyCode::KeyE,
            BindAction::VehicleCamera => KeyCode::KeyV,
            BindAction::Hitch => KeyCode::KeyH,
            BindAction::Fold => KeyCode::KeyX,
            BindAction::SeedType => KeyCode::KeyG,
            BindAction::Header => KeyCode::KeyR,
            BindAction::Auger => KeyCode::KeyT,
            BindAction::LowerHeader => KeyCode::KeyL,
            BindAction::Dump => KeyCode::KeyU,
            BindAction::WaitRipe => KeyCode::KeyN,
            BindAction::FarmPanel => KeyCode::KeyP,
            BindAction::QuestLog => KeyCode::KeyJ,
            BindAction::MenuUp => KeyCode::ArrowUp,
            BindAction::MenuDown => KeyCode::ArrowDown,
            BindAction::MenuUpAlt => KeyCode::KeyW,
            BindAction::MenuDownAlt => KeyCode::KeyS,
            BindAction::Confirm => KeyCode::Enter,
            BindAction::ConfirmAlt => KeyCode::Space,
            BindAction::SettingsTab => KeyCode::Tab,
            BindAction::DevMenu => KeyCode::F8,
        }
    }

    pub fn id(&self, action: BindAction) -> &str {
        match action {
            BindAction::MoveForward => &self.move_forward,
            BindAction::MoveBack => &self.move_back,
            BindAction::MoveLeft => &self.move_left,
            BindAction::MoveRight => &self.move_right,
            BindAction::Sprint => &self.sprint,
            BindAction::Jump => &self.jump,
            BindAction::Pause => &self.pause,
            BindAction::Overlay => &self.overlay,
            BindAction::Heatmap => &self.heatmap,
            BindAction::CycleShadows => &self.cycle_shadows,
            BindAction::Map => &self.map,
            BindAction::Interact => &self.interact,
            BindAction::Engine => &self.engine,
            BindAction::VehicleCamera => &self.vehicle_camera,
            BindAction::Hitch => &self.hitch,
            BindAction::Fold => &self.fold,
            BindAction::SeedType => &self.seed_type,
            BindAction::Header => &self.header,
            BindAction::Auger => &self.auger,
            BindAction::LowerHeader => &self.lower_header,
            BindAction::Dump => &self.dump,
            BindAction::WaitRipe => &self.wait_ripe,
            BindAction::FarmPanel => &self.farm_panel,
            BindAction::QuestLog => &self.quest_log,
            BindAction::MenuUp => &self.menu_up,
            BindAction::MenuDown => &self.menu_down,
            BindAction::MenuUpAlt => &self.menu_up_alt,
            BindAction::MenuDownAlt => &self.menu_down_alt,
            BindAction::Confirm => &self.confirm,
            BindAction::ConfirmAlt => &self.confirm_alt,
            BindAction::SettingsTab => &self.settings_tab,
            BindAction::DevMenu => &self.dev_menu,
        }
    }

    fn id_mut(&mut self, action: BindAction) -> &mut String {
        match action {
            BindAction::MoveForward => &mut self.move_forward,
            BindAction::MoveBack => &mut self.move_back,
            BindAction::MoveLeft => &mut self.move_left,
            BindAction::MoveRight => &mut self.move_right,
            BindAction::Sprint => &mut self.sprint,
            BindAction::Jump => &mut self.jump,
            BindAction::Pause => &mut self.pause,
            BindAction::Overlay => &mut self.overlay,
            BindAction::Heatmap => &mut self.heatmap,
            BindAction::CycleShadows => &mut self.cycle_shadows,
            BindAction::Map => &mut self.map,
            BindAction::Interact => &mut self.interact,
            BindAction::Engine => &mut self.engine,
            BindAction::VehicleCamera => &mut self.vehicle_camera,
            BindAction::Hitch => &mut self.hitch,
            BindAction::Fold => &mut self.fold,
            BindAction::SeedType => &mut self.seed_type,
            BindAction::Header => &mut self.header,
            BindAction::Auger => &mut self.auger,
            BindAction::LowerHeader => &mut self.lower_header,
            BindAction::Dump => &mut self.dump,
            BindAction::WaitRipe => &mut self.wait_ripe,
            BindAction::FarmPanel => &mut self.farm_panel,
            BindAction::QuestLog => &mut self.quest_log,
            BindAction::MenuUp => &mut self.menu_up,
            BindAction::MenuDown => &mut self.menu_down,
            BindAction::MenuUpAlt => &mut self.menu_up_alt,
            BindAction::MenuDownAlt => &mut self.menu_down_alt,
            BindAction::Confirm => &mut self.confirm,
            BindAction::ConfirmAlt => &mut self.confirm_alt,
            BindAction::SettingsTab => &mut self.settings_tab,
            BindAction::DevMenu => &mut self.dev_menu,
        }
    }

    /// Assign `key` to `action`. If another action already uses it, swap.
    pub fn bind(&mut self, action: BindAction, key: KeyCode) {
        let new_id = key_id(key);
        let previous = self.id(action).to_owned();
        if let Some(other) = BindAction::ALL
            .into_iter()
            .find(|other| *other != action && self.id(*other) == new_id)
        {
            *self.id_mut(other) = previous;
        }
        *self.id_mut(action) = new_id;
    }

    pub fn clamp(&mut self) {
        let defaults = ControlBinds::default();
        for action in BindAction::ALL {
            if key_from_id(self.id(action)).is_none() {
                *self.id_mut(action) = defaults.id(action).to_owned();
            }
        }
        // A file from before these actions may already use their keys.
        for action in [BindAction::LowerHeader, BindAction::Dump] {
            let taken = |binds: &Self, id: &str| {
                BindAction::ALL
                    .into_iter()
                    .any(|other| other != action && binds.id(other) == id)
            };
            if taken(self, self.id(action))
                && let Some(free) = BINDABLE
                    .iter()
                    .skip(1)
                    .map(|&key| key_id(key))
                    .find(|id| !taken(self, id))
            {
                *self.id_mut(action) = free;
            }
        }
    }
}

fn default_map_key() -> String {
    key_id(KeyCode::KeyM)
}
fn default_interact_key() -> String {
    key_id(KeyCode::KeyF)
}
fn default_engine_key() -> String {
    key_id(KeyCode::KeyE)
}
fn default_vehicle_camera_key() -> String {
    key_id(KeyCode::KeyV)
}
fn default_hitch_key() -> String {
    key_id(KeyCode::KeyH)
}
fn default_fold_key() -> String {
    key_id(KeyCode::KeyX)
}
fn default_seed_key() -> String {
    key_id(KeyCode::KeyG)
}
fn default_header_key() -> String {
    key_id(KeyCode::KeyR)
}
fn default_auger_key() -> String {
    key_id(KeyCode::KeyT)
}
fn default_lower_header_key() -> String {
    key_id(KeyCode::KeyL)
}
fn default_dump_key() -> String {
    key_id(KeyCode::KeyU)
}
fn default_wait_ripe_key() -> String {
    key_id(KeyCode::KeyN)
}
fn default_farm_panel_key() -> String {
    key_id(KeyCode::KeyP)
}
fn default_quest_log_key() -> String {
    key_id(KeyCode::KeyJ)
}
fn default_dev_menu_key() -> String {
    key_id(KeyCode::F8)
}

pub fn key_id(key: KeyCode) -> String {
    format!("{key:?}")
}

pub fn key_label(key: KeyCode) -> String {
    match key {
        KeyCode::KeyA => "A".into(),
        KeyCode::KeyB => "B".into(),
        KeyCode::KeyC => "C".into(),
        KeyCode::KeyD => "D".into(),
        KeyCode::KeyE => "E".into(),
        KeyCode::KeyF => "F".into(),
        KeyCode::KeyG => "G".into(),
        KeyCode::KeyH => "H".into(),
        KeyCode::KeyI => "I".into(),
        KeyCode::KeyJ => "J".into(),
        KeyCode::KeyK => "K".into(),
        KeyCode::KeyL => "L".into(),
        KeyCode::KeyM => "M".into(),
        KeyCode::KeyN => "N".into(),
        KeyCode::KeyO => "O".into(),
        KeyCode::KeyP => "P".into(),
        KeyCode::KeyQ => "Q".into(),
        KeyCode::KeyR => "R".into(),
        KeyCode::KeyS => "S".into(),
        KeyCode::KeyT => "T".into(),
        KeyCode::KeyU => "U".into(),
        KeyCode::KeyV => "V".into(),
        KeyCode::KeyW => "W".into(),
        KeyCode::KeyX => "X".into(),
        KeyCode::KeyY => "Y".into(),
        KeyCode::KeyZ => "Z".into(),
        KeyCode::Digit0 => "0".into(),
        KeyCode::Digit1 => "1".into(),
        KeyCode::Digit2 => "2".into(),
        KeyCode::Digit3 => "3".into(),
        KeyCode::Digit4 => "4".into(),
        KeyCode::Digit5 => "5".into(),
        KeyCode::Digit6 => "6".into(),
        KeyCode::Digit7 => "7".into(),
        KeyCode::Digit8 => "8".into(),
        KeyCode::Digit9 => "9".into(),
        KeyCode::Space => "Space".into(),
        KeyCode::Enter => "Enter".into(),
        KeyCode::Escape => "Esc".into(),
        KeyCode::Tab => "Tab".into(),
        KeyCode::ShiftLeft => "Left Shift".into(),
        KeyCode::ShiftRight => "Right Shift".into(),
        KeyCode::ControlLeft => "Left Ctrl".into(),
        KeyCode::ControlRight => "Right Ctrl".into(),
        KeyCode::AltLeft => "Left Alt".into(),
        KeyCode::AltRight => "Right Alt".into(),
        KeyCode::ArrowUp => "Up".into(),
        KeyCode::ArrowDown => "Down".into(),
        KeyCode::ArrowLeft => "Left".into(),
        KeyCode::ArrowRight => "Right".into(),
        KeyCode::F1 => "F1".into(),
        KeyCode::F2 => "F2".into(),
        KeyCode::F3 => "F3".into(),
        KeyCode::F4 => "F4".into(),
        KeyCode::F5 => "F5".into(),
        KeyCode::F6 => "F6".into(),
        KeyCode::F7 => "F7".into(),
        KeyCode::F8 => "F8".into(),
        KeyCode::F9 => "F9".into(),
        KeyCode::F10 => "F10".into(),
        KeyCode::F11 => "F11".into(),
        KeyCode::F12 => "F12".into(),
        other => format!("{other:?}"),
    }
}

fn key_from_id(id: &str) -> Option<KeyCode> {
    BINDABLE.iter().copied().find(|key| key_id(*key) == id)
}

/// Keys the rebind prompt can assign. Escape cancels the prompt, so a new
/// bind cannot be Escape, but the default Pause key is still Escape.
pub const BINDABLE: &[KeyCode] = &[
    KeyCode::Escape,
    KeyCode::KeyA,
    KeyCode::KeyB,
    KeyCode::KeyC,
    KeyCode::KeyD,
    KeyCode::KeyE,
    KeyCode::KeyF,
    KeyCode::KeyG,
    KeyCode::KeyH,
    KeyCode::KeyI,
    KeyCode::KeyJ,
    KeyCode::KeyK,
    KeyCode::KeyL,
    KeyCode::KeyM,
    KeyCode::KeyN,
    KeyCode::KeyO,
    KeyCode::KeyP,
    KeyCode::KeyQ,
    KeyCode::KeyR,
    KeyCode::KeyS,
    KeyCode::KeyT,
    KeyCode::KeyU,
    KeyCode::KeyV,
    KeyCode::KeyW,
    KeyCode::KeyX,
    KeyCode::KeyY,
    KeyCode::KeyZ,
    KeyCode::Digit0,
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
    KeyCode::Space,
    KeyCode::Enter,
    KeyCode::Tab,
    KeyCode::ShiftLeft,
    KeyCode::ShiftRight,
    KeyCode::ControlLeft,
    KeyCode::ControlRight,
    KeyCode::AltLeft,
    KeyCode::AltRight,
    KeyCode::ArrowUp,
    KeyCode::ArrowDown,
    KeyCode::ArrowLeft,
    KeyCode::ArrowRight,
    KeyCode::F1,
    KeyCode::F2,
    KeyCode::F3,
    KeyCode::F4,
    KeyCode::F5,
    KeyCode::F6,
    KeyCode::F7,
    KeyCode::F8,
    KeyCode::F9,
    KeyCode::F10,
    KeyCode::F11,
    KeyCode::F12,
    KeyCode::Backspace,
    KeyCode::Minus,
    KeyCode::Equal,
    KeyCode::BracketLeft,
    KeyCode::BracketRight,
    KeyCode::Backslash,
    KeyCode::Semicolon,
    KeyCode::Quote,
    KeyCode::Comma,
    KeyCode::Period,
    KeyCode::Slash,
    KeyCode::Backquote,
];

pub fn snap_step(value: f32, min: f32, max: f32, step: f32) -> f32 {
    let steps = ((value - min) / step).round();
    let snapped = min + steps * step;
    ((snapped * 1000.0).round() / 1000.0).clamp(min, max)
}

fn default_sensitivity() -> f32 {
    1.0
}

fn default_shadow_distance() -> f32 {
    1.0
}

fn default_hq_shadow() -> u32 {
    1
}

/// Sample counts for the sun-ray levels Off / Low / Medium / High.
pub const SUN_RAY_SAMPLES: [u32; 4] = [0, 16, 32, 48];

/// The "Effects" tab. Defaults are the warm look.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EffectsSettings {
    /// Master switch for the final pass (not clouds).
    pub post_fx: bool,
    pub fxaa: bool,
    /// 0..1.
    pub sharpness: f32,
    /// 0..1.
    pub warmth: f32,
    /// 0.5..1.6, 1 = unchanged.
    pub saturation: f32,
    /// 0.8..1.3, 1 = unchanged.
    pub contrast: f32,
    /// 0..1.
    pub vignette: f32,
    /// 0..1.
    pub bloom: f32,
    /// Index into [`SUN_RAY_SAMPLES`].
    pub sun_rays: u32,
    /// 0..1.
    pub ray_strength: f32,
    /// 0..0.6: clouds shown even in clear weather.
    pub fair_clouds: f32,
    /// 0..1: how dark cloud shadows are.
    pub cloud_shadows: f32,
}

impl Default for EffectsSettings {
    fn default() -> Self {
        Self {
            post_fx: true,
            fxaa: true,
            sharpness: 0.40,
            warmth: 0.45,
            saturation: 1.15,
            contrast: 1.05,
            vignette: 0.30,
            bloom: 0.25,
            sun_rays: 2,
            ray_strength: 0.60,
            fair_clouds: 0.40,
            cloud_shadows: 0.55,
        }
    }
}

impl EffectsSettings {
    pub fn clamp(&mut self) {
        let unit = |v: f32| snap_step(v, 0.0, 1.0, 0.05);
        self.sharpness = unit(self.sharpness);
        self.warmth = unit(self.warmth);
        self.saturation = snap_step(self.saturation, 0.50, 1.60, 0.05);
        self.contrast = snap_step(self.contrast, 0.80, 1.30, 0.05);
        self.vignette = unit(self.vignette);
        self.bloom = unit(self.bloom);
        self.sun_rays = self.sun_rays.min(SUN_RAY_SAMPLES.len() as u32 - 1);
        self.ray_strength = unit(self.ray_strength);
        self.fair_clouds = snap_step(self.fair_clouds, 0.0, 0.60, 0.05);
        self.cloud_shadows = unit(self.cloud_shadows);
    }

    pub fn visual_fx(&self) -> VisualFx {
        VisualFx {
            post: self.post_fx,
            fxaa: self.fxaa,
            sharpness: self.sharpness,
            warmth: self.warmth,
            saturation: self.saturation,
            contrast: self.contrast,
            vignette: self.vignette,
            bloom: self.bloom,
            ray_samples: SUN_RAY_SAMPLES[self.sun_rays.min(3) as usize],
            ray_strength: self.ray_strength,
            fair_clouds: self.fair_clouds,
            cloud_shadows: self.cloud_shadows,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GameSettings {
    #[serde(default)]
    pub wheel: WheelSettings,
    #[serde(default = "default_one")]
    pub controller_sensitivity: f32,
    /// Physical gamepad button → logical action remap (Controller tab).
    /// Defaults to the stock mapping; see `voxel_input::bindings`.
    #[serde(default = "default_pad_bindings")]
    pub pad_bindings: Vec<voxel_input::bindings::PadButtonBinding>,
    pub vsync: bool,
    pub fullscreen: bool,
    /// Vertical FOV in degrees. Clamped to [`DEFAULT_FOV`]..=[`MAX_FOV`].
    pub fov: f32,
    /// View distance scale, 0.50–2.00: multiplies the preset's budget,
    /// radii and clip together ([`resolve_distance`], plan P1.2). `1.0` =
    /// the preset as labelled. Older saves stored this as `render_distance`
    /// (far clip only); the serde alias migrates them.
    #[serde(default = "default_one", alias = "render_distance")]
    pub view_distance_scale: f32,
    /// 0.50–2.00. Detail ring radii (fine / 2× / 4× and far LOD), independent
    /// of render distance.
    pub lod_distance: f32,
    /// `0` = unlimited.
    pub max_fps: u32,
    pub shadow_technique: String,
    pub shadow_quality: String,
    /// 0.50–2.00. `1.0` is the farther default cascade reach.
    #[serde(default = "default_shadow_distance")]
    pub shadow_distance: f32,
    /// Fine close-shadow range, integer 0..=16. `0` is off. Default 1.
    #[serde(default = "default_hq_shadow")]
    pub hq_close_shadow: u32,
    pub show_overlay: bool,
    pub master_volume: f32,
    pub music_volume: f32,
    pub sfx_volume: f32,
    pub ambient_volume: f32,
    /// Look scale. `1.0` is the shipped feel. Range -3.0..=3.0 in 0.2 steps.
    #[serde(default = "default_sensitivity")]
    pub mouse_sensitivity: f32,
    #[serde(default)]
    pub binds: ControlBinds,
    /// 0.50–1.50: ray-marcher resolution relative to the window. Below 1
    /// is upscaled with a sharpening filter (0.75 traces ~44% fewer rays);
    /// above 1 supersamples (1.5 traces 2.25× the rays).
    #[serde(default = "default_render_scale")]
    pub render_scale: f32,
    /// Far LOD ring 3: distant bricks are drawn as one box each.
    #[serde(default = "default_true")]
    pub far_brick_lod: bool,
    /// Far field proxy: distant fields / ground columns are one prism each.
    #[serde(default = "default_true")]
    pub field_proxy: bool,
    /// 0.50–2.00: scales where the two far LODs start (1 = by pixel size).
    #[serde(default = "default_one")]
    pub far_lod_distance: f32,
    /// Tints the picture by LOD ring (debug; see docs/research/FAR_LOD.md).
    #[serde(default)]
    pub lod_debug_tint: bool,
    /// Top compass and nearby gear marks. On by default.
    #[serde(default = "default_compass")]
    pub show_compass: bool,
    #[serde(default)]
    pub effects: EffectsSettings,
    /// "World cache (RAM)": GB of RAM kept for generated open-world land
    /// (driving back needs no rebuild). `0` = Auto (25% of the system RAM,
    /// 1–16 GB); else one of [`WORLD_CACHE_STEPS`].
    #[serde(default)]
    pub world_cache_gb: u32,
    /// "View distance": how far open-world land is generated, kept and
    /// streamed to the GPU ([`ViewDistance::params`]). Applies live.
    #[serde(default, deserialize_with = "lenient")]
    pub view_distance: ViewDistance,
    /// How the march image (at `render_scale`) reaches the screen.
    #[serde(default, deserialize_with = "lenient")]
    pub upscaling: Upscaling,
}

/// "Upscaling": how a reduced render scale is brought to the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Upscaling {
    /// Jittered frames accumulated over time (TAAU): 65–75% render scale
    /// looks near-native.
    #[default]
    Temporal,
    /// One-frame upscale with sharpening and FXAA.
    Spatial,
}

impl Upscaling {
    pub fn label(self) -> &'static str {
        match self {
            Self::Temporal => "Temporal (TAAU)",
            Self::Spatial => "Spatial (FXAA)",
        }
    }

    pub fn toggled(self) -> Self {
        match self {
            Self::Temporal => Self::Spatial,
            Self::Spatial => Self::Temporal,
        }
    }

    pub fn is_temporal(self) -> bool {
        self == Self::Temporal
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "temporal" | "taau" | "taa" => Some(Self::Temporal),
            "spatial" | "fxaa" => Some(Self::Spatial),
            _ => None,
        }
    }
}

/// Reads a value, falling back to its default when the stored one is not
/// understood (a renamed option must not reset the whole file).
fn lenient<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned + Default,
{
    let value = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

/// Fine-brick budget ceiling (plan P1.1): the atlas hard cap minus
/// headroom for headers / skip-grid growth. No preset streams past this;
/// above it, distance-ranked eviction keeps the nearest cap-worth of
/// bricks resident instead of dropping, and the clip never runs past the
/// streamed window (see `resolve_distance`).
pub const FINE_BUDGET_CAP: usize = voxel_march::MAX_RESIDENT_BRICKS as usize - 65_536;

/// "View distance" presets. Each sets the GPU brick budget, the streamer
/// grid, the open-world load / drop radii and the GPU skip-grid size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ViewDistance {
    /// Picked from the graphics memory (and capped by the RAM).
    #[default]
    Auto,
    Near,
    Normal,
    /// Between Normal and Far: extra budget granularity (plan P1.1).
    Mid,
    Far,
    VeryFar,
    Extreme,
}

/// What a view distance sets (see [`ViewDistance::params`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewParams {
    /// Bricks kept on the GPU (~640 B each with header and page).
    pub gpu_bricks: usize,
    /// Streamer grid half size (brick columns); the window radius is at
    /// most 0.6 × this.
    pub grid_half: i32,
    /// Open-world build / drop radii (cubes).
    pub load_radius: f32,
    pub drop_radius: f32,
}

impl ViewParams {
    /// Side of the GPU column skip grid (brick columns): covers twice the
    /// largest window radius plus the stream lead ahead of a vehicle and a
    /// margin, as a power of two in 2048..=8192 (Normal stays at today's
    /// 2048).
    pub fn view_columns(&self) -> u32 {
        let brick_m = voxel_bricks::VOXEL_SIZE_M * voxel_bricks::BRICK_SIZE as f32;
        let lead = (crate::session::STREAM_LEAD_MAX_M / brick_m).ceil() as u32;
        let window = (self.grid_half as f32 * 0.6).ceil() as u32;
        (2 * (window + lead + 32))
            .next_power_of_two()
            .clamp(2048, 8192)
    }

    /// Build radius in metres (menu).
    pub fn load_m(&self) -> f32 {
        self.load_radius * voxel_bricks::VOXEL_SIZE_M
    }
}

impl ViewDistance {
    pub const ALL: [Self; 7] = [
        Self::Auto,
        Self::Near,
        Self::Normal,
        Self::Mid,
        Self::Far,
        Self::VeryFar,
        Self::Extreme,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Near => "Near",
            Self::Normal => "Normal",
            Self::Mid => "Mid",
            Self::Far => "Far",
            Self::VeryFar => "Very far",
            Self::Extreme => "Extreme",
        }
    }

    /// Steps through [`Self::ALL`] (wraps).
    pub fn step(self, dir: i32) -> Self {
        let n = Self::ALL.len() as i32;
        let at = Self::ALL.iter().position(|&v| v == self).unwrap_or(0) as i32;
        Self::ALL[(at + dir).rem_euclid(n) as usize]
    }

    pub fn parse(value: &str) -> Option<Self> {
        let v = value.to_ascii_lowercase().replace(['-', '_', ' '], "");
        Self::ALL
            .into_iter()
            .find(|d| d.label().to_ascii_lowercase().replace(' ', "") == v)
    }

    /// The preset Auto stands for on this machine; others are themselves.
    pub fn resolve(self) -> Self {
        match self {
            Self::Auto => auto_view_distance(vram_total_mib(), system_ram_bytes()),
            other => other,
        }
    }

    /// Budgets and radii. Normal is the tuned original (2.6 M bricks,
    /// land to ~109 m). Below [`FINE_BUDGET_CAP`] the land radius follows
    /// the square root of the budget, keeping the land-to-window ratio
    /// constant (open-world land holds ~110 bricks/m², `drive_harness`).
    /// Above the cap the budget plateaus — the fine atlas cannot hold
    /// more, so eviction keeps the nearest cap-worth resident and the
    /// horizon degrades to the field proxy — while the land radii keep
    /// growing: Phase 2's coarse tier is what renders them (plan P1.1).
    pub fn params(self) -> ViewParams {
        let (gpu_bricks, load_radius, drop_radius, grid_half) = match self.resolve() {
            Self::Near => (1_500_000, 3_300.0, 4_300.0, 1_000),
            Self::Auto | Self::Normal => (
                crate::loading::GPU_BRICK_WINDOW,
                crate::frontier::LOAD_RADIUS,
                crate::frontier::DROP_RADIUS,
                crate::frontier::STREAM_GRID_HALF,
            ),
            Self::Mid => (3_400_000, 5_000.0, 6_500.0, 1_500),
            Self::Far => (FINE_BUDGET_CAP, 5_650.0, 7_350.0, 1_710),
            Self::VeryFar => (FINE_BUDGET_CAP, 7_050.0, 9_150.0, 2_130),
            Self::Extreme => (FINE_BUDGET_CAP, 8_450.0, 11_000.0, 2_550),
        };
        ViewParams {
            gpu_bricks,
            grid_half,
            load_radius,
            drop_radius,
        }
    }
}

/// View distance resolved for one frame: the preset's budgets and radii
/// scaled by the continuous slider, with the march clip tied to the
/// streamed land (plan P1.2). Pure function of the settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Resolved {
    /// What the preset sets, scaled by the slider: budget (never above
    /// [`FINE_BUDGET_CAP`]), grid half and load / drop radii.
    pub params: ViewParams,
    /// March far clip in cubes: `min(8192 × scale, land_radius × 1.05)`
    /// (plan §2.2 invariant), so the ray never runs past the streamed land
    /// into void. The renderer floors it at 256 cubes.
    pub clip_cubes: f32,
}

impl Resolved {
    /// Side of the GPU column skip grid (see [`ViewParams::view_columns`]).
    pub fn view_columns(&self) -> u32 {
        self.params.view_columns()
    }

    /// Build radius in metres (menu / logs).
    pub fn load_m(&self) -> f32 {
        self.params.load_m()
    }
}

/// Combine the "View distance" preset with the continuous scale
/// (0.50–2.00): one slider sets budget, radii and clip together (plan
/// P1.2). The budget follows the square of the scale so the
/// land-to-window ratio stays on the tuned ladder rule (radii ∝ √budget,
/// `ViewDistance::params`); radii and clip follow it linearly. Cycling a
/// preset resets the scale to 1.0, so preset and slider never fight.
pub fn resolve_distance(settings: &GameSettings) -> Resolved {
    resolve_view_distance(settings.view_distance, settings.view_distance_scale)
}

/// Pure core of [`resolve_distance`] (testable without a full settings
/// file; also builds [`WorldStart`](crate::loading::WorldStart) defaults).
pub fn resolve_view_distance(preset: ViewDistance, scale: f32) -> Resolved {
    let base = preset.params();
    let d = scale.clamp(0.50, 2.00);
    let params = ViewParams {
        gpu_bricks: ((base.gpu_bricks as f64 * f64::from(d) * f64::from(d)) as usize)
            .min(FINE_BUDGET_CAP),
        grid_half: (base.grid_half as f32 * d).round() as i32,
        load_radius: base.load_radius * d,
        drop_radius: base.drop_radius * d,
    };
    // Invariant: the clip never runs past the streamed land × 1.05 (the
    // margin covers the brick half-width and the streamer's ring
    // quantisation) — no hollow-world edge in either direction.
    let clip_cubes = (8192.0 * d).min(params.load_radius * 1.05);
    Resolved { params, clip_cubes }
}

/// Total VRAM (MiB) of NVIDIA GPU 0, read once through NVML.
pub fn vram_total_mib() -> Option<f32> {
    static VRAM: std::sync::OnceLock<Option<f32>> = std::sync::OnceLock::new();
    *VRAM.get_or_init(voxel_perf_hud::nvml_vram_total_mib)
}

/// Auto view distance: by graphics memory (< 7.5 GiB Normal, ≥ 7.5 Far,
/// ≥ 11 Very far, ≥ 15 Extreme; unknown → Normal), capped by the RAM the
/// loaded land needs (< 15 GB → Normal, < 31 GB → Far, < 47 GB → Very
/// far, else Extreme). The lower of the two ranks; never below Normal.
/// Documented in `docs/ux/SETTINGS.md` ("Auto view distance").
pub fn auto_view_distance(vram_mib: Option<f32>, ram: Option<u64>) -> ViewDistance {
    let gb = |mib: f32| mib / 1024.0;
    let by_vram = match vram_mib.map(gb) {
        Some(v) if v >= 15.0 => ViewDistance::Extreme,
        Some(v) if v >= 11.0 => ViewDistance::VeryFar,
        Some(v) if v >= 7.5 => ViewDistance::Far,
        _ => ViewDistance::Normal,
    };
    let by_ram = match ram.map(|r| r / GIB) {
        Some(r) if r < 15 => ViewDistance::Normal,
        Some(r) if r < 31 => ViewDistance::Far,
        Some(r) if r < 47 => ViewDistance::VeryFar,
        _ => ViewDistance::Extreme,
    };
    let rank = |v: ViewDistance| ViewDistance::ALL.iter().position(|&x| x == v);
    if rank(by_vram) <= rank(by_ram) {
        by_vram
    } else {
        by_ram
    }
}

/// "World cache (RAM)" choices in GB, in menu order (`0` = Auto).
pub const WORLD_CACHE_STEPS: [u32; 6] = [0, 1, 2, 4, 8, 16];

const GIB: u64 = 1 << 30;

/// Physical RAM (bytes), read once (`None` where unknown).
pub fn system_ram_bytes() -> Option<u64> {
    static RAM: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();
    *RAM.get_or_init(voxel_perf_hud::system_ram_bytes)
}

/// Auto world cache for `ram` bytes of system RAM: a quarter of it, 1–16 GB
/// (2 GB when the RAM is unknown).
pub fn auto_world_cache_bytes(ram: Option<u64>) -> u64 {
    ram.map_or(2 * GIB, |ram| (ram / 4).clamp(GIB, 16 * GIB))
}

fn default_render_scale() -> f32 {
    1.0
}

fn default_true() -> bool {
    true
}

fn default_one() -> f32 {
    1.0
}

fn default_compass() -> bool {
    true
}

fn default_pad_bindings() -> Vec<voxel_input::bindings::PadButtonBinding> {
    voxel_input::bindings::default_pad_bindings()
}

impl Default for GameSettings {
    fn default() -> Self {
        Self {
            wheel: WheelSettings::default(),
            controller_sensitivity: 1.0,
            pad_bindings: default_pad_bindings(),
            vsync: true,
            fullscreen: false,
            fov: DEFAULT_FOV,
            view_distance_scale: 1.0,
            lod_distance: 1.0,
            max_fps: 0,
            shadow_technique: "cascades".into(),
            shadow_quality: "medium".into(),
            shadow_distance: 1.0,
            hq_close_shadow: 1,
            show_overlay: true,
            master_volume: 0.80,
            music_volume: 0.70,
            sfx_volume: 0.85,
            ambient_volume: 0.70,
            mouse_sensitivity: 1.0,
            binds: ControlBinds::default(),
            render_scale: 1.0,
            far_brick_lod: true,
            field_proxy: true,
            far_lod_distance: 1.0,
            lod_debug_tint: false,
            show_compass: true,
            effects: EffectsSettings::default(),
            world_cache_gb: 0,
            view_distance: ViewDistance::Auto,
            upscaling: Upscaling::Temporal,
        }
    }
}

impl GameSettings {
    pub fn clamp(&mut self) {
        self.controller_sensitivity = self.controller_sensitivity.clamp(0.2, 2.0);
        // Old settings files (or an explicit empty list) must not leave the
        // pad dead: fall back to the stock mapping.
        if self.pad_bindings.is_empty() {
            self.pad_bindings = default_pad_bindings();
        }
        for pedal in [
            &mut self.wheel.accelerator,
            &mut self.wheel.brake,
            &mut self.wheel.clutch,
        ] {
            pedal.range_pct = pedal.range_pct.clamp(10.0, 100.0);
            pedal.rest_deadzone = pedal.rest_deadzone.clamp(0.0, 0.3);
            pedal.rest = pedal.rest.clamp(0.0, 1.0);
        }
        for axis in [
            &mut self.wheel.steering_axis,
            &mut self.wheel.accelerator_axis,
            &mut self.wheel.brake_axis,
            &mut self.wheel.clutch_axis,
        ] {
            if axis.is_some_and(|id| id >= 8) {
                *axis = None;
            }
        }
        self.wheel.steering_offset = self.wheel.steering_offset.clamp(-1.0, 1.0);
        self.wheel
            .button_bindings
            .retain(|binding| match binding.control {
                voxel_input::wheel::WheelControl::Button(_) => true,
                voxel_input::wheel::WheelControl::Pov { hat, direction } => {
                    hat < 4 && direction < 8
                }
            });
        self.wheel.steering.max_angle_deg = self.wheel.steering.max_angle_deg.clamp(180.0, 1080.0);
        self.wheel.steering.sensitivity = self.wheel.steering.sensitivity.clamp(0.2, 2.0);
        self.wheel.ffb.strength = self.wheel.ffb.strength.clamp(0.0, 1.0);
        self.fov = self.fov.clamp(DEFAULT_FOV, MAX_FOV);
        self.view_distance_scale = self.view_distance_scale.clamp(0.50, 2.00);
        self.far_lod_distance = snap_step(self.far_lod_distance, 0.50, 2.00, 0.05);
        self.lod_distance = self.lod_distance.clamp(0.50, 2.00);
        self.render_scale = snap_step(self.render_scale, 0.50, 1.50, 0.05);
        self.effects.clamp();
        self.shadow_distance = snap_step(self.shadow_distance, 0.50, 2.00, 0.05);
        self.hq_close_shadow = self.hq_close_shadow.min(16);
        self.master_volume = self.master_volume.clamp(0.0, 1.0);
        self.music_volume = self.music_volume.clamp(0.0, 1.0);
        self.sfx_volume = self.sfx_volume.clamp(0.0, 1.0);
        self.ambient_volume = self.ambient_volume.clamp(0.0, 1.0);
        self.mouse_sensitivity = snap_step(self.mouse_sensitivity, -3.0, 3.0, 0.2);
        if ShadowTechnique::parse(&self.shadow_technique).is_none() {
            self.shadow_technique = "cascades".into();
        }
        if parse_shadow_quality(&self.shadow_quality).is_none() {
            self.shadow_quality = "medium".into();
        }
        self.binds.clamp();
        // Snap to the largest listed size not above the stored one.
        self.world_cache_gb = WORLD_CACHE_STEPS
            .iter()
            .copied()
            .filter(|&gb| gb <= self.world_cache_gb)
            .max()
            .unwrap_or(0);
    }

    /// World chunk cache cap in bytes.
    pub fn world_cache_bytes(&self) -> usize {
        let bytes = match self.world_cache_gb {
            0 => auto_world_cache_bytes(system_ram_bytes()),
            gb => u64::from(gb) * GIB,
        };
        usize::try_from(bytes).unwrap_or(usize::MAX)
    }

    /// Menu text for the view distance ("Auto · Normal 110 m").
    pub fn view_distance_label(&self) -> String {
        let v = self.view_distance;
        let m = v.params().load_m().round();
        match v {
            ViewDistance::Auto => format!("Auto · {} {m:.0} m", v.resolve().label()),
            _ => format!("{} · {m:.0} m", v.label()),
        }
    }

    /// Menu text for the world cache ("Auto (16 GB)", "4 GB").
    pub fn world_cache_label(&self) -> String {
        let gb = |bytes: usize| (bytes as f64 / GIB as f64).round() as u64;
        match self.world_cache_gb {
            0 => format!("Auto ({} GB)", gb(self.world_cache_bytes())),
            n => format!("{n} GB"),
        }
    }

    /// Steps the world cache through [`WORLD_CACHE_STEPS`] (wraps).
    pub fn step_world_cache(&mut self, dir: i32) {
        let n = WORLD_CACHE_STEPS.len() as i32;
        let at = WORLD_CACHE_STEPS
            .iter()
            .position(|&gb| gb == self.world_cache_gb)
            .unwrap_or(0) as i32;
        self.world_cache_gb = WORLD_CACHE_STEPS[(at + dir).rem_euclid(n) as usize];
    }

    pub fn shadow_technique(&self) -> ShadowTechnique {
        ShadowTechnique::parse(&self.shadow_technique).unwrap_or(ShadowTechnique::Cascades)
    }

    /// Far LOD switches for the marcher.
    pub fn far_lod(&self) -> voxel_march::FarLod {
        voxel_march::FarLod {
            brick_boxes: self.far_brick_lod,
            field_proxy: self.field_proxy,
            distance_scale: self.far_lod_distance,
        }
    }

    pub fn shadow_quality(&self) -> ShadowQuality {
        parse_shadow_quality(&self.shadow_quality).unwrap_or(ShadowQuality::Medium)
    }

    pub fn load() -> Self {
        let path = settings_path();
        match fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<GameSettings>(&text) {
                Ok(mut settings) => {
                    settings.clamp();
                    log::info!("Loaded settings from {}", path.display());
                    settings
                }
                Err(error) => {
                    log::warn!("settings.json is invalid ({error}); using defaults");
                    Self::default()
                }
            },
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) {
        if NO_SAVE.load(std::sync::atomic::Ordering::Relaxed) {
            log::info!("settings not saved: launched with settings overrides");
            return;
        }
        let path = settings_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        match serde_json::to_string_pretty(self) {
            Ok(text) => {
                if let Err(error) = fs::write(&path, text) {
                    log::warn!("could not write {}: {error}", path.display());
                }
            }
            Err(error) => log::warn!("could not encode settings: {error}"),
        }
    }
}

pub fn parse_shadow_quality(value: &str) -> Option<ShadowQuality> {
    match value {
        "off" => Some(ShadowQuality::Off),
        "low" => Some(ShadowQuality::Low),
        "medium" => Some(ShadowQuality::Medium),
        "high" => Some(ShadowQuality::High),
        _ => None,
    }
}

pub fn shadow_quality_key(quality: ShadowQuality) -> &'static str {
    match quality {
        ShadowQuality::Off => "off",
        ShadowQuality::Low => "low",
        ShadowQuality::Medium => "medium",
        ShadowQuality::High => "high",
    }
}

pub fn settings_path() -> PathBuf {
    config_dir().join("settings.json")
}

pub(crate) fn config_dir() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        return PathBuf::from(appdata).join("Voxel-Game");
    }
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        return PathBuf::from(xdg).join("voxel-game");
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".config").join("voxel-game");
    }
    PathBuf::from(".")
}

/// Test helper: round-trip through a temp file.
/// Set when the CLI overrides settings: the run must not overwrite the
/// player's `settings.json` with test values.
pub static NO_SAVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Launch-argument overrides (`--far-lod`, `--render-scale`, …) applied on
/// top of the loaded `settings.json` for this run only. See game/README.md
/// "Launch arguments for quick tests".
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SettingsOverrides {
    pub far_brick_lod: Option<bool>,
    pub field_proxy: Option<bool>,
    pub far_lod_distance: Option<f32>,
    pub lod_debug_tint: Option<bool>,
    pub view_distance_scale: Option<f32>,
    pub lod_distance: Option<f32>,
    pub render_scale: Option<f32>,
    pub show_overlay: Option<bool>,
    /// GB, `0` = Auto.
    pub world_cache_gb: Option<u32>,
    pub view_distance: Option<ViewDistance>,
    pub upscaling: Option<Upscaling>,
}

/// Overrides from the command line (set once at startup).
pub static OVERRIDES: std::sync::OnceLock<SettingsOverrides> = std::sync::OnceLock::new();

impl SettingsOverrides {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Writes every given value into `s` and re-clamps.
    pub fn apply(&self, s: &mut GameSettings) {
        if let Some(v) = self.far_brick_lod {
            s.far_brick_lod = v;
        }
        if let Some(v) = self.field_proxy {
            s.field_proxy = v;
        }
        if let Some(v) = self.far_lod_distance {
            s.far_lod_distance = v;
        }
        if let Some(v) = self.lod_debug_tint {
            s.lod_debug_tint = v;
        }
        if let Some(v) = self.view_distance_scale {
            s.view_distance_scale = v;
        }
        if let Some(v) = self.lod_distance {
            s.lod_distance = v;
        }
        if let Some(v) = self.render_scale {
            s.render_scale = v;
        }
        if let Some(v) = self.show_overlay {
            s.show_overlay = v;
        }
        if let Some(v) = self.world_cache_gb {
            s.world_cache_gb = v;
        }
        if let Some(v) = self.view_distance {
            s.view_distance = v;
        }
        if let Some(v) = self.upscaling {
            s.upscaling = v;
        }
        s.clamp();
    }
}

/// Parses `on|off|true|false|1|0`.
pub fn parse_on_off(flag: &str, value: &str) -> Result<bool, String> {
    match value.to_ascii_lowercase().as_str() {
        "on" | "true" | "1" | "yes" => Ok(true),
        "off" | "false" | "0" | "no" => Ok(false),
        _ => Err(format!("{flag} expected on|off, got {value:?}")),
    }
}

/// Parses `--world-cache`: `auto` or one of [`WORLD_CACHE_STEPS`] (GB).
pub fn parse_world_cache(value: &str) -> Result<u32, String> {
    if value.eq_ignore_ascii_case("auto") {
        return Ok(0);
    }
    let gb = value
        .trim_end_matches(['g', 'G', 'b', 'B'])
        .parse::<u32>()
        .ok()
        .filter(|gb| *gb > 0 && WORLD_CACHE_STEPS.contains(gb));
    gb.ok_or_else(|| format!("--world-cache expected auto|1|2|4|8|16, got {value:?}"))
}

/// Parses a number in `min..=max`.
pub fn parse_ranged(flag: &str, value: &str, min: f32, max: f32) -> Result<f32, String> {
    let v: f32 = value
        .parse()
        .map_err(|_| format!("{flag} needs a number, got {value:?}"))?;
    if !(min..=max).contains(&v) {
        return Err(format!("{flag} must be in {min}..={max}, got {v}"));
    }
    Ok(v)
}

#[cfg(test)]
pub fn save_to(settings: &GameSettings, path: &std::path::Path) {
    let _ = fs::create_dir_all(path.parent().unwrap_or(std::path::Path::new(".")));
    fs::write(path, serde_json::to_string_pretty(settings).unwrap()).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_engine_look() {
        let s = GameSettings::default();
        assert!(s.vsync);
        assert!(!s.fullscreen);
        assert_eq!(s.fov, 70.0);
        assert_eq!(s.view_distance_scale, 1.0);
        assert_eq!(s.lod_distance, 1.0);
        assert_eq!(s.shadow_distance, 1.0);
        assert_eq!(s.hq_close_shadow, 1);
        assert_eq!(s.max_fps, 0);
        assert!(s.show_overlay);
        assert!(s.show_compass);
        assert_eq!(s.mouse_sensitivity, 1.0);
        assert_eq!(s.binds.key(BindAction::MoveForward), KeyCode::KeyW);
        assert_eq!(s.binds.key(BindAction::Pause), KeyCode::Escape);
        assert!(s.far_brick_lod && s.field_proxy && !s.lod_debug_tint);
        assert_eq!(s.far_lod_distance, 1.0);
    }

    #[test]
    fn effects_default_warm_and_survive_old_files() {
        let mut old = serde_json::to_value(GameSettings::default()).unwrap();
        old.as_object_mut().unwrap().remove("effects");
        let s: GameSettings = serde_json::from_value(old).unwrap();
        assert_eq!(s.effects, EffectsSettings::default());
        assert!(s.effects.warmth > 0.0 && s.effects.visual_fx().post);
        let mut e = EffectsSettings {
            sun_rays: 99,
            saturation: 9.0,
            fair_clouds: 1.0,
            ..EffectsSettings::default()
        };
        e.clamp();
        assert_eq!((e.sun_rays, e.saturation, e.fair_clouds), (3, 1.6, 0.6));
    }

    #[test]
    fn overrides_apply_and_clamp() {
        let o = SettingsOverrides {
            far_brick_lod: Some(false),
            field_proxy: Some(false),
            far_lod_distance: Some(1.5),
            lod_debug_tint: Some(true),
            render_scale: Some(0.5),
            ..SettingsOverrides::default()
        };
        assert!(!o.is_empty());
        let mut s = GameSettings::default();
        o.apply(&mut s);
        assert!(!s.far_brick_lod && !s.field_proxy && s.lod_debug_tint);
        assert_eq!(s.far_lod_distance, 1.5);
        assert_eq!(s.render_scale, 0.5);
        assert_eq!(s.fov, DEFAULT_FOV, "untouched fields stay");
        assert!(SettingsOverrides::default().is_empty());
        assert!(parse_on_off("--x", "ON").unwrap());
        assert!(parse_on_off("--x", "maybe").is_err());
        assert!(parse_ranged("--x", "3", 0.5, 2.0).is_err());
        assert_eq!(parse_ranged("--x", "1.25", 0.5, 2.0).unwrap(), 1.25);
    }

    #[test]
    fn old_settings_files_get_far_lod_defaults() {
        let mut v = serde_json::to_value(GameSettings::default()).unwrap();
        let obj = v.as_object_mut().unwrap();
        for k in [
            "far_brick_lod",
            "field_proxy",
            "far_lod_distance",
            "lod_debug_tint",
        ] {
            obj.remove(k);
        }
        let s: GameSettings = serde_json::from_value(v).unwrap();
        assert_eq!(s, GameSettings::default());
    }

    #[test]
    fn world_cache_is_auto_by_default_and_snaps_to_listed_sizes() {
        let s = GameSettings::default();
        assert_eq!(s.world_cache_gb, 0);
        let mut v = serde_json::to_value(&s).unwrap();
        v.as_object_mut().unwrap().remove("world_cache_gb");
        let old: GameSettings = serde_json::from_value(v).unwrap();
        assert_eq!(old.world_cache_gb, 0, "old files get Auto");
        // Auto: a quarter of the RAM, 1–16 GB.
        assert_eq!(auto_world_cache_bytes(Some(64 * GIB)), 16 * GIB);
        assert_eq!(auto_world_cache_bytes(Some(128 * GIB)), 16 * GIB);
        assert_eq!(auto_world_cache_bytes(Some(16 * GIB)), 4 * GIB);
        assert_eq!(auto_world_cache_bytes(Some(2 * GIB)), GIB);
        assert_eq!(auto_world_cache_bytes(None), 2 * GIB);
        for (stored, snapped) in [(3, 2), (5, 4), (16, 16), (99, 16), (1, 1), (0, 0)] {
            let mut s = GameSettings {
                world_cache_gb: stored,
                ..GameSettings::default()
            };
            s.clamp();
            assert_eq!(s.world_cache_gb, snapped, "{stored}");
        }
        let mut s = GameSettings {
            world_cache_gb: 4,
            ..GameSettings::default()
        };
        assert_eq!(s.world_cache_bytes(), 4 << 30);
        assert_eq!(s.world_cache_label(), "4 GB");
        s.step_world_cache(1);
        assert_eq!(s.world_cache_gb, 8);
        s.step_world_cache(2);
        assert_eq!(s.world_cache_gb, 0, "wraps to Auto");
        assert!(s.world_cache_label().starts_with("Auto ("));
        s.step_world_cache(-1);
        assert_eq!(s.world_cache_gb, 16);
        assert_eq!(parse_world_cache("auto"), Ok(0));
        assert_eq!(parse_world_cache("8"), Ok(8));
        assert_eq!(parse_world_cache("4GB"), Ok(4));
        assert!(parse_world_cache("3").is_err() && parse_world_cache("0").is_err());
    }

    #[test]
    fn view_distance_presets_scale_and_auto_follows_the_hardware() {
        let s = GameSettings::default();
        assert_eq!(s.view_distance, ViewDistance::Auto);
        // Normal is the original tuning.
        let n = ViewDistance::Normal.params();
        assert_eq!(n.gpu_bricks, crate::loading::GPU_BRICK_WINDOW);
        assert_eq!(n.load_radius, crate::frontier::LOAD_RADIUS);
        assert_eq!(n.drop_radius, crate::frontier::DROP_RADIUS);
        assert_eq!(n.grid_half, crate::frontier::STREAM_GRID_HALF);
        assert_eq!(n.view_columns(), 2048, "Normal keeps today's GPU grid");
        let brick_m = voxel_bricks::VOXEL_SIZE_M * voxel_bricks::BRICK_SIZE as f32;
        let mut last: Option<ViewParams> = None;
        for v in &ViewDistance::ALL[1..] {
            let p = v.params();
            assert!(p.drop_radius > p.load_radius, "{v:?}");
            // The window may reach past the drop radius (no land is
            // generated farther), and the GPU grid holds it plus the lead.
            let window_m = p.grid_half as f32 * 0.6 * brick_m;
            assert!(
                window_m > p.drop_radius * voxel_bricks::VOXEL_SIZE_M,
                "{v:?}"
            );
            let cols = p.view_columns();
            assert!(cols.is_power_of_two() && (2048..=8192).contains(&cols));
            assert!(cols as f32 * brick_m >= 2.0 * (window_m + 40.0), "{v:?}");
            // No preset streams past the fine-atlas budget (plan P1.1).
            assert!(p.gpu_bricks <= FINE_BUDGET_CAP, "{v:?}");
            if let Some(prev) = last {
                // The budget never shrinks and plateaus at the cap; the
                // land radius keeps growing past it (Phase 2's coarse
                // tier renders the excess). While the budget grows, the
                // radius follows its square root (constant land-to-window
                // ratio).
                assert!(p.gpu_bricks >= prev.gpu_bricks, "{v:?}");
                assert!(p.load_radius > prev.load_radius, "{v:?}");
                if p.gpu_bricks > prev.gpu_bricks {
                    let want = (p.gpu_bricks as f32 / prev.gpu_bricks as f32).sqrt();
                    let got = p.load_radius / prev.load_radius;
                    assert!((got / want - 1.0).abs() < 0.05, "{v:?}: {got} vs {want}");
                }
            }
            last = Some(p);
        }
        // The big presets sit at the cap: eviction keeps the nearest
        // FINE_BUDGET_CAP bricks resident instead of dropping them.
        assert_eq!(ViewDistance::Far.params().gpu_bricks, FINE_BUDGET_CAP);
        assert_eq!(ViewDistance::VeryFar.params().gpu_bricks, FINE_BUDGET_CAP);
        assert_eq!(ViewDistance::Extreme.params().gpu_bricks, FINE_BUDGET_CAP);
        let gib = |g: u64| Some(g * GIB);
        let mib = |g: f32| Some(g * 1024.0);
        // The owner's laptop: 6 GB VRAM, 64 GB RAM.
        assert_eq!(auto_view_distance(mib(6.0), gib(64)), ViewDistance::Normal);
        assert_eq!(auto_view_distance(mib(8.0), gib(64)), ViewDistance::Far);
        assert_eq!(
            auto_view_distance(mib(12.0), gib(64)),
            ViewDistance::VeryFar
        );
        assert_eq!(
            auto_view_distance(mib(16.0), gib(64)),
            ViewDistance::Extreme
        );
        assert_eq!(
            auto_view_distance(mib(24.0), gib(32)),
            ViewDistance::VeryFar
        );
        assert_eq!(auto_view_distance(mib(24.0), gib(16)), ViewDistance::Far);
        assert_eq!(auto_view_distance(mib(24.0), gib(8)), ViewDistance::Normal);
        assert_eq!(auto_view_distance(None, None), ViewDistance::Normal);
        assert_ne!(ViewDistance::Auto.resolve(), ViewDistance::Auto);
        // Stepping, parsing, labels, and unknown stored values.
        assert_eq!(ViewDistance::Extreme.step(1), ViewDistance::Auto);
        assert_eq!(ViewDistance::Auto.step(-1), ViewDistance::Extreme);
        assert_eq!(ViewDistance::Normal.step(1), ViewDistance::Mid);
        assert_eq!(ViewDistance::parse("very-far"), Some(ViewDistance::VeryFar));
        assert_eq!(ViewDistance::parse("EXTREME"), Some(ViewDistance::Extreme));
        assert_eq!(ViewDistance::parse("mid"), Some(ViewDistance::Mid));
        assert_eq!(ViewDistance::parse("huge"), None);
        let far = GameSettings {
            view_distance: ViewDistance::Far,
            ..GameSettings::default()
        };
        assert_eq!(far.view_distance_label(), "Far · 144 m");
        let mut v = serde_json::to_value(&far).unwrap();
        assert_eq!(v["view_distance"], "far");
        v["view_distance"] = "ludicrous".into();
        let back: GameSettings = serde_json::from_value(v).unwrap();
        assert_eq!(back.view_distance, ViewDistance::Auto);
        assert_eq!(back.fov, far.fov, "the rest of the file survives");
    }

    #[test]
    fn upscaling_defaults_to_temporal_and_survives_old_files() {
        assert_eq!(GameSettings::default().upscaling, Upscaling::Temporal);
        let mut v = serde_json::to_value(GameSettings::default()).unwrap();
        assert_eq!(v["upscaling"], "temporal");
        v.as_object_mut().unwrap().remove("upscaling");
        let old: GameSettings = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(old.upscaling, Upscaling::Temporal);
        v["upscaling"] = "dlss".into();
        let odd: GameSettings = serde_json::from_value(v).unwrap();
        assert_eq!(odd.upscaling, Upscaling::Temporal);
        assert_eq!(Upscaling::Temporal.toggled(), Upscaling::Spatial);
        assert!(!Upscaling::Spatial.is_temporal());
        assert_eq!(Upscaling::parse("FXAA"), Some(Upscaling::Spatial));
        assert_eq!(Upscaling::parse("taau"), Some(Upscaling::Temporal));
        assert_eq!(Upscaling::parse("bilinear"), None);
        let o = SettingsOverrides {
            upscaling: Some(Upscaling::Spatial),
            ..SettingsOverrides::default()
        };
        let mut s = GameSettings::default();
        o.apply(&mut s);
        assert_eq!(s.upscaling, Upscaling::Spatial);
        assert_eq!(s.render_scale, 1.0, "render scale unchanged");
    }

    #[test]
    fn sensitivity_snaps_to_two_tenths() {
        assert_eq!(snap_step(1.14, -3.0, 3.0, 0.2), 1.2);
        assert_eq!(snap_step(-3.4, -3.0, 3.0, 0.2), -3.0);
        assert_eq!(snap_step(4.0, -3.0, 3.0, 0.2), 3.0);
    }

    #[test]
    fn dev_menu_defaults_to_f8_and_old_files_get_it() {
        assert_eq!(
            ControlBinds::default().key(BindAction::DevMenu),
            KeyCode::F8
        );
        assert!(BindAction::ALL.contains(&BindAction::DevMenu));
        let mut v = serde_json::to_value(ControlBinds::default()).unwrap();
        v.as_object_mut().unwrap().remove("dev_menu");
        let binds: ControlBinds = serde_json::from_value(v).unwrap();
        assert_eq!(binds.key(BindAction::DevMenu), KeyCode::F8);
    }

    #[test]
    fn harvester_keys_do_not_clash() {
        let mut binds = ControlBinds::default();
        let uses = |binds: &ControlBinds, id: &str| {
            BindAction::ALL
                .into_iter()
                .filter(|&a| binds.id(a) == id)
                .count()
        };
        for action in [
            BindAction::Header,
            BindAction::Auger,
            BindAction::LowerHeader,
            BindAction::Dump,
            BindAction::Hitch,
        ] {
            assert_eq!(uses(&binds, binds.id(action)), 1, "{action:?}");
        }
        // An older file that put another action on L keeps it.
        binds.map = key_id(KeyCode::KeyL);
        binds.clamp();
        assert_eq!(binds.map, key_id(KeyCode::KeyL));
        assert_eq!(uses(&binds, &binds.lower_header), 1);
    }

    #[test]
    fn rebind_swaps_a_taken_key() {
        let mut binds = ControlBinds::default();
        binds.bind(BindAction::Jump, KeyCode::KeyW);
        assert_eq!(binds.key(BindAction::Jump), KeyCode::KeyW);
        assert_eq!(binds.key(BindAction::MoveForward), KeyCode::Space);
    }

    #[test]
    fn clamp_caps_fov_at_plus_twenty_percent() {
        let mut s = GameSettings {
            fov: 120.0,
            view_distance_scale: 9.0,
            master_volume: 2.0,
            ..GameSettings::default()
        };
        s.clamp();
        assert_eq!(s.fov, MAX_FOV);
        assert_eq!(s.view_distance_scale, 2.00);
        let mut shadow = GameSettings {
            shadow_distance: 9.0,
            hq_close_shadow: 40,
            ..GameSettings::default()
        };
        shadow.clamp();
        assert_eq!(shadow.shadow_distance, 2.0);
        assert_eq!(shadow.hq_close_shadow, 16);
        assert_eq!(s.master_volume, 1.0);
    }

    #[test]
    fn old_render_distance_saves_migrate_to_view_distance_scale() {
        // Load-path check for the P1.2 rename: a pre-overhaul save named
        // the slider `render_distance`; the serde alias must land it in
        // the new scale field instead of dropping to defaults.
        let s = GameSettings {
            view_distance_scale: 1.5,
            ..GameSettings::default()
        };
        let text = serde_json::to_string(&s).unwrap();
        let old = text.replace("\"view_distance_scale\":1.5", "\"render_distance\":1.5");
        assert!(
            old.contains("\"render_distance\":1.5"),
            "fixture must differ"
        );
        let back: GameSettings = serde_json::from_str(&old).unwrap();
        assert_eq!(back.view_distance_scale, 1.5);
    }

    #[test]
    fn resolve_distance_ties_the_clip_to_the_streamed_land() {
        for preset in ViewDistance::ALL {
            for scale in [0.5, 0.75, 1.0, 1.25, 1.5, 2.0] {
                let r = resolve_view_distance(preset, scale);
                // Plan §2.2 invariant: the clip never runs past the
                // streamed land (+5% covers the brick half-width and the
                // streamer's ring quantisation) — no hollow-world edge.
                let land = r.params.load_radius * 1.05;
                assert!(
                    r.clip_cubes <= land + 1e-3,
                    "{preset:?} @ {scale}: clip {} > land {land}",
                    r.clip_cubes
                );
                // The budget never exceeds the atlas cap at any scale.
                assert!(
                    r.params.gpu_bricks <= FINE_BUDGET_CAP,
                    "{preset:?} @ {scale}: {}",
                    r.params.gpu_bricks
                );
            }
        }
    }

    #[test]
    fn resolve_distance_scales_budget_radii_and_clip_together() {
        let base = ViewDistance::Mid.params();
        let r = resolve_view_distance(ViewDistance::Mid, 2.0);
        // Radii and grid scale linearly with the slider...
        assert!((r.params.load_radius - base.load_radius * 2.0).abs() < 1e-3);
        assert!((r.params.drop_radius - base.drop_radius * 2.0).abs() < 1e-3);
        assert_eq!(r.params.grid_half, base.grid_half * 2);
        // ...while the budget follows its square (the tuned ladder rule:
        // radii ∝ √budget), capped at the atlas ceiling.
        assert_eq!(
            r.params.gpu_bricks,
            (base.gpu_bricks * 4).min(FINE_BUDGET_CAP)
        );
        // Scale 1.0 leaves the preset untouched.
        let one = resolve_view_distance(ViewDistance::Mid, 1.0);
        assert_eq!(one.params, base);
        assert!((one.clip_cubes - 8192.0f32.min(base.load_radius * 1.05)).abs() < 1e-3);
    }

    #[test]
    fn json_round_trip_keeps_audio_even_without_playback() {
        let dir = std::env::temp_dir().join("voxel-game-settings-test");
        let path = dir.join("settings.json");
        let original = GameSettings {
            music_volume: 0.33,
            sfx_volume: 0.11,
            ..GameSettings::default()
        };
        save_to(&original, &path);
        let loaded: GameSettings =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert!((loaded.music_volume - 0.33).abs() < f32::EPSILON);
        assert!((loaded.sfx_volume - 0.11).abs() < f32::EPSILON);
        let _ = fs::remove_file(&path);
    }
}
