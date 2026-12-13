//! Day / night light rig: game clock → marcher `SceneLighting`.
//!
//! Every value is keyed on the **sun elevation** (degrees) and linearly
//! interpolated between the rows of [`KEYS`]. The 24° row is the old fixed
//! golden-hour rig (`SceneLighting::default()`), so that look returns each
//! evening (≈ 18:10) and, mirrored, each morning (≈ 07:45).
//!
//! The marcher has one directional light. While the sun is up it is the
//! sun; once the sun is below the horizon it becomes a cool moon light
//! opposite the sun, fading in through dusk. Both are dark at the hand-over
//! (sun on the horizon), so the switch never pops. The light direction is
//! always kept a little above the horizon so shadow rays stay sane.

use glam::Vec3;
use voxel_march::SceneLighting;
use voxel_time::SunPosition;

/// One row of the rig at a given sun elevation.
#[derive(Debug, Clone, Copy)]
struct Key {
    elev: f32,
    sun: Vec3,
    sky_horizon: Vec3,
    sky_zenith: Vec3,
    haze: Vec3,
    ambient_sky: Vec3,
    ambient_ground: Vec3,
    exposure: f32,
}

const fn v(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, y, z)
}

/// Sun-elevation keyframes, lowest first. Linear RGB.
const KEYS: [Key; 9] = [
    // Deep night (sun ≥ 12° below): dark blue, still readable.
    Key {
        elev: -12.0,
        sun: v(0.0, 0.0, 0.0),
        sky_horizon: v(0.030, 0.045, 0.095),
        sky_zenith: v(0.008, 0.014, 0.040),
        haze: v(0.030, 0.042, 0.080),
        ambient_sky: v(0.13, 0.17, 0.30),
        ambient_ground: v(0.035, 0.040, 0.060),
        exposure: 1.30,
    },
    // Nautical dusk: last violet on the horizon.
    Key {
        elev: -6.0,
        sun: v(0.0, 0.0, 0.0),
        sky_horizon: v(0.20, 0.13, 0.17),
        sky_zenith: v(0.035, 0.055, 0.13),
        haze: v(0.13, 0.10, 0.14),
        ambient_sky: v(0.16, 0.18, 0.30),
        ambient_ground: v(0.050, 0.045, 0.055),
        exposure: 1.15,
    },
    // Civil dusk: orange band, blue overhead.
    Key {
        elev: -2.0,
        sun: v(0.0, 0.0, 0.0),
        sky_horizon: v(0.70, 0.34, 0.18),
        sky_zenith: v(0.08, 0.13, 0.30),
        haze: v(0.42, 0.26, 0.18),
        ambient_sky: v(0.24, 0.24, 0.34),
        ambient_ground: v(0.090, 0.070, 0.055),
        exposure: 0.95,
    },
    // Sun on the horizon: no direct light yet.
    Key {
        elev: 0.0,
        sun: v(0.0, 0.0, 0.0),
        sky_horizon: v(0.95, 0.48, 0.22),
        sky_zenith: v(0.12, 0.20, 0.42),
        haze: v(0.62, 0.40, 0.24),
        ambient_sky: v(0.30, 0.30, 0.40),
        ambient_ground: v(0.12, 0.09, 0.06),
        exposure: 0.85,
    },
    // Sunrise / sunset: deep warm key.
    Key {
        elev: 5.0,
        sun: v(2.0, 1.0, 0.44),
        sky_horizon: v(1.00, 0.60, 0.32),
        sky_zenith: v(0.16, 0.29, 0.60),
        haze: v(0.78, 0.52, 0.30),
        ambient_sky: v(0.36, 0.40, 0.53),
        ambient_ground: v(0.17, 0.13, 0.08),
        exposure: 0.76,
    },
    // Golden hour: exactly the old fixed rig (SceneLighting::default()).
    Key {
        elev: 24.0,
        sun: v(3.0, 2.1, 1.2),
        sky_horizon: v(0.95, 0.70, 0.40),
        sky_zenith: v(0.20, 0.36, 0.72),
        haze: v(0.80, 0.62, 0.36),
        ambient_sky: v(0.42, 0.48, 0.62),
        ambient_ground: v(0.20, 0.17, 0.10),
        exposure: 0.72,
    },
    // Mid-morning / afternoon.
    Key {
        elev: 40.0,
        sun: v(3.1, 2.6, 2.0),
        sky_horizon: v(0.78, 0.74, 0.66),
        sky_zenith: v(0.17, 0.35, 0.76),
        haze: v(0.72, 0.66, 0.54),
        ambient_sky: v(0.42, 0.50, 0.66),
        ambient_ground: v(0.20, 0.18, 0.12),
        exposure: 0.69,
    },
    // High summer sun.
    Key {
        elev: 55.0,
        sun: v(3.2, 2.95, 2.55),
        sky_horizon: v(0.70, 0.75, 0.80),
        sky_zenith: v(0.13, 0.32, 0.78),
        haze: v(0.66, 0.67, 0.64),
        ambient_sky: v(0.42, 0.51, 0.68),
        ambient_ground: v(0.20, 0.18, 0.13),
        exposure: 0.67,
    },
    Key {
        elev: 90.0,
        sun: v(3.2, 3.0, 2.7),
        sky_horizon: v(0.68, 0.75, 0.82),
        sky_zenith: v(0.12, 0.31, 0.78),
        haze: v(0.64, 0.67, 0.66),
        ambient_sky: v(0.42, 0.51, 0.68),
        ambient_ground: v(0.20, 0.18, 0.13),
        exposure: 0.66,
    },
];

