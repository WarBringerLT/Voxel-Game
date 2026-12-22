//! Offline software rasteriser for model QA — no GPU needed.
//!
//! Renders a [`VoxelModel`] to a PNG contact sheet (six orthographic views)
//! so structure authors and reviewers can eyeball every model in seconds:
//!
//! ```text
//! cargo run -p voxel-props --bin props-preview -- outhouse
//! ```
//!
//! This is **not** the game's renderer: flat Lambert shading, orthographic
//! views, no fog or shadows. It is good enough to catch proportion,
//! floating-part and palette problems; final looks are checked in game.

use voxel_model::{Mat, VoxelModel};

/// One orthographic view. `dir` points from the camera into the scene; the
/// visible faces are the ones whose normal opposes `dir`.
struct View {
    dir: [f32; 3],
    up_hint: [f32; 3],
}

/// Sheet order: front, back, west / east, top, iso.
///
/// Structures face +Z (north): the door goes on the +Z side, and the
/// "front" view shows it.
fn views() -> [View; 6] {
    [
        View {
            dir: [0.0, 0.0, -1.0],
            up_hint: [0.0, 1.0, 0.0],
        },
        View {
            dir: [0.0, 0.0, 1.0],
            up_hint: [0.0, 1.0, 0.0],
        },
        View {
            dir: [1.0, 0.0, 0.0],
            up_hint: [0.0, 1.0, 0.0],
        },
        View {
            dir: [-1.0, 0.0, 0.0],
            up_hint: [0.0, 1.0, 0.0],
        },
        View {
            dir: [0.0, -1.0, 0.0],
            up_hint: [0.0, 0.0, 1.0],
        },
        View {
            dir: normalize([-1.0, -0.72, -1.0]),
            up_hint: [0.0, 1.0, 0.0],
        },
    ]
}

const MARGIN: f32 = 14.0;
const BG: [u8; 3] = [232, 232, 236];
const GRID: [u8; 3] = [64, 64, 70];

/// Renders `model` as a 3×2 contact sheet (front, back, west / east, top,
/// iso), `cell` pixels per view. Returns RGBA bytes, row-major.
pub fn contact_sheet(model: &VoxelModel, cell: u32) -> Vec<u8> {
    let voxels = collect_voxels(model);
    let views = views();
    let (sheet_w, sheet_h) = (cell * 3, cell * 2);
    let mut sheet = vec![0u8; (sheet_w * sheet_h * 4) as usize];
    for (i, view) in views.iter().enumerate() {
        let (col, row) = ((i % 3) as u32, (i / 3) as u32);
        let img = render_view(model, &voxels, view, cell);
        blit(&mut sheet, sheet_w, col * cell, row * cell, cell, &img);
    }
    // Grid lines between cells.
    for x in 0..sheet_w {
        for y in [cell - 1, cell] {
            set_px(&mut sheet, sheet_w, x, y, GRID);
        }
    }
    for y in 0..sheet_h {
        for x in [cell - 1, cell] {
            set_px(&mut sheet, sheet_w, x, y, GRID);
        }
    }
    sheet
}

