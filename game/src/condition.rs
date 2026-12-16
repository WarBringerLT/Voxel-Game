//! Machine condition (wear): every tractor, harvester, implement and header
//! starts at 100 % when bought or spawned, wears with normal use, takes
//! impact damage when it hits something at speed, and is repaired at the
//! mechanic garage (F, for a price).
//!
//! | Condition | Effect |
//! |---|---|
//! | 100 % → 20 % | attachment yield falls in step, 100 % → 20 % |
//! | below 20 % | attachment yield stays at 20 % |
//! | below 10 % | attachment refuses to work: hitch / unhitch only, tow it to the garage |

use voxel_vehicle::{HeaderSpec, ImplementKind, TractorKind};

/// Under this an attachment refuses to start or work.
pub const BROKEN_BELOW: f32 = 0.10;
/// The yield floor (reached at this condition and below).
pub const YIELD_FLOOR: f32 = 0.20;

/// Vehicle wear per kilometre driven (≈ 250 km from new to scrap).
pub const VEHICLE_WEAR_PER_KM: f32 = 0.004;
/// Vehicle wear per real hour with the engine running.
pub const VEHICLE_WEAR_PER_ENGINE_HOUR: f32 = 0.03;
/// Attachment wear per real second of field work (≈ 5 h of work to scrap).
pub const WORK_WEAR_PER_SEC: f32 = 1.0 / (5.0 * 3600.0);
/// Attachment wear per kilometre towed or carried.
pub const TOW_WEAR_PER_KM: f32 = 0.002;

/// Impacts slower than this do no damage (m/s, ≈ 5 km/h).
pub const IMPACT_MIN_MS: f32 = 1.5;
/// Damage per m/s above [`IMPACT_MIN_MS`].
pub const IMPACT_PER_MS: f32 = 0.03;
/// Most one hit can take.
pub const IMPACT_MAX: f32 = 0.30;
/// Seconds after a hit before the next one counts (pushing against a wall
/// is one hit, not one per tick).
pub const IMPACT_COOLDOWN: f32 = 0.6;

/// Share of the buy price a full repair from 0 % costs.
const REPAIR_SHARE: f64 = 0.15;
/// Smallest repair bill (pence).
const MIN_REPAIR_PENCE: i64 = 500;
/// Within this of the garage door (cubes, ≈ 9 m) machines can be repaired.
pub const GARAGE_REACH: f32 = 360.0;

/// Attachment output multiplier: equal to the condition, never below 20 %.
pub fn yield_factor(condition: f32) -> f32 {
    condition.clamp(YIELD_FLOOR, 1.0)
}

/// Too worn to start or work.
pub fn broken(condition: f32) -> bool {
    condition < BROKEN_BELOW
}

/// Damage for a hit at `speed_ms` (absolute), 0 when too slow to matter.
pub fn impact_damage(speed_ms: f32) -> f32 {
    ((speed_ms.abs() - IMPACT_MIN_MS) * IMPACT_PER_MS).clamp(0.0, IMPACT_MAX)
}

/// Takes `amount` off `condition`, clamped to 0..1.
pub fn wear(condition: &mut f32, amount: f32) {
    *condition = (*condition - amount.max(0.0)).clamp(0.0, 1.0);
}

/// Repair bill (pence) to bring `condition` back to 100 % on a machine that
/// costs `buy_pence` new. 0 when nothing needs doing.
pub fn repair_pence(buy_pence: i64, condition: f32) -> i64 {
    let missing = (1.0 - condition.clamp(0.0, 1.0)) as f64;
    if missing < 0.005 {
        return 0;
    }
    ((buy_pence as f64 * REPAIR_SHARE * missing).round() as i64).max(MIN_REPAIR_PENCE)
}

/// New price of a tractor model.
pub fn tractor_price(kind: TractorKind) -> i64 {
    voxel_vehicle::tractor_def(kind).price_pence
}

/// New price of an implement.
pub fn implement_price(kind: ImplementKind) -> i64 {
    crate::shop::equipment_of(kind).buy_pence()
}

/// New price of the harvester.
pub fn harvester_price() -> i64 {
    voxel_economy::HARVESTER_BUY_PENCE
}

/// New price of a header.
pub fn header_price(spec: &HeaderSpec) -> i64 {
    spec.price_pence
}

/// Alert line for a box, when the machine needs attention.
pub fn alert(condition: f32) -> Option<String> {
    if broken(condition) {
        Some("Broken down: tow it to the garage for repair".into())
    } else if condition < YIELD_FLOOR {
        Some("Badly worn: repair it at the garage".into())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yield_follows_condition_down_to_the_floor() {
        assert!((yield_factor(1.0) - 1.0).abs() < 1e-6);
        assert!((yield_factor(0.6) - 0.6).abs() < 1e-6);
        assert!((yield_factor(0.15) - YIELD_FLOOR).abs() < 1e-6);
        assert!(broken(0.05) && !broken(0.15));
    }

    #[test]
    fn slow_bumps_are_free_and_hard_hits_are_capped() {
        assert_eq!(impact_damage(1.0), 0.0);
        assert!(impact_damage(5.0) > 0.0);
        assert!((impact_damage(100.0) - IMPACT_MAX).abs() < 1e-6);
    }

    #[test]
    fn repairs_cost_more_the_worse_it_is() {
        assert_eq!(repair_pence(1_000_000, 1.0), 0);
        let half = repair_pence(1_000_000, 0.5);
        assert_eq!(half, 75_000);
        assert!(repair_pence(1_000_000, 0.0) > half);
        assert_eq!(repair_pence(1_000, 0.9), MIN_REPAIR_PENCE);
    }
}