/// Moonlight colour at full strength (cool blue, low).
const MOON: Vec3 = v(0.22, 0.28, 0.46);
/// Light direction never drops below this elevation (degrees).
const MIN_LIGHT_ELEVATION_DEG: f32 = 3.0;

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn sample(elev: f32) -> Key {
    let first = KEYS[0];
    if elev <= first.elev {
        return first;
    }
    for pair in KEYS.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if elev <= b.elev {
            let t = (elev - a.elev) / (b.elev - a.elev);
            return Key {
                elev,
                sun: a.sun.lerp(b.sun, t),
                sky_horizon: a.sky_horizon.lerp(b.sky_horizon, t),
                sky_zenith: a.sky_zenith.lerp(b.sky_zenith, t),
                haze: a.haze.lerp(b.haze, t),
                ambient_sky: a.ambient_sky.lerp(b.ambient_sky, t),
                ambient_ground: a.ambient_ground.lerp(b.ambient_ground, t),
                exposure: a.exposure + (b.exposure - a.exposure) * t,
            };
        }
    }
    KEYS[KEYS.len() - 1]
}

fn direction(elevation_deg: f32, azimuth_rad: f32) -> Vec3 {
    let e = elevation_deg.max(MIN_LIGHT_ELEVATION_DEG).to_radians();
    let (se, ce) = e.sin_cos();
    let (sa, ca) = azimuth_rad.sin_cos();
    Vec3::new(sa * ce, se, ca * ce).normalize()
}

/// Where the moon light comes from for a given sun: opposite azimuth,
/// climbing as the sun sinks (≈ 20° at sunset, ≈ 38° at 01:00).
pub fn moon_position(sun: SunPosition) -> SunPosition {
    let below = (-sun.elevation_degrees()).max(0.0);
    SunPosition {
        elevation: (20.0 + 1.2 * below).to_radians(),
        azimuth: (sun.azimuth + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU),
    }
}

