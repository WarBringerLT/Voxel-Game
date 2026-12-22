//! Offscreen character sheets: renders every catalog farmer to PNG without
//! starting the game, so skins and proportions can be reviewed as images.
//!
//! Pure CPU rasteriser: the same part models, rig and standing pose the game
//! draws are transformed here, cube faces are back-face culled and filled
//! into a z-buffer with a camera-following sun. One PNG per character
//! (front / right side / back / three-quarter panels) plus a contact sheet
//! of all eight front views.
//!
//! Run from the repo root:
//!
//! ```text
//! cargo run -p voxel-character --example render_skins
//! ```
//!
//! Writes `renders/characters/*.png` next to the repo root (resolved from
//! `CARGO_MANIFEST_DIR`, so the working directory does not matter).

use std::io::BufWriter;
use std::path::{Path, PathBuf};

use glam::{Mat4, Vec3};
use voxel_character::{CharacterCatalog, CharacterPose, CharacterRig, PART_COUNT, build_parts};
use voxel_vehicle::VoxelModel;

/// Pixels per voxel (upper bound; sheets fit themselves to the panel).
const PANEL_W: usize = 140;
const PANEL_H: usize = 310;
/// Empty border kept around the character inside a panel.
const MARGIN: f32 = 14.0;
/// Gap between panels in a sheet.
const GAP: usize = 10;
/// Vertical background gradient (top, bottom).
const BG_TOP: [u8; 3] = [44, 48, 60];
const BG_BOT: [u8; 3] = [27, 30, 39];

/// Face directions, same order as the game's `FACE_NORMALS`.
const FACES: [[i32; 3]; 6] = [
    [1, 0, 0],
    [-1, 0, 0],
    [0, 1, 0],
    [0, -1, 0],
    [0, 0, 1],
    [0, 0, -1],
];

/// An orthographic view: `forward` points from the camera into the scene.
struct View {
    name: &'static str,
    right: Vec3,
    up: Vec3,
    forward: Vec3,
    /// Points from a surface toward the light (camera-following sun).
    light: Vec3,
}

/// View with the camera `yaw` degrees around Y and `pitch` above the
/// horizon, looking at the character (which faces +z).
fn view(yaw_deg: f32, pitch_deg: f32, name: &'static str) -> View {
    let yaw = yaw_deg.to_radians();
    let pitch = pitch_deg.to_radians();
    // Direction from the character toward the camera.
    let d = Vec3::new(
        yaw.sin() * pitch.cos(),
        pitch.sin(),
        yaw.cos() * pitch.cos(),
    );
    let forward = -d.normalize();
    let right = Vec3::Y.cross(forward).normalize();
    let up = forward.cross(right);
    let light = (-forward + Vec3::Y * 0.55 - right * 0.3).normalize();
    View {
        name,
        right,
        up,
        forward,
        light,
    }
}

/// RGBA8 image plus a z-buffer (smaller depth = nearer).
struct Img {
    w: usize,
    h: usize,
    px: Vec<[u8; 4]>,
    zbuf: Vec<f32>,
}

impl Img {
    fn new(w: usize, h: usize) -> Self {
        let bg = |y: usize| {
            let t = y as f32 / h.max(1) as f32;
            [
                (BG_TOP[0] as f32 + (BG_BOT[0] as f32 - BG_TOP[0] as f32) * t) as u8,
                (BG_TOP[1] as f32 + (BG_BOT[1] as f32 - BG_TOP[1] as f32) * t) as u8,
                (BG_TOP[2] as f32 + (BG_BOT[2] as f32 - BG_TOP[2] as f32) * t) as u8,
                255,
            ]
        };
        Self {
            w,
            h,
            px: (0..w * h).map(|i| bg(i / w)).collect(),
            zbuf: vec![f32::INFINITY; w * h],
        }
    }

    fn blit(&mut self, other: &Img, ox: usize, oy: usize) {
        for y in 0..other.h {
            for x in 0..other.w {
                let i = y * other.w + x;
                self.px[(oy + y) * self.w + ox + x] = other.px[i];
            }
        }
    }
}

/// World-space bounds of every filled cell corner of the posed parts.
fn char_bounds(parts: [&VoxelModel; PART_COUNT], mats: &[Mat4; PART_COUNT]) -> (Vec3, Vec3) {
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = Vec3::splat(f32::NEG_INFINITY);
    for (model, m) in parts.iter().zip(mats) {
        let [w, h, d] = model.size;
        let pivot = Vec3::from(model.pivot);
        for gz in 0..d {
            for gy in 0..h {
                for gx in 0..w {
                    if model.get(gx, gy, gz) == 0 {
                        continue;
                    }
                    let base = Vec3::new(gx as f32, gy as f32, gz as f32) - pivot;
                    for dz in 0..2 {
                        for dy in 0..2 {
                            for dx in 0..2 {
                                let p = m.project_point3(
                                    base + Vec3::new(dx as f32, dy as f32, dz as f32),
                                );
                                lo = lo.min(p);
                                hi = hi.max(p);
                            }
                        }
                    }
                }
            }
        }
    }
    (lo, hi)
}