/// One view as RGBA bytes, `size` × `size`.
fn render_view(
    model: &VoxelModel,
    voxels: &[(i32, i32, i32, Mat)],
    view: &View,
    size: u32,
) -> Vec<u8> {
    let size = size as usize;
    let dir = normalize(view.dir);
    let right = normalize(cross(view.up_hint, dir));
    let up = cross(dir, right);
    // Light: above and slightly behind the camera, from the left.
    let light = normalize([
        0.72 * up[0] - 0.42 * right[0] - 0.55 * dir[0],
        0.72 * up[1] - 0.42 * right[1] - 0.55 * dir[1],
        0.72 * up[2] - 0.42 * right[2] - 0.55 * dir[2],
    ]);

    // Project the model's bounds box to fit the cell.
    let (min, max) = model.frame_bounds().unwrap_or(([0, 0, 0], [1, 1, 1]));
    let (mut s_min, mut s_max) = (f32::MAX, f32::MIN);
    let (mut t_min, mut t_max) = (f32::MAX, f32::MIN);
    for x in [min[0], max[0]] {
        for y in [min[1], max[1]] {
            for z in [min[2], max[2]] {
                let p = [x as f32, y as f32, z as f32];
                let s = dot(p, right);
                let t = dot(p, up);
                s_min = s_min.min(s);
                s_max = s_max.max(s);
                t_min = t_min.min(t);
                t_max = t_max.max(t);
            }
        }
    }
    let span_s = (s_max - s_min).max(1e-3);
    let span_t = (t_max - t_min).max(1e-3);
    let scale = ((size as f32 - 2.0 * MARGIN) / span_s).min((size as f32 - 2.0 * MARGIN) / span_t);
    let off_x = MARGIN + ((size as f32 - 2.0 * MARGIN) - span_s * scale) * 0.5 - s_min * scale;
    let off_y = MARGIN + ((size as f32 - 2.0 * MARGIN) - span_t * scale) * 0.5 - t_min * scale;

    let project = |p: [f32; 3]| -> ([f32; 2], f32) {
        (
            [
                off_x + dot(p, right) * scale,
                size as f32 - 1.0 - (off_y + dot(p, up) * scale),
            ],
            dot(p, dir),
        )
    };

    let mut img = vec![0u8; size * size * 4];
    for px in img.chunks_exact_mut(4) {
        px.copy_from_slice(&[BG[0], BG[1], BG[2], 255]);
    }
    let mut zbuf = vec![f32::MAX; size * size];

    // Six face directions with their outward normals.
    const FACES: [([i32; 3], [f32; 3]); 6] = [
        ([1, 0, 0], [1.0, 0.0, 0.0]),
        ([-1, 0, 0], [-1.0, 0.0, 0.0]),
        ([0, 1, 0], [0.0, 1.0, 0.0]),
        ([0, -1, 0], [0.0, -1.0, 0.0]),
        ([0, 0, 1], [0.0, 0.0, 1.0]),
        ([0, 0, -1], [0.0, 0.0, -1.0]),
    ];

    for &(x, y, z, mat) in voxels {
        let color = model.material_of(mat).color;
        for (offset, normal) in FACES {
            // Skip faces buried inside the model.
            if model.at(x + offset[0], y + offset[1], z + offset[2]) != 0 {
                continue;
            }
            // Backface cull: visible when the normal opposes the view dir.
            if dot(normal, dir) >= 0.0 {
                continue;
            }
            // The face's four corners, wound consistently.
            let corners = face_corners(x, y, z, offset);
            let projected: Vec<([f32; 2], f32)> = corners.iter().map(|c| project(*c)).collect();
            let shade = 0.52 + 0.48 * dot(normal, light).max(0.0);
            for tri in [[0usize, 1, 2], [0, 2, 3]] {
                raster_triangle(
                    &mut img,
                    &mut zbuf,
                    size,
                    &projected[tri[0]],
                    &projected[tri[1]],
                    &projected[tri[2]],
                    [
                        (color[0] as f32 * shade) as u8,
                        (color[1] as f32 * shade) as u8,
                        (color[2] as f32 * shade) as u8,
                    ],
                );
            }
        }
    }
    img
}

/// The four corners of the face of cell `(x, y, z)` pushed out by `offset`.
fn face_corners(x: i32, y: i32, z: i32, offset: [i32; 3]) -> [[f32; 3]; 4] {
    // Face plane coordinate along the offset axis.
    let axis = if offset[0] != 0 {
        0
    } else if offset[1] != 0 {
        1
    } else {
        2
    };
    let plane = if offset[axis] > 0 {
        [x, y, z][axis] + 1
    } else {
        [x, y, z][axis]
    };
    let a = (axis + 1) % 3;
    let b = (axis + 2) % 3;
    let mut base = [0.0f32; 3];
    base[axis] = plane as f32;
    let corner = |ua: f32, ub: f32| {
        let mut p = base;
        p[a] = ua;
        p[b] = ub;
        p
    };
    let lo_a = [x, y, z][a] as f32;
    let hi_a = lo_a + 1.0;
    let lo_b = [x, y, z][b] as f32;
    let hi_b = lo_b + 1.0;
    [
        corner(lo_a, lo_b),
        corner(hi_a, lo_b),
        corner(hi_a, hi_b),
        corner(lo_a, hi_b),
    ]
}