/// The light rig for a sun position.
pub fn lighting_for_sun(sun: SunPosition) -> SceneLighting {
    let elev = sun.elevation_degrees();
    let key = sample(elev);
    let base = SceneLighting::default();
    let (dir, color) = if elev > 0.0 {
        (direction(elev, sun.azimuth), key.sun)
    } else {
        let moon = moon_position(sun);
        let k = smoothstep(-1.0, -9.0, elev);
        (direction(moon.elevation_degrees(), moon.azimuth), MOON * k)
    };
    SceneLighting {
        sun_dir: dir,
        sun_color: color,
        sky_horizon: key.sky_horizon,
        sky_zenith: key.sky_zenith,
        haze: key.haze,
        ambient_sky: key.ambient_sky,
        ambient_ground: key.ambient_ground,
        exposure: key.exposure,
        haze_start: base.haze_start,
        haze_end: base.haze_end,
        // Real sun elevation, not the clamped key direction: god rays and
        // other lens effects fade out at night.
        sun_up: smoothstep(-2.0, 8.0, elev),
    }
}

/// The light rig for the clock's time of day.
pub fn lighting_for(clock: &voxel_time::GameClock) -> SceneLighting {
    lighting_for_sun(clock.sun())
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxel_time::sun_position;

    fn luma(v: Vec3) -> f32 {
        v.dot(Vec3::new(0.2126, 0.7152, 0.0722))
    }

    #[test]
    fn golden_hour_row_is_the_old_rig() {
        let sun = SunPosition {
            elevation: 24f32.to_radians(),
            azimuth: 280f32.to_radians(),
        };
        let l = lighting_for_sun(sun);
        let d = SceneLighting::default();
        assert!((l.sun_color - d.sun_color).length() < 1e-4);
        assert!((l.sky_horizon - d.sky_horizon).length() < 1e-4);
        assert!((l.sky_zenith - d.sky_zenith).length() < 1e-4);
        assert!((l.haze - d.haze).length() < 1e-4);
        assert!((l.ambient_sky - d.ambient_sky).length() < 1e-4);
        assert!((l.ambient_ground - d.ambient_ground).length() < 1e-4);
        assert!((l.exposure - d.exposure).abs() < 1e-4);
        // The old fixed direction sits at ≈ 24.2°.
        assert!((l.sun_dir.y - d.sun_dir.y).abs() < 0.01);
    }

    #[test]
    fn light_is_continuous_and_stays_above_the_horizon() {
        let mut prev: Option<SceneLighting> = None;
        for minute in 0..(24 * 60) {
            let l = lighting_for_sun(sun_position(minute as f64 / 60.0));
            assert!(
                l.sun_dir.y >= MIN_LIGHT_ELEVATION_DEG.to_radians().sin() - 1e-4,
                "light below horizon at minute {minute}"
            );
            assert!((l.sun_dir.length() - 1.0).abs() < 1e-4);
            if let Some(p) = prev {
                // No pops: a game minute changes the key light only a little.
                assert!(
                    (l.sun_color - p.sun_color).length() < 0.08,
                    "key jump at minute {minute}"
                );
                assert!((l.ambient_sky - p.ambient_sky).length() < 0.02);
            }
            prev = Some(l);
        }
    }

    #[test]
    fn night_is_dark_blue_but_playable() {
        let night = lighting_for_sun(sun_position(1.0));
        let noon = lighting_for_sun(sun_position(13.0));
        let amb = night.ambient_sky;
        assert!(amb.z > amb.x && amb.z > amb.y, "blue ambient");
        assert!(luma(amb) > 0.08, "not pitch black");
        assert!(luma(night.sun_color) < 0.2 * luma(noon.sun_color));
        assert!(luma(night.sky_zenith) < 0.1 * luma(noon.sky_zenith));
        // Moon light comes from the south at night (sun is due north).
        assert!(night.sun_dir.z < 0.0);
    }

    #[test]
    fn noon_is_brightest_and_whiter_than_sunset() {
        let noon = lighting_for_sun(sun_position(13.0));
        let evening = lighting_for_sun(sun_position(20.5));
        assert!(luma(noon.sun_color) > luma(evening.sun_color));
        let warm = |c: Vec3| c.z / c.x.max(1e-4);
        assert!(warm(evening.sun_color) < warm(noon.sun_color));
    }
}
