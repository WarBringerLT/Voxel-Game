//! Tentative device identifiers for future wheel discovery. No wheel backend
//! currently consumes these entries; they are not hardware compatibility claims.
//!
//! Detection order: exact VID:PID, then product-name keyword (covers boot-mode
//! and adapter PIDs we do not list), then `None` — the caller falls back to
//! [`GENERIC_WHEEL`]. Pure and unit-tested; no hardware needed.

use crate::DeviceKind;

/// A known device family and the defaults we apply to it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DevicePreset {
    /// Shown in the Wheel tab.
    pub name: &'static str,
    /// USB vendor id, if the family is identified by VID.
    pub vendor_id: Option<u16>,
    /// USB product id, if the family is identified by exact VID:PID.
    pub product_id: Option<u16>,
    /// What kind of device this is.
    pub kind: DeviceKind,
    /// Default steering range in degrees (G923 / most modern wheels: 900).
    pub max_steer_deg: f32,
    /// What to set in the vendor's hub software (we drive FFB ourselves).
    pub hub_notes: &'static str,
}

/// Fallback for anything we do not recognise.
pub const GENERIC_WHEEL: DevicePreset = DevicePreset {
    name: "Generic racing wheel",
    vendor_id: None,
    product_id: None,
    kind: DeviceKind::Wheel,
    max_steer_deg: 900.0,
    hub_notes: "Check the device manufacturer's setup instructions.",
};

const LOGITECH_NOTE: &str = "Check Logitech's device-specific PC setup instructions.";
const MOZA_NOTE: &str = "Check Moza's device-specific PC setup instructions.";
const THRUSTMASTER_NOTE: &str = "Check the manufacturer's device-specific PC setup instructions.";
const FANATEC_NOTE: &str = "Check the manufacturer's device-specific PC setup instructions.";

/// Exact VID:PID table. Boot-mode / alternate-edition PIDs are listed too.
const TABLE: &[DevicePreset] = &[
    // Logitech G923 — Xbox edition boots as C26D until G HUB switches to C26E.
    DevicePreset {
        name: "Logitech G923 (Xbox mode)",
        vendor_id: Some(0x046d),
        product_id: Some(0xc26e),
        kind: DeviceKind::Wheel,
        max_steer_deg: 900.0,
        hub_notes: LOGITECH_NOTE,
    },
    DevicePreset {
        name: "Logitech G923 (boot mode)",
        vendor_id: Some(0x046d),
        product_id: Some(0xc26d),
        kind: DeviceKind::Wheel,
        max_steer_deg: 900.0,
        hub_notes: LOGITECH_NOTE,
    },
    // Logitech G923 — PlayStation edition.
    DevicePreset {
        name: "Logitech G923 (PlayStation edition)",
        vendor_id: Some(0x046d),
        product_id: Some(0xc266),
        kind: DeviceKind::Wheel,
        max_steer_deg: 900.0,
        hub_notes: LOGITECH_NOTE,
    },
    DevicePreset {
        name: "Logitech G923 (PlayStation edition)",
        vendor_id: Some(0x046d),
        product_id: Some(0xc267),
        kind: DeviceKind::Wheel,
        max_steer_deg: 900.0,
        hub_notes: LOGITECH_NOTE,
    },
    // Logitech G920 / G29.
    DevicePreset {
        name: "Logitech G920",
        vendor_id: Some(0x046d),
        product_id: Some(0xc261),
        kind: DeviceKind::Wheel,
        max_steer_deg: 900.0,
        hub_notes: LOGITECH_NOTE,
    },
    DevicePreset {
        name: "Logitech G29 / G920",
        vendor_id: Some(0x046d),
        product_id: Some(0xc24f),
        kind: DeviceKind::Wheel,
        max_steer_deg: 900.0,
        hub_notes: LOGITECH_NOTE,
    },
    DevicePreset {
        name: "Logitech G29",
        vendor_id: Some(0x046d),
        product_id: Some(0xc262),
        kind: DeviceKind::Wheel,
        max_steer_deg: 900.0,
        hub_notes: LOGITECH_NOTE,
    },
    // Moza (compatibility mode = base PID + 0x10).
    DevicePreset {
        name: "Moza R3",
        vendor_id: Some(0x346e),
        product_id: Some(0x0005),
        kind: DeviceKind::Wheel,
        max_steer_deg: 540.0,
        hub_notes: MOZA_NOTE,
    },
    DevicePreset {
        name: "Moza R3 (compat)",
        vendor_id: Some(0x346e),
        product_id: Some(0x0015),
        kind: DeviceKind::Wheel,
        max_steer_deg: 540.0,
        hub_notes: MOZA_NOTE,
    },
    DevicePreset {
        name: "Moza R5",
        vendor_id: Some(0x346e),
        product_id: Some(0x0004),
        kind: DeviceKind::Wheel,
        max_steer_deg: 540.0,
        hub_notes: MOZA_NOTE,
    },
    DevicePreset {
        name: "Moza R5 (compat)",
        vendor_id: Some(0x346e),
        product_id: Some(0x0014),
        kind: DeviceKind::Wheel,
        max_steer_deg: 540.0,
        hub_notes: MOZA_NOTE,
    },
    DevicePreset {
        name: "Moza R9",
        vendor_id: Some(0x346e),
        product_id: Some(0x0002),
        kind: DeviceKind::Wheel,
        max_steer_deg: 1080.0,
        hub_notes: MOZA_NOTE,
    },
    DevicePreset {
        name: "Moza R12",
        vendor_id: Some(0x346e),
        product_id: Some(0x0006),
        kind: DeviceKind::Wheel,
        max_steer_deg: 1080.0,
        hub_notes: MOZA_NOTE,
    },
    DevicePreset {
        name: "Moza R16",
        vendor_id: Some(0x346e),
        product_id: Some(0x0000),
        kind: DeviceKind::Wheel,
        max_steer_deg: 1080.0,
        hub_notes: MOZA_NOTE,
    },
];

