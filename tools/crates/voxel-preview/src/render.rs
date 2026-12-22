//! The offscreen rasteriser: cube-face z-buffer rendering to an RGBA image.
//!
//! This is the rendering the game's `CharacterDrawer` approximates on the GPU,
//! reproduced on the CPU so models can be reviewed as PNGs without a window or
//! a Vulkan adapter. It is deliberately simple: every filled cell emits its six
//! faces, back faces are culled against the view direction, and the rest is
//! filled into a z-buffer with a flat Lambert + ambient term from a
//! camera-following sun. The look (palette, shading, background gradient) is
//! the one the owner signed off on — keep it stable.
//!
//! The unit of rendering is a [`RenderItem`]: one `VoxelModel` placed by one
//! model matrix. A posed character is ten items; a standalone prop is one.

use std::io::BufWriter;
use std::path::Path;

use glam::{Mat4, Vec3};
use voxel_vehicle::VoxelModel;

/// Pixels per voxel is derived from the panel size and the model bounds, so
/// panels only need their pixel extent here.
/// Empty border kept around the subject inside a panel.
const MARGIN: f32 = 14.0;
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

/// One model placed in the scene by a model matrix. Mesh vertices are read
/// pivot-relative (as `build_mesh` does), so `matrix` must map the part's hinge
/// onto the body — for a character part that is its [`CharacterPose`] matrix.
#[derive(Debug, Clone)]
pub struct RenderItem {
    pub model: VoxelModel,
    pub matrix: Mat4,
}

/// An orthographic view: `forward` points from the camera into the scene.
#[derive(Debug, Clone, Copy)]
pub struct View {
    right: Vec3,
    up: Vec3,
    forward: Vec3,
    /// Points from a surface toward the light (camera-following sun).
    light: Vec3,
}

impl View {
    /// View with the camera `yaw` degrees around Y and `pitch` above the
    /// horizon, looking at the origin (the subject faces +z).
    pub fn new(yaw_deg: f32, pitch_deg: f32) -> Self {
        let yaw = yaw_deg.to_radians();
        let pitch = pitch_deg.to_radians();
        // Direction from the subject toward the camera.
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
            right,
            up,
            forward,
            light,
        }
    }
}

/// RGBA8 image plus a z-buffer (smaller depth = nearer).
pub struct Img {
    pub w: usize,
    pub h: usize,
    px: Vec<[u8; 4]>,
    zbuf: Vec<f32>,
}

impl Img {
    pub fn new(w: usize, h: usize) -> Self {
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

    /// Copies `other` into this image with its top-left at `(ox, oy)`.
    pub fn blit(&mut self, other: &Img, ox: usize, oy: usize) {
        for y in 0..other.h {
            for x in 0..other.w {
                let i = y * other.w + x;
                self.px[(oy + y) * self.w + ox + x] = other.px[i];
            }
        }
    }
}

/// World-space bounds of every filled cell corner of the items.
pub fn items_bounds(items: &[RenderItem]) -> (Vec3, Vec3) {
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = Vec3::splat(f32::NEG_INFINITY);
    for item in items {
        let [w, h, d] = item.model.size;
        let pivot = Vec3::from(item.model.pivot);
        for gz in 0..d {
            for gy in 0..h {
                for gx in 0..w {
                    if item.model.get(gx, gy, gz) == 0 {
                        continue;
                    }
                    let base = Vec3::new(gx as f32, gy as f32, gz as f32) - pivot;
                    for dz in 0..2 {
                        for dy in 0..2 {
                            for dx in 0..2 {
                                let p = item.matrix.project_point3(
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

/// Projects a world-space point to `(screen_x, screen_y, depth)`.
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

/// Centre and pixel scale that fit the bounds box (as seen from `v`) into a
/// `panel_w` × `panel_h` image with a margin. One scale for the whole box:
/// the tightest fit of its eight corners.
pub fn fit_bounds((lo, hi): (Vec3, Vec3), v: &View, panel_w: usize, panel_h: usize) -> (Vec3, f32) {
    let center = (lo + hi) * 0.5;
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
    let scale = ((panel_w as f32 - 2.0 * MARGIN) / (2.0 * w_ext.max(1e-3)))
        .min((panel_h as f32 - 2.0 * MARGIN) / (2.0 * h_ext.max(1e-3)));
    (center, scale)
}

/// Renders `items` in one orthographic view, fit to a `panel_w` × `panel_h`
/// image. One scale is used for the whole subject: the tightest fit of the
/// bounds box seen from this view direction.
pub fn render_panel(items: &[RenderItem], v: &View, panel_w: usize, panel_h: usize) -> Img {
    let (center, scale) = fit_bounds(items_bounds(items), v, panel_w, panel_h);
    render_panel_fixed(items, v, panel_w, panel_h, center, scale)
}

/// Renders `items` with a caller-chosen camera fit — pass the same
/// `(center, scale)` to every frame of an animation so the subject keeps a
/// constant size across the strip (see [`fit_bounds`]).
pub fn render_panel_fixed(
    items: &[RenderItem],
    v: &View,
    panel_w: usize,
    panel_h: usize,
    center: Vec3,
    scale: f32,
) -> Img {
    let cx = panel_w as f32 / 2.0;
    let cy = panel_h as f32 / 2.0;
    let mut img = Img::new(panel_w, panel_h);
    for item in items {
        let [w, h, d] = item.model.size;
        let pivot = Vec3::from(item.model.pivot);
        for gz in 0..d {
            for gy in 0..h {
                for gx in 0..w {
                    let mat = item.model.get(gx, gy, gz);
                    if mat == 0 {
                        continue;
                    }
                    let albedo = item.model.material_of(mat).color;
                    let base = Vec3::new(gx as f32, gy as f32, gz as f32) - pivot;
                    for &n in FACES.iter() {
                        let n_world = item
                            .matrix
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
                            let p = item.matrix.project_point3(base + Vec3::from_array(c));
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

/// Lowercase, `[a-z0-9_]` file stem from a name.
pub fn slug(name: &str) -> String {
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

/// Writes `img` as an 8-bit RGBA PNG.
pub fn save_png(path: &Path, img: &Img) -> std::io::Result<()> {
    let file = std::fs::File::create(path)?;
    let mut enc = png::Encoder::new(BufWriter::new(file), img.w as u32, img.h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header()?;
    let flat: Vec<u8> = img.px.iter().flat_map(|p| p.iter().copied()).collect();
    writer.write_image_data(&flat)?;
    Ok(())
}

/// Lays `panels` out in a grid of `cols` columns with `gap` px between cells
/// and around the border; returns the composited sheet. Panels are borrowed so
/// callers can compose from images they still own (e.g. a subject's first
/// panel without cloning it).
pub fn contact_sheet(panels: &[&Img], cols: usize, gap: usize) -> Img {
    let cols = cols.max(1);
    let rows = panels.len().div_ceil(cols);
    let cell_w = panels.iter().map(|p| p.w).max().unwrap_or(0);
    let cell_h = panels.iter().map(|p| p.h).max().unwrap_or(0);
    let mut sheet = Img::new(
        cols * cell_w + (cols + 1) * gap,
        rows * cell_h + (rows + 1) * gap,
    );
    for (i, panel) in panels.iter().enumerate() {
        let (col, row) = (i % cols, i / cols);
        sheet.blit(
            panel,
            gap + col * (cell_w + gap),
            gap + row * (cell_h + gap),
        );
    }
    sheet
}
