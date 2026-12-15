//! Client-side visual effects: the knobs, the sun's screen position for the
//! rays, and the cloud field (CPU mirror of `march.wgsl`).

use glam::Vec3;

use crate::camera::CameraSnapshot;
use crate::renderer::SceneLighting;

/// Height of the cloud layer in cubes (1 cube = 1 inch, so about 80 m).
/// Must match `CLOUD_HEIGHT` in `march.wgsl`.
pub const CLOUD_HEIGHT: f32 = 3200.0;

/// Post-processing and cloud knobs. [`VisualFx::OFF`] is the plain picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VisualFx {
    /// Master switch for the final pass (everything below except clouds).
    pub post: bool,
    pub fxaa: bool,
    /// 0..1.
    pub sharpness: f32,
    /// 0..1.
    pub warmth: f32,
    /// 1 = unchanged.
    pub saturation: f32,
    /// 1 = unchanged.
    pub contrast: f32,
    /// 0..1.
    pub vignette: f32,
    /// 0..1.
    pub bloom: f32,
    /// Samples per pixel toward the sun; 0 = no rays.
    pub ray_samples: u32,
    /// 0..1.
    pub ray_strength: f32,
    /// Least cloud cover shown, so fair days still have passing clouds.
    pub fair_clouds: f32,
    /// How much of the sun a cloud blocks on the ground, 0..1.
    pub cloud_shadows: f32,
}

impl VisualFx {
    pub const OFF: Self = Self {
        post: false,
        fxaa: false,
        sharpness: 0.0,
        warmth: 0.0,
        saturation: 1.0,
        contrast: 1.0,
        vignette: 0.0,
        bloom: 0.0,
        ray_samples: 0,
        ray_strength: 0.0,
        fair_clouds: 0.0,
        cloud_shadows: 0.0,
    };
}

impl Default for VisualFx {
    fn default() -> Self {
        Self::OFF
    }
}

/// Sun position in screen UV (x right, y down) and how strongly its rays
/// show (0 = behind the camera, far off screen, set, or clouded over).
pub(crate) fn sun_on_screen(
    camera: CameraSnapshot,
    light: &SceneLighting,
    cover: f32,
    tan_half_fov_y: f32,
    aspect: f32,
) -> ([f32; 2], f32) {
    let sun = light.sun_dir.normalize_or(Vec3::Y);
    let z = sun.dot(camera.forward());
    if z <= 0.05 {
        return ([0.5, 0.5], 0.0);
    }
    let x = sun.dot(camera.right()) / z / (tan_half_fov_y * aspect);
    let y = sun.dot(camera.up()) / z / tan_half_fov_y;
    let key = light.sun_color.dot(Vec3::new(0.2126, 0.7152, 0.0722));
    let strength = smoothstep(0.05, 0.4, z)
        * (1.0 - smoothstep(1.0, 2.2, x.abs().max(y.abs())))
        * smoothstep(0.0, 0.05, sun.y)
        * (key / 1.5).clamp(0.0, 1.0)
        * (1.0 - 0.8 * smoothstep(0.6, 1.0, cover));
    ([x * 0.5 + 0.5, 0.5 - y * 0.5], strength)
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn fract(x: f32) -> f32 {
    x - x.floor()
}

fn hash21(x: f32, y: f32) -> f32 {
    let (qx, qy) = (fract(x * 0.1031), fract(y * 0.1030));
    let d = qx * (qy + 33.33) + qy * (qx + 33.33);
    fract((qx + d + qy + d) * (qx + d))
}

fn value_noise(x: f32, y: f32) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let ease = |f: f32| f * f * (3.0 - 2.0 * f);
    let (u, v) = (ease(x - ix), ease(y - iy));
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    lerp(
        lerp(hash21(ix, iy), hash21(ix + 1.0, iy), u),
        lerp(hash21(ix, iy + 1.0), hash21(ix + 1.0, iy + 1.0), u),
        v,
    )
}

/// Share of the sun that reaches `pos` through the cloud layer (1 = all).
pub(crate) fn cloud_light(
    pos: [f32; 3],
    sun: Vec3,
    cover: f32,
    drift: [f32; 2],
    strength: f32,
) -> f32 {
    if strength <= 0.0 || cover < 0.01 || sun.y <= 0.02 {
        return 1.0;
    }
    let t = (CLOUD_HEIGHT - pos[1]).max(0.0) / sun.y.max(0.06);
    let k = 1.8 / CLOUD_HEIGHT;
    let x = (pos[0] + sun.x * t) * k + drift[0];
    let y = (pos[2] + sun.z * t) * k + drift[1];
    let n = value_noise(x, y) * 0.55
        + value_noise(x * 2.3 + 17.0, y * 2.3 + 17.0) * 0.30
        + value_noise(x * 5.1 - 9.0, y * 5.1 - 9.0) * 0.15;
    let thr = 1.0 - cover * 1.15;
    let opacity = smoothstep(thr - 0.12, thr + 0.22, n) * (cover * 4.0).min(1.0);
    1.0 - smoothstep(0.0, 0.45, opacity) * strength
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rays_need_the_sun_in_view() {
        let light = SceneLighting {
            sun_dir: Vec3::new(0.0, 0.3, 1.0).normalize(),
            ..SceneLighting::default()
        };
        let toward = CameraSnapshot::new([0.0; 3], 0.0, 0.0);
        let away = CameraSnapshot::new([0.0; 3], std::f32::consts::PI, 0.0);
        let (uv, strength) = sun_on_screen(toward, &light, 0.2, 0.7, 16.0 / 9.0);
        assert!(strength > 0.9);
        assert!((uv[0] - 0.5).abs() < 0.01 && uv[1] < 0.5, "{uv:?}");
        assert_eq!(sun_on_screen(away, &light, 0.2, 0.7, 16.0 / 9.0).1, 0.0);
        assert!(sun_on_screen(toward, &light, 1.0, 0.7, 16.0 / 9.0).1 < strength * 0.3);
    }

    #[test]
    fn clouds_shade_parts_of_the_ground() {
        let sun = Vec3::new(0.3, 0.8, 0.2).normalize();
        let light: Vec<f32> = (0..400)
            .map(|i| {
                let pos = [(i % 20) as f32 * 1500.0, 0.0, (i / 20) as f32 * 1500.0];
                cloud_light(pos, sun, 0.45, [0.0, 0.0], 0.6)
            })
            .collect();
        assert!(light.iter().all(|&v| (0.39..=1.0).contains(&v)));
        assert!(light.iter().any(|&v| v > 0.99), "some ground stays sunny");
        assert!(light.iter().any(|&v| v < 0.7), "some ground is shaded");
        assert_eq!(cloud_light([0.0; 3], sun, 0.45, [0.0; 2], 0.0), 1.0);
    }
}