/// Product-name keywords → preset, for devices whose PID we do not list
/// (boot mode, adapters, regional variants).
const NAME_MATCHES: &[(&str, DevicePreset)] = &[
    (
        "g923",
        DevicePreset {
            name: "Logitech G923",
            vendor_id: Some(0x046d),
            product_id: None,
            kind: DeviceKind::Wheel,
            max_steer_deg: 900.0,
            hub_notes: LOGITECH_NOTE,
        },
    ),
    (
        "g920",
        DevicePreset {
            name: "Logitech G920",
            vendor_id: Some(0x046d),
            product_id: None,
            kind: DeviceKind::Wheel,
            max_steer_deg: 900.0,
            hub_notes: LOGITECH_NOTE,
        },
    ),
    (
        "g29",
        DevicePreset {
            name: "Logitech G29",
            vendor_id: Some(0x046d),
            product_id: None,
            kind: DeviceKind::Wheel,
            max_steer_deg: 900.0,
            hub_notes: LOGITECH_NOTE,
        },
    ),
    (
        "moza",
        DevicePreset {
            name: "Moza wheel",
            vendor_id: Some(0x346e),
            product_id: None,
            kind: DeviceKind::Wheel,
            max_steer_deg: 900.0,
            hub_notes: MOZA_NOTE,
        },
    ),
    (
        "thrustmaster",
        DevicePreset {
            name: "Thrustmaster wheel",
            vendor_id: Some(0x044e),
            product_id: None,
            kind: DeviceKind::Wheel,
            max_steer_deg: 900.0,
            hub_notes: THRUSTMASTER_NOTE,
        },
    ),
    (
        "fanatec",
        DevicePreset {
            name: "Fanatec wheel",
            vendor_id: Some(0x0eb1),
            product_id: None,
            kind: DeviceKind::Wheel,
            max_steer_deg: 900.0,
            hub_notes: FANATEC_NOTE,
        },
    ),
];

