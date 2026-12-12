//! Persistent player settings (`settings.json` in the OS config dir).
//!
//! Video knobs apply live where the engine already exposes them. Audio
//! volumes persist even though playback is not wired yet.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use voxel_engine::input::KeyCode;
use voxel_march::{ShadowQuality, ShadowTechnique};

/// Default vertical FOV used by the marcher.
pub const DEFAULT_FOV: f32 = 70.0;
/// Owner cap: FOV up to +20%.
pub const MAX_FOV: f32 = 84.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SettingsCategory {
    #[default]
    Video,
    Audio,
    Controls,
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
    MenuUp,
    MenuDown,
    MenuUpAlt,
    MenuDownAlt,
    Confirm,
    ConfirmAlt,
    SettingsTab,
}

impl BindAction {
    pub const ALL: [BindAction; 24] = [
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
        BindAction::MenuUp,
        BindAction::MenuDown,
        BindAction::MenuUpAlt,
        BindAction::MenuDownAlt,
        BindAction::Confirm,
        BindAction::ConfirmAlt,
        BindAction::SettingsTab,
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
            BindAction::Hitch => "Attach / Detach Implement",
            BindAction::Fold => "Fold / Unfold Implement",
            BindAction::SeedType => "Seed Type (Seed Drill)",
            BindAction::MenuUp => "Menu Up",
            BindAction::MenuDown => "Menu Down",
            BindAction::MenuUpAlt => "Menu Up (alternate)",
            BindAction::MenuDownAlt => "Menu Down (alternate)",
            BindAction::Confirm => "Confirm",
            BindAction::ConfirmAlt => "Confirm (alternate)",
            BindAction::SettingsTab => "Next Settings Tab",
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
    pub menu_up: String,
    pub menu_down: String,
    pub menu_up_alt: String,
    pub menu_down_alt: String,
    pub confirm: String,
    pub confirm_alt: String,
    pub settings_tab: String,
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
            menu_up: key_id(KeyCode::ArrowUp),
            menu_down: key_id(KeyCode::ArrowDown),
            menu_up_alt: key_id(KeyCode::KeyW),
            menu_down_alt: key_id(KeyCode::KeyS),
            confirm: key_id(KeyCode::Enter),
            confirm_alt: key_id(KeyCode::Space),
            settings_tab: key_id(KeyCode::Tab),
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
            BindAction::MenuUp => KeyCode::ArrowUp,
            BindAction::MenuDown => KeyCode::ArrowDown,
            BindAction::MenuUpAlt => KeyCode::KeyW,
            BindAction::MenuDownAlt => KeyCode::KeyS,
            BindAction::Confirm => KeyCode::Enter,
            BindAction::ConfirmAlt => KeyCode::Space,
            BindAction::SettingsTab => KeyCode::Tab,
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
            BindAction::MenuUp => &self.menu_up,
            BindAction::MenuDown => &self.menu_down,
            BindAction::MenuUpAlt => &self.menu_up_alt,
            BindAction::MenuDownAlt => &self.menu_down_alt,
            BindAction::Confirm => &self.confirm,
            BindAction::ConfirmAlt => &self.confirm_alt,
            BindAction::SettingsTab => &self.settings_tab,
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
            BindAction::MenuUp => &mut self.menu_up,
            BindAction::MenuDown => &mut self.menu_down,
            BindAction::MenuUpAlt => &mut self.menu_up_alt,
            BindAction::MenuDownAlt => &mut self.menu_down_alt,
            BindAction::Confirm => &mut self.confirm,
            BindAction::ConfirmAlt => &mut self.confirm_alt,
            BindAction::SettingsTab => &mut self.settings_tab,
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GameSettings {
    pub vsync: bool,
    pub fullscreen: bool,
    /// Vertical FOV in degrees. Clamped to [`DEFAULT_FOV`]..=[`MAX_FOV`].
    pub fov: f32,
    /// 0.50–1.50. `1.0` keeps the current march far clip and LOD rings.
    pub render_distance: f32,
    /// 0.50–2.00. Extra LOD ring scale on top of render distance.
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
    /// 0.50–1.00: fraction of the window's resolution the ray marcher
    /// renders at (upscaled with a sharpening filter). The biggest GPU
    /// knob: 0.75 traces ~44% fewer rays.
    #[serde(default = "default_render_scale")]
    pub render_scale: f32,
    /// Top compass and nearby gear marks. On by default.
    #[serde(default = "default_compass")]
    pub show_compass: bool,
}

fn default_render_scale() -> f32 {
    1.0
}

fn default_compass() -> bool {
    true
}

impl Default for GameSettings {
    fn default() -> Self {
        Self {
            vsync: true,
            fullscreen: false,
            fov: DEFAULT_FOV,
            render_distance: 1.0,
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
            show_compass: true,
        }
    }
}

impl GameSettings {
    pub fn clamp(&mut self) {
        self.fov = self.fov.clamp(DEFAULT_FOV, MAX_FOV);
        self.render_distance = self.render_distance.clamp(0.50, 1.50);
        self.lod_distance = self.lod_distance.clamp(0.50, 2.00);
        self.render_scale = snap_step(self.render_scale, 0.50, 1.00, 0.05);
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
    }

    pub fn shadow_technique(&self) -> ShadowTechnique {
        ShadowTechnique::parse(&self.shadow_technique).unwrap_or(ShadowTechnique::Cascades)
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

fn config_dir() -> PathBuf {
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
        assert_eq!(s.render_distance, 1.0);
        assert_eq!(s.lod_distance, 1.0);
        assert_eq!(s.shadow_distance, 1.0);
        assert_eq!(s.hq_close_shadow, 1);
        assert_eq!(s.max_fps, 0);
        assert!(s.show_overlay);
        assert!(s.show_compass);
        assert_eq!(s.mouse_sensitivity, 1.0);
        assert_eq!(s.binds.key(BindAction::MoveForward), KeyCode::KeyW);
        assert_eq!(s.binds.key(BindAction::Pause), KeyCode::Escape);
    }

    #[test]
    fn sensitivity_snaps_to_two_tenths() {
        assert_eq!(snap_step(1.14, -3.0, 3.0, 0.2), 1.2);
        assert_eq!(snap_step(-3.4, -3.0, 3.0, 0.2), -3.0);
        assert_eq!(snap_step(4.0, -3.0, 3.0, 0.2), 3.0);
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
            render_distance: 9.0,
            master_volume: 2.0,
            ..GameSettings::default()
        };
        s.clamp();
        assert_eq!(s.fov, MAX_FOV);
        assert_eq!(s.render_distance, 1.50);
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