fn raster_triangle(
    img: &mut [u8],
    zbuf: &mut [f32],
    size: usize,
    a: &([f32; 2], f32),
    b: &([f32; 2], f32),
    c: &([f32; 2], f32),
    color: [u8; 3],
) {
    let area = edge(a.0, b.0, c.0);
    if area.abs() < 1e-9 {
        return;
    }
    let min_x = a.0[0].min(b.0[0]).min(c.0[0]).floor().max(0.0) as usize;
    let max_x = a.0[0].max(b.0[0]).max(c.0[0]).ceil().min(size as f32 - 1.0) as usize;
    let min_y = a.0[1].min(b.0[1]).min(c.0[1]).floor().max(0.0) as usize;
    let max_y = a.0[1].max(b.0[1]).max(c.0[1]).ceil().min(size as f32 - 1.0) as usize;
    for py in min_y..=max_y {
        for px in min_x..=max_x {
            let p = [px as f32 + 0.5, py as f32 + 0.5];
            // Barycentric weights: dividing by `area` normalises the sign,
            // so interior points give all-positive weights for either
            // winding — do not branch on the sign of `area` here.
            let w0 = edge(b.0, c.0, p) / area;
            let w1 = edge(c.0, a.0, p) / area;
            let w2 = edge(a.0, b.0, p) / area;
            let inside = w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0;
            if !inside {
                continue;
            }
            let depth = w0 * a.1 + w1 * b.1 + w2 * c.1;
            let i = py * size + px;
            if depth >= zbuf[i] {
                continue;
            }
            zbuf[i] = depth;
            let o = i * 4;
            img[o] = color[0];
            img[o + 1] = color[1];
            img[o + 2] = color[2];
            img[o + 3] = 255;
        }
    }
}

fn edge(a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> f32 {
    (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])
}

fn collect_voxels(model: &VoxelModel) -> Vec<(i32, i32, i32, Mat)> {
    let Some((min, max)) = model.frame_bounds() else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(model.filled_count());
    for z in min[2]..max[2] {
        for y in min[1]..max[1] {
            for x in min[0]..max[0] {
                let mat = model.at(x, y, z);
                if mat != 0 {
                    out.push((x, y, z, mat));
                }
            }
        }
    }
    out
}

fn blit(sheet: &mut [u8], sheet_w: u32, ox: u32, oy: u32, size: u32, img: &[u8]) {
    for row in 0..size {
        let src = (row * size * 4) as usize..((row + 1) * size * 4) as usize;
        let dst = (((oy + row) * sheet_w + ox) * 4) as usize
            ..(((oy + row) * sheet_w + ox + size) * 4) as usize;
        sheet[dst].copy_from_slice(&img[src]);
    }
}

fn set_px(sheet: &mut [u8], sheet_w: u32, x: u32, y: u32, color: [u8; 3]) {
    let o = ((y * sheet_w + x) * 4) as usize;
    sheet[o] = color[0];
    sheet[o + 1] = color[1];
    sheet[o + 2] = color[2];
    sheet[o + 3] = 255;
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let len = dot(v, v).sqrt();
    if len < 1e-9 {
        [0.0, 0.0, 0.0]
    } else {
        [v[0] / len, v[1] / len, v[2] / len]
    }
}

/// Writes RGBA bytes as an 8-bit PNG.
pub fn write_png(
    path: &std::path::Path,
    rgba: &[u8],
    width: u32,
    height: u32,
) -> std::io::Result<()> {
    use std::io::BufWriter;
    let file = std::fs::File::create(path)?;
    let mut writer = BufWriter::new(file);
    let mut encoder = png::Encoder::new(&mut writer, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(rgba)?;
    writer.finish()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks::Block;

    #[test]
    fn every_view_paints_something() {
        let m = crate::build("outhouse");
        let voxels = collect_voxels(&m);
        for (i, v) in views().iter().enumerate() {
            let img = render_view(&m, &voxels, v, 64);
            let nonbg = img
                .chunks_exact(4)
                .filter(|p| p[0] != BG[0] || p[1] != BG[1] || p[2] != BG[2])
                .count();
            assert!(nonbg > 0, "view {i} {:?} rendered nothing", v.dir);
        }
    }

    #[test]
    fn renders_a_single_cube() {
        let mut model = VoxelModel::framed([0, 0, 0], [1, 1, 1], [0.0; 3]);
        crate::standard_palette(&mut model);
        model.set(0, 0, 0, Block::WoodLog.mat());
        let sheet = contact_sheet(&model, 64);
        assert_eq!(sheet.len(), (64 * 3 * 64 * 2 * 4) as usize);
        // The cube must paint something other than background.
        assert!(
            sheet
                .chunks_exact(4)
                .any(|px| px[0] != BG[0] || px[1] != BG[1] || px[2] != BG[2])
        );
    }
}