/// Recognised preset for a device, or `None` when nothing matches.
///
/// `name` is the product string the OS reports (case-insensitive keyword
/// match). VID / PID come from the device interface; either may be missing.
pub fn detect_opt(vid: Option<u16>, pid: Option<u16>, name: &str) -> Option<DevicePreset> {
    if let (Some(v), Some(p)) = (vid, pid) {
        if let Some(preset) = TABLE
            .iter()
            .find(|t| t.vendor_id == Some(v) && t.product_id == Some(p))
        {
            return Some(*preset);
        }
    }
    let lower = name.to_lowercase();
    NAME_MATCHES
        .iter()
        .find(|(needle, _)| lower.contains(needle))
        .map(|(_, preset)| *preset)
}

/// Preset for a device, falling back to [`GENERIC_WHEEL`].
pub fn detect(vid: Option<u16>, pid: Option<u16>, name: &str) -> DevicePreset {
    detect_opt(vid, pid, name).unwrap_or(GENERIC_WHEEL)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_vid_pid_wins() {
        let p = detect_opt(Some(0x046d), Some(0xc26e), "whatever").unwrap();
        assert_eq!(p.name, "Logitech G923 (Xbox mode)");
        assert_eq!(p.max_steer_deg, 900.0);
    }

    #[test]
    fn g923_boot_mode_is_recognised() {
        let p = detect_opt(Some(0x046d), Some(0xc26d), "").unwrap();
        assert!(p.name.contains("boot mode"));
    }

    #[test]
    fn ps_edition_pids_are_recognised() {
        for pid in [0xc266, 0xc267] {
            let p = detect_opt(Some(0x046d), Some(pid), "").unwrap();
            assert!(p.name.contains("PlayStation"), "{pid:#X} → {}", p.name);
        }
    }

    #[test]
    fn moza_base_and_compat_pids() {
        let base = detect_opt(Some(0x346e), Some(0x0004), "").unwrap();
        assert_eq!(base.name, "Moza R5");
        let compat = detect_opt(Some(0x346e), Some(0x0014), "").unwrap();
        assert_eq!(compat.name, "Moza R5 (compat)");
    }

    #[test]
    fn name_keywords_cover_unknown_pids() {
        let p = detect_opt(None, None, "Logitech G923 Driving Force Racing Wheel").unwrap();
        assert_eq!(p.name, "Logitech G923");
        let p = detect_opt(Some(0x044e), Some(0x9999), "Thrustmaster T300RS").unwrap();
        assert_eq!(p.name, "Thrustmaster wheel");
        let p = detect_opt(Some(0x0eb1), Some(0x0001), "Fanatec CSL DD").unwrap();
        assert_eq!(p.name, "Fanatec wheel");
    }

    #[test]
    fn name_match_is_case_insensitive() {
        let p = detect_opt(None, None, "MOZA R9 V2").unwrap();
        assert_eq!(p.name, "Moza wheel");
    }

    #[test]
    fn unknown_device_falls_back_to_generic() {
        // detect() always returns something.
        let p = detect(Some(0x9999), Some(0x1234), "Mystery Wheel");
        assert_eq!(p.name, GENERIC_WHEEL.name);
        assert_eq!(p.max_steer_deg, 900.0);
        // detect_opt() reports the miss.
        assert!(detect_opt(Some(0x9999), Some(0x1234), "Mystery Wheel").is_none());
        assert!(detect_opt(None, None, "Xbox Wireless Controller").is_none());
    }

    #[test]
    fn every_preset_has_notes_and_a_kind() {
        for p in TABLE.iter().chain(NAME_MATCHES.iter().map(|(_, p)| p)) {
            assert!(!p.hub_notes.is_empty(), "{}", p.name);
            assert_eq!(p.kind, DeviceKind::Wheel);
            assert!(p.max_steer_deg > 0.0);
        }
    }
}