/// Projects a character-space point to `(screen_x, screen_y, depth)`.
fn project(p: Vec3, center: Vec3, v: &View, scale: f32, cx: f32, cy: f32) -> (f32, f32, f32) {
    let rel = p - center;
    (
        cx + rel.dot(v.right) * scale,
        cy - rel.dot(v.up) * scale,
        rel.dot(v.forward),
    )
}

/// Fills one projected quad (two triangles) with a flat colour.
fn fill_quad(img: &mut Img, q: [(f32, f32, f32); 4], color: [u8; 3]) {
    fill_tri(img, q[0], q[1], q[2], color);
    fill_tri(img, q[0], q[2], q[3], color);
}

fn fill_tri(
    img: &mut Img,
    a: (f32, f32, f32),
    b: (f32, f32, f32),
    c: (f32, f32, f32),
    color: [u8; 3],
) {
    let denom = (b.1 - c.1) * (a.0 - c.0) + (c.0 - b.0) * (a.1 - c.1);
    if denom.abs() < 1e-6 {
        return;
    }
    let minx = a.0.min(b.0).min(c.0).floor().max(0.0) as usize;
    let miny = a.1.min(b.1).min(c.1).floor().max(0.0) as usize;
    let maxx = (a.0.max(b.0).max(c.0).ceil() + 1.0).min(img.w as f32 - 1.0) as usize;
    let maxy = (a.1.max(b.1).max(c.1).ceil() + 1.0).min(img.h as f32 - 1.0) as usize;
    if minx > maxx || miny > maxy {
        return;
    }
    for py in miny..=maxy {
        for px in minx..=maxx {
            let x = px as f32 + 0.5;
            let y = py as f32 + 0.5;
            let t0 = ((b.1 - c.1) * (x - c.0) + (c.0 - b.0) * (y - c.1)) / denom;
            let t1 = ((c.1 - a.1) * (x - a.0) + (a.0 - c.0) * (y - a.1)) / denom;
            let t2 = 1.0 - t0 - t1;
            // Tolerance: pixel centres sitting exactly on a shared edge can
            // round to a hair outside both triangles and would leave a 1 px
            // hole in the voxel lattice.
            let eps = 1e-4;
            if t0 < -eps
                || t1 < -eps
                || t2 < -eps
                || t0 > 1.0 + eps
                || t1 > 1.0 + eps
                || t2 > 1.0 + eps
            {
                continue;
            }
            let z = t0 * a.2 + t1 * b.2 + t2 * c.2;
            let i = py * img.w + px;
            if z < img.zbuf[i] {
                img.zbuf[i] = z;
                img.px[i] = [color[0], color[1], color[2], 255];
            }
        }
    }
}

