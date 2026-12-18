//! Minecraft-style name tags over players and NPCs (bold cyan on a dark
//! rounded plate, always facing the camera, distance-limited).
//!
//! OWNER: worker W3. Contract: `AI/FARMS_MP_PLAN.md` ("Name tags").
#![allow(dead_code)]

use voxel_march::CameraSnapshot;

use crate::theme;
use crate::ui_draw::UiDraw;

/// Bold cyan of the tag text.
pub const TAG_CYAN: theme::Color = theme::rgb(64, 224, 255, 1.0);
/// Plate behind the text (rgba 0,0,0,0.45; alpha is not gamma-encoded).
const PLATE: theme::Color = [0.0, 0.0, 0.0, 0.45];

/// One tag: the point just above the head (cube space) and its text
/// (`"[Farm] name"`).
#[derive(Debug, Clone, PartialEq)]
pub struct NameTag {
    pub head: [f32; 3],
    pub text: String,
}

/// A world point on screen: pixel position and view depth (cubes).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Projected {
    pub x: f32,
    pub y: f32,
    pub depth: f32,
}

/// Projects `p` exactly as the marcher casts rays
/// (`CameraSnapshot::primary_ray_dir`, inverted): `None` behind the camera
/// or outside the screen by more than `margin` pixels.
pub fn project(
    cam: &CameraSnapshot,
    fov_y_rad: f32,
    screen: (u32, u32),
    p: [f32; 3],
    margin: f32,
) -> Option<Projected> {
    let (w, h) = (screen.0 as f32, screen.1 as f32);
    if w < 1.0 || h < 1.0 {
        return None;
    }
    let d = glam::Vec3::from_array(p) - cam.eye_vec3();
    let depth = d.dot(cam.forward());
    if depth <= 0.05 {
        return None;
    }
    let half_v = (fov_y_rad * 0.5).tan();
    let half_h = half_v * (w / h).max(0.01);
    let ndc_x = d.dot(cam.right()) / (depth * half_h);
    let ndc_y = d.dot(cam.up()) / (depth * half_v);
    let x = (ndc_x * 0.5 + 0.5) * w;
    let y = (0.5 - ndc_y * 0.5) * h;
    if x < -margin || x > w + margin || y < -margin || y > h + margin {
        return None;
    }
    Some(Projected { x, y, depth })
}

/// Text size multiplier at `dist` of `max`: 1.0 close, 0.7 at the limit.
pub fn tag_scale(dist: f32, max: f32) -> f32 {
    1.0 - 0.3 * (dist / max.max(1.0)).clamp(0.0, 1.0)
}

/// Opacity: full until 90 % of the range, then fading to 0.
pub fn tag_alpha(dist: f32, max: f32) -> f32 {
    let t = dist / max.max(1.0);
    if t <= 0.9 {
        1.0
    } else {
        ((1.0 - t) / 0.1).clamp(0.0, 1.0)
    }
}

/// Draws the tags (far first so near ones overlap them).
pub fn draw_name_tags(
    ui: &mut UiDraw,
    screen: (u32, u32),
    camera: &CameraSnapshot,
    fov_y_deg: f32,
    tags: &[NameTag],
    max_dist_cubes: f32,
) {
    let fov = fov_y_deg.to_radians();
    let k = theme::scale(screen);
    let mut shown: Vec<(f32, Projected, &NameTag)> = tags
        .iter()
        .filter_map(|t| {
            let dist = (glam::Vec3::from_array(t.head) - camera.eye_vec3()).length();
            if dist > max_dist_cubes {
                return None;
            }
            project(camera, fov, screen, t.head, 200.0 * k).map(|p| (dist, p, t))
        })
        .collect();
    shown.sort_by(|a, b| b.0.total_cmp(&a.0));
    let was = ui.opacity();
    for (dist, p, tag) in shown {
        let size = (20.0 * k * tag_scale(dist, max_dist_cubes)).max(13.0);
        let pad = 6.0 * k.max(0.8);
        let tw = ui.text_width(true, size, &tag.text);
        let (w, h) = (tw + pad * 2.0, size + pad * 1.2);
        ui.set_opacity(was * tag_alpha(dist, max_dist_cubes));
        // Anchor: plate bottom sits on the head point.
        let (x, y) = (p.x - w * 0.5, p.y - h);
        ui.rounded_rect(x, y, w, h, 4.0 * k, PLATE);
        theme::text_left(ui, true, size, x + pad, y + h * 0.5, &tag.text, TAG_CYAN);
    }
    ui.set_opacity(was);
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: (u32, u32) = (1600, 900);
    const FOV: f32 = 70.0 * std::f32::consts::PI / 180.0;

    fn cam() -> CameraSnapshot {
        CameraSnapshot::new([0.0, 64.0, 0.0], 0.0, 0.0)
    }

    #[test]
    fn straight_ahead_is_screen_centre() {
        let p = project(&cam(), FOV, S, [0.0, 64.0, 100.0], 0.0).unwrap();
        assert!((p.x - 800.0).abs() < 0.01 && (p.y - 450.0).abs() < 0.01);
        assert!((p.depth - 100.0).abs() < 0.01);
    }

    #[test]
    fn left_right_up_signs_match_the_marcher() {
        // Yaw 0 faces +Z, right is +X.
        let r = project(&cam(), FOV, S, [20.0, 64.0, 100.0], 0.0).unwrap();
        let l = project(&cam(), FOV, S, [-20.0, 64.0, 100.0], 0.0).unwrap();
        let u = project(&cam(), FOV, S, [0.0, 84.0, 100.0], 0.0).unwrap();
        assert!(r.x > 800.0 && l.x < 800.0 && u.y < 450.0);
    }

    #[test]
    fn projection_inverts_the_primary_ray() {
        let c = CameraSnapshot::new([5.0, 70.0, -3.0], 0.7, -0.2);
        for (nx, ny) in [(0.3f32, -0.4f32), (-0.8, 0.5), (0.0, 0.0)] {
            let dir = c.primary_ray_dir(nx, ny, 1600.0 / 900.0, FOV);
            let p = c.eye_vec3() + dir * 250.0;
            let s = project(&c, FOV, S, p.to_array(), 0.0).unwrap();
            assert!((s.x - (nx * 0.5 + 0.5) * 1600.0).abs() < 0.05, "{s:?}");
            assert!((s.y - (0.5 - ny * 0.5) * 900.0).abs() < 0.05, "{s:?}");
        }
    }

    #[test]
    fn behind_and_off_screen_are_culled() {
        assert!(project(&cam(), FOV, S, [0.0, 64.0, -50.0], 0.0).is_none());
        assert!(project(&cam(), FOV, S, [500.0, 64.0, 10.0], 0.0).is_none());
    }

    #[test]
    fn scale_and_fade_follow_distance() {
        assert!(tag_scale(0.0, 100.0) > tag_scale(100.0, 100.0));
        assert_eq!(tag_alpha(50.0, 100.0), 1.0);
        assert!(tag_alpha(95.0, 100.0) < 1.0 && tag_alpha(95.0, 100.0) > 0.0);
        assert_eq!(tag_alpha(100.0, 100.0), 0.0);
    }
}
