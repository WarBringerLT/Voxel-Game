//! Raw wheel mapping, independent of hardware; see docs/architecture/INPUT.md.

use crate::bindings::{PedalConfig, SteerConfig, pedal_output, shape_steer};
use crate::{DeviceKind, DeviceSnapshot, PadButton};
use serde::{Deserialize, Serialize};

/// DirectInput axes X/Y/Z/Rx/Ry/Rz/Slider0/Slider1.
pub const AXIS_NAMES: [&str; 8] = ["X", "Y", "Z", "Rx", "Ry", "Rz", "Slider 0", "Slider 1"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WheelProfile {
    /// Device path, or instance GUID when the path is unavailable.
    pub selected_device: Option<String>,
    pub steering_axis: Option<u8>,
    pub accelerator_axis: Option<u8>,
    pub brake_axis: Option<u8>,
    pub clutch_axis: Option<u8>,
    pub accelerator: PedalConfig,
    pub brake: PedalConfig,
    pub clutch: PedalConfig,
    pub steering: SteerConfig,
    pub steering_offset: f32,
    pub steering_invert: bool,
    pub button_bindings: Vec<WheelButtonBinding>,
}

/// Maps one physical wheel control to a game/menu action; multiple controls
/// may map to the same action, but bindings are scoped to the selected wheel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WheelButtonBinding {
    pub control: WheelControl,
    pub action: PadButton,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WheelControl {
    Button(u8),
    Pov { hat: u8, direction: u8 },
}

impl Default for WheelProfile {
    fn default() -> Self {
        Self {
            selected_device: None,
            steering_axis: Some(0),
            // Pedal axes differ by device/driver mode. Never guess a pedal
            // assignment: an incorrect rest position can move a tractor.
            accelerator_axis: None,
            brake_axis: None,
            clutch_axis: None,
            accelerator: PedalConfig::default(),
            brake: PedalConfig::default(),
            clutch: PedalConfig::default(),
            steering: SteerConfig::default(),
            steering_offset: 0.0,
            steering_invert: false,
            button_bindings: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct WheelState {
    pub id: String,
    pub name: String,
    pub vendor_id: Option<u16>,
    pub product_id: Option<u16>,
    /// DirectInput ranges mapped to 0..1; absent axes are None.
    pub axes: [Option<f32>; 8],
    pub buttons: Vec<u8>,
    /// 0..7 by compass direction, None when centred or absent.
    pub povs: [Option<u8>; 4],
    /// Whether the device reported force-feedback capability (at least one
    /// effect could be created). False on platforms without a backend.
    pub ffb: bool,
}

impl WheelState {
    pub fn axis(&self, index: Option<u8>) -> Option<f32> {
        index.and_then(|i| self.axes.get(usize::from(i)).copied().flatten())
    }
}

/// Shape a selected wheel, or stay neutral when it disappears. Other wheels
/// do not replace a selected wheel until the user selects them explicitly.
pub fn map_wheel(wheels: &[WheelState], profile: &WheelProfile) -> DeviceSnapshot {
    let wheel = match &profile.selected_device {
        Some(id) => wheels.iter().find(|w| &w.id == id),
        None => wheels.first(),
    };
    let Some(wheel) = wheel else {
        return DeviceSnapshot::default();
    };
    let steer = wheel.axis(profile.steering_axis).map_or(0.0, |v| {
        let centred = ((v - 0.5) * 2.0 - profile.steering_offset).clamp(-1.0, 1.0);
        shape_steer(
            if profile.steering_invert {
                -centred
            } else {
                centred
            },
            &profile.steering,
        )
    });
    DeviceSnapshot {
        kind: DeviceKind::Wheel,
        name: wheel.name.clone(),
        steer,
        throttle: wheel
            .axis(profile.accelerator_axis)
            .map_or(0.0, |v| pedal_output(v, &profile.accelerator)),
        brake: wheel
            .axis(profile.brake_axis)
            .map_or(0.0, |v| pedal_output(v, &profile.brake)),
        clutch: wheel
            .axis(profile.clutch_axis)
            .map_or(0.0, |v| pedal_output(v, &profile.clutch)),
        buttons: profile
            .button_bindings
            .iter()
            .filter(|binding| match binding.control {
                WheelControl::Button(index) => wheel.buttons.contains(&index),
                WheelControl::Pov { hat, direction } => {
                    direction < 8 && wheel.povs.get(usize::from(hat)) == Some(&Some(direction))
                }
            })
            .map(|binding| binding.action)
            .collect(),
        connected: true,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn wheel(id: &str) -> WheelState {
        WheelState {
            id: id.into(),
            name: "Test".into(),
            vendor_id: None,
            product_id: None,
            axes: [
                Some(0.75),
                Some(0.6),
                Some(0.5),
                None,
                None,
                None,
                None,
                None,
            ],
            buttons: vec![4],
            povs: [None; 4],
            ffb: false,
        }
    }
    #[test]
    fn unbound_pedals_do_not_cause_uncommanded_motion() {
        let out = map_wheel(&[wheel("a")], &WheelProfile::default());
        assert_eq!(out.steer, 0.5);
        assert_eq!(out.throttle, 0.0);
        assert_eq!(out.brake, 0.0);
    }
    #[test]
    fn axis_bindings_and_travel_are_independent() {
        let p = WheelProfile {
            accelerator_axis: Some(1),
            brake_axis: Some(2),
            accelerator: PedalConfig {
                range_pct: 60.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let out = map_wheel(&[wheel("a")], &p);
        assert_eq!(out.throttle, 1.0);
        assert_eq!(out.brake, 0.5);
    }
    #[test]
    fn missing_selection_never_falls_back_to_another_wheel() {
        let p = WheelProfile {
            selected_device: Some("absent".into()),
            ..Default::default()
        };
        assert!(!map_wheel(&[wheel("a")], &p).connected);
    }

    #[test]
    fn buttons_and_povs_map_only_to_explicit_actions() {
        let mut raw = wheel("one");
        raw.povs[0] = Some(2);
        let profile = WheelProfile {
            button_bindings: vec![
                WheelButtonBinding {
                    control: WheelControl::Button(4),
                    action: PadButton::South,
                },
                WheelButtonBinding {
                    control: WheelControl::Pov {
                        hat: 0,
                        direction: 2,
                    },
                    action: PadButton::DPadRight,
                },
                WheelButtonBinding {
                    control: WheelControl::Pov {
                        hat: 7,
                        direction: 2,
                    },
                    action: PadButton::North,
                },
            ],
            ..Default::default()
        };
        assert_eq!(
            map_wheel(&[raw], &profile).buttons,
            [PadButton::South, PadButton::DPadRight]
        );
    }

    #[test]
    fn captured_inverted_pedal_starts_released_and_scales_partial_travel() {
        let mut raw = wheel("one");
        raw.axes[1] = Some(0.9);
        let profile = WheelProfile {
            selected_device: Some("one".into()),
            accelerator_axis: Some(1),
            accelerator: PedalConfig {
                invert: true,
                rest: 0.1,
                rest_deadzone: 0.02,
                range_pct: 60.0,
            },
            ..Default::default()
        };
        assert_eq!(map_wheel(&[raw.clone()], &profile).throttle, 0.0);
        raw.axes[1] = Some(0.6);
        assert!((map_wheel(&[raw.clone()], &profile).throttle - 0.5).abs() < 0.001);
        raw.axes[1] = Some(0.3);
        assert!((map_wheel(&[raw], &profile).throttle - 1.0).abs() < 0.001);
    }
}