/// Renders one character in one orthographic view into a panel-sized image.
fn render_panel(parts: [&VoxelModel; PART_COUNT], mats: &[Mat4; PART_COUNT], v: &View) -> Img {
    let (lo, hi) = char_bounds(parts, mats);
    let center = (lo + hi) * 0.5;
    // One scale for all views of this character: the tightest fit of the
    // bounds box seen from any of the four view directions.
    let mut w_ext = 0.0f32;
    let mut h_ext = 0.0f32;
    for dz in 0..2 {
        for dy in 0..2 {
            for dx in 0..2 {
                let corner = Vec3::new(
                    lo.x + dx as f32 * (hi.x - lo.x),
                    lo.y + dy as f32 * (hi.y - lo.y),
                    lo.z + dz as f32 * (hi.z - lo.z),
                );
                let rel = corner - center;
                w_ext = w_ext.max(rel.dot(v.right).abs());
                h_ext = h_ext.max(rel.dot(v.up).abs());
            }
        }
    }
    let scale = ((PANEL_W as f32 - 2.0 * MARGIN) / (2.0 * w_ext))
        .min((PANEL_H as f32 - 2.0 * MARGIN) / (2.0 * h_ext));
    let cx = PANEL_W as f32 / 2.0;
    let cy = PANEL_H as f32 / 2.0;
    let mut img = Img::new(PANEL_W, PANEL_H);
    for (model, m) in parts.iter().zip(mats) {
        let [w, h, d] = model.size;
        let pivot = Vec3::from(model.pivot);
        for gz in 0..d {
            for gy in 0..h {
                for gx in 0..w {
                    let mat = model.get(gx, gy, gz);
                    if mat == 0 {
                        continue;
                    }
                    let albedo = model.material_of(mat).color;
                    let base = Vec3::new(gx as f32, gy as f32, gz as f32) - pivot;
                    for &n in FACES.iter() {
                        let n_world = m
                            .transform_vector3(Vec3::new(n[0] as f32, n[1] as f32, n[2] as f32))
                            .normalize();
                        // Back faces point away from the camera.
                        if n_world.dot(v.forward) >= 0.0 {
                            continue;
                        }
                        let axis = if n[0] != 0 {
                            0
                        } else if n[1] != 0 {
                            1
                        } else {
                            2
                        };
                        let want = if n[axis] > 0 { 1.0 } else { 0.0 };
                        // Face corners walked around the perimeter (q0->q1->q2->q3),
                        // so fill_quad's fan (q0,q1,q2)+(q0,q2,q3) tiles the square.
                        let mut q = [(0.0f32, 0.0f32, 0.0f32); 4];
                        for (k, [cu, cw]) in [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]
                            .iter()
                            .enumerate()
                        {
                            let c = match axis {
                                0 => [want, *cu, *cw],
                                1 => [*cw, want, *cu],
                                _ => [*cu, *cw, want],
                            };
                            let p = m.project_point3(base + Vec3::from_array(c));
                            q[k] = project(p, center, v, scale, cx, cy);
                        }
                        // Flat Lambert + ambient, camera-following sun.
                        let bright = 0.52 + 0.48 * n_world.dot(v.light).max(0.0);
                        let color = [
                            (albedo[0] as f32 * bright).min(255.0) as u8,
                            (albedo[1] as f32 * bright).min(255.0) as u8,
                            (albedo[2] as f32 * bright).min(255.0) as u8,
                        ];
                        fill_quad(&mut img, q, color);
                    }
                }
            }
        }
    }
    img
}

/// Lowercase, `[a-z0-9_]` file stem from a character name.
fn slug(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect()
}

fn save_png(path: &Path, img: &Img) -> std::io::Result<()> {
    let file = std::fs::File::create(path)?;
    let mut enc = png::Encoder::new(BufWriter::new(file), img.w as u32, img.h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header()?;
    let flat: Vec<u8> = img.px.iter().flat_map(|p| p.iter().copied()).collect();
    writer.write_image_data(&flat)?;
    Ok(())
}

fn main() -> std::io::Result<()> {
    let views = [
        view(0.0, 0.0, "front"),
        view(90.0, 0.0, "side"),
        view(180.0, 0.0, "back"),
        view(35.0, 14.0, "three-quarter"),
    ];
    let out_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../renders/characters");
    std::fs::create_dir_all(&out_dir)?;

    let mut fronts: Vec<(String, Img)> = Vec::new();
    let mut count = 0;
    for def in CharacterCatalog::all().iter() {
        let parts = build_parts(def);
        let rig = CharacterRig::from_def(def);
        let mats = CharacterPose::default().part_matrices(&rig);

        // Four-view sheet for this character.
        let mut sheet = Img::new(4 * PANEL_W + 5 * GAP, PANEL_H + 2 * GAP);
        for (i, v) in views.iter().enumerate() {
            let panel = render_panel(parts.parts(), &mats, v);
            sheet.blit(&panel, GAP + i * (PANEL_W + GAP), GAP);
        }
        let stem = format!("{:02}_{}", def.id, slug(def.name));
        save_png(&out_dir.join(format!("{stem}.png")), &sheet)?;
        fronts.push((stem, render_panel(parts.parts(), &mats, &views[0])));
        count += 1;
        let names = views.iter().map(|v| v.name).collect::<Vec<_>>().join(", ");
        println!("{}: {} ({names})", def.name, def.id);
    }

    // Contact sheet: all eight front views, 4 columns × 2 rows.
    let cols = 4;
    let rows = fronts.len().div_ceil(cols);
    let mut contact = Img::new(
        cols * PANEL_W + (cols + 1) * GAP,
        rows * PANEL_H + (rows + 1) * GAP,
    );
    for (i, (_, panel)) in fronts.iter().enumerate() {
        let (col, row) = (i % cols, i / cols);
        contact.blit(
            panel,
            GAP + col * (PANEL_W + GAP),
            GAP + row * (PANEL_H + GAP),
        );
    }
    save_png(&out_dir.join("all_characters_front.png"), &contact)?;
    println!("contact sheet written");

    println!(
        "done: {} character sheets + 1 contact sheet in {}",
        count,
        out_dir.display()
    );
    Ok(())
}
