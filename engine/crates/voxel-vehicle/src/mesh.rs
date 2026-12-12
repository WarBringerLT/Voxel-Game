//! Voxel model → triangle mesh.
//!
//! Faces between a filled cell and an empty (or see-through) neighbour are
//! emitted; coplanar runs of identical faces (same material, same corner
//! occlusion) along one axis are merged, which cuts the vertex count of a
//! tractor by roughly 3×. Each vertex carries classic voxel ambient
//! occlusion so creases and wheel arches read without shadow maps.

use crate::model::{Mat, Surface, VoxelModel};

/// One mesh vertex (model space, cubes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct MeshVertex {
    pub pos: [f32; 3],
    /// Face normal index 0..6 (+X −X +Y −Y +Z −Z) as float.
    pub normal: f32,
    /// Linear RGB + ambient occlusion (0..1).
    pub color_ao: [f32; 4],
    /// x: 0 opaque, 1 glass, 2 lamp; y: gloss.
    pub material: [f32; 2],
}

/// Mesh with opaque and glass triangles in separate index ranges.
#[derive(Debug, Clone, Default)]
pub struct VoxelMesh {
    pub vertices: Vec<MeshVertex>,
    pub indices: Vec<u32>,
    /// `indices[..opaque_indices]` are opaque (and lamps); the rest glass.
    pub opaque_indices: u32,
}

/// Unit normals for the six face directions.
pub const FACE_NORMALS: [[i32; 3]; 6] = [
    [1, 0, 0],
    [-1, 0, 0],
    [0, 1, 0],
    [0, -1, 0],
    [0, 0, 1],
    [0, 0, -1],
];

fn srgb_to_linear(c: u8) -> f32 {
    let c = c as f32 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Face basis: `u`, `v` tangent axes and the normal axis for each face.
fn face_axes(face: usize) -> (usize, usize, usize) {
    match face {
        0 | 1 => (2, 1, 0), // ±X: u = z, v = y
        2 | 3 => (0, 2, 1), // ±Y: u = x, v = z
        _ => (0, 1, 2),     // ±Z: u = x, v = y
    }
}

pub fn build_mesh(model: &VoxelModel) -> VoxelMesh {
    let mut opaque = MeshBuilder::default();
    let mut glass = MeshBuilder::default();
    let [w, h, d] = model.size;
    let size = [w, h, d];
    let solid_for_ao = |x: i32, y: i32, z: i32| -> bool {
        let m = model.get(x, y, z);
        m != 0 && model.material_of(m).surface != Surface::Glass
    };

    for (face, &n) in FACE_NORMALS.iter().enumerate() {
        let (ua, va, na) = face_axes(face);
        // Sweep slices along the normal axis, rows along v, runs along u.
        for s in 0..size[na] {
            for vv in 0..size[va] {
                let mut uu = 0;
                while uu < size[ua] {
                    let key = face_key(model, face, n, ua, va, na, s, vv, uu, &solid_for_ao);
                    let Some(key) = key else {
                        uu += 1;
                        continue;
                    };
                    // Extend the run while the next cell has the same key.
                    let mut len = 1;
                    while uu + len < size[ua]
                        && face_key(model, face, n, ua, va, na, s, vv, uu + len, &solid_for_ao)
                            == Some(key)
                    {
                        len += 1;
                    }
                    let (m, ao) = key;
                    let material = model.material_of(m);
                    let target = if material.surface == Surface::Glass {
                        &mut glass
                    } else {
                        &mut opaque
                    };
                    target.quad(face, ua, va, na, s, vv, uu, len, m, ao, model);
                    uu += len;
                }
            }
        }
    }

    let mut mesh = VoxelMesh {
        opaque_indices: opaque.indices.len() as u32,
        ..VoxelMesh::default()
    };
    let base = opaque.vertices.len() as u32;
    mesh.vertices = opaque.vertices;
    mesh.indices = opaque.indices;
    mesh.vertices.extend(glass.vertices);
    mesh.indices
        .extend(glass.indices.into_iter().map(|i| i + base));
    mesh
}

/// `(material, packed corner AO)` of the face of cell `(u, v)` in slice `s`,
/// or `None` when that face is hidden.
#[allow(clippy::too_many_arguments)]
fn face_key(
    model: &VoxelModel,
    face: usize,
    n: [i32; 3],
    ua: usize,
    va: usize,
    na: usize,
    s: i32,
    v: i32,
    u: i32,
    solid_for_ao: &impl Fn(i32, i32, i32) -> bool,
) -> Option<(Mat, u8)> {
    let mut c = [0i32; 3];
    c[ua] = u;
    c[va] = v;
    c[na] = s;
    let m = model.get(c[0], c[1], c[2]);
    if m == 0 {
        return None;
    }
    let me = model.material_of(m).surface;
    let nb = model.get(c[0] + n[0], c[1] + n[1], c[2] + n[2]);
    if nb != 0 {
        let other = model.material_of(nb).surface;
        let hidden = match (me, other) {
            (Surface::Glass, _) => true,
            (_, Surface::Glass) => false,
            _ => true,
        };
        if hidden {
            return None;
        }
    }
    // Corner AO in the layer in front of the face.
    let front = [c[0] + n[0], c[1] + n[1], c[2] + n[2]];
    let occ = |du: i32, dv: i32| {
        let mut p = front;
        p[ua] += du;
        p[va] += dv;
        solid_for_ao(p[0], p[1], p[2])
    };
    let corner = |du: i32, dv: i32| -> u8 {
        let (s1, s2, cc) = (occ(du, 0), occ(0, dv), occ(du, dv));
        if s1 && s2 {
            0
        } else {
            3 - (s1 as u8 + s2 as u8 + cc as u8)
        }
    };
    let _ = face;
    let ao = corner(-1, -1) | (corner(1, -1) << 2) | (corner(1, 1) << 4) | (corner(-1, 1) << 6);
    Some((m, ao))
}

#[derive(Default)]
struct MeshBuilder {
    vertices: Vec<MeshVertex>,
    indices: Vec<u32>,
}

impl MeshBuilder {
    #[allow(clippy::too_many_arguments)]
    fn quad(
        &mut self,
        face: usize,
        ua: usize,
        va: usize,
        na: usize,
        s: i32,
        v: i32,
        u: i32,
        len: i32,
        m: Mat,
        ao: u8,
        model: &VoxelModel,
    ) {
        let n = FACE_NORMALS[face];
        let material = model.material_of(m);
        let lin = material.color.map(srgb_to_linear);
        let kind = match material.surface {
            Surface::Opaque => 0.0,
            Surface::Glass => 1.0,
            Surface::Lamp => 2.0,
        };
        let plane = if n[na] > 0 { s + 1 } else { s } as f32;
        // Corners in (u, v) order: (0,0) (1,0) (1,1) (0,1); AO bits match.
        let corners = [(0.0, 0.0), (len as f32, 0.0), (len as f32, 1.0), (0.0, 1.0)];
        let base = self.vertices.len() as u32;
        let ao_of = |k: usize| -> f32 {
            let level = (ao >> (k * 2)) & 3;
            [0.45, 0.66, 0.84, 1.0][level as usize]
        };
        for (k, (cu, cv)) in corners.iter().enumerate() {
            let mut p = [0.0f32; 3];
            p[ua] = u as f32 + cu;
            p[va] = v as f32 + cv;
            p[na] = plane;
            let p = [
                p[0] - model.pivot[0],
                p[1] - model.pivot[1],
                p[2] - model.pivot[2],
            ];
            self.vertices.push(MeshVertex {
                pos: p,
                normal: face as f32,
                color_ao: [lin[0], lin[1], lin[2], ao_of(k)],
                material: [kind, material.gloss],
            });
        }
        // Wind counter-clockwise when seen from outside; flip the diagonal
        // toward the brighter pair so AO interpolates without streaks.
        let (a0, a1, a2, a3) = (ao_of(0), ao_of(1), ao_of(2), ao_of(3));
        let flip = a0 + a2 < a1 + a3;
        let tri: [u32; 6] = if flip {
            [0, 1, 3, 1, 2, 3]
        } else {
            [0, 1, 2, 0, 2, 3]
        };
        // Faces whose (u, v, n) basis is left-handed need the reverse order.
        let u_axis = {
            let mut e = [0i32; 3];
            e[ua] = 1;
            e
        };
        let v_axis = {
            let mut e = [0i32; 3];
            e[va] = 1;
            e
        };
        let cross = [
            u_axis[1] * v_axis[2] - u_axis[2] * v_axis[1],
            u_axis[2] * v_axis[0] - u_axis[0] * v_axis[2],
            u_axis[0] * v_axis[1] - u_axis[1] * v_axis[0],
        ];
        let same = cross[0] * n[0] + cross[1] * n[1] + cross[2] * n[2] > 0;
        for i in 0..2 {
            let t = &tri[i * 3..i * 3 + 3];
            if same {
                self.indices.extend([base + t[0], base + t[1], base + t[2]]);
            } else {
                self.indices.extend([base + t[0], base + t[2], base + t[1]]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Material;

    #[test]
    fn single_cube_has_six_quads() {
        let mut m = VoxelModel::new([3, 3, 3], [0.0; 3]);
        let red = m.material(Material::opaque([200, 0, 0]));
        m.set(1, 1, 1, red);
        let mesh = build_mesh(&m);
        assert_eq!(mesh.vertices.len(), 24);
        assert_eq!(mesh.indices.len(), 36);
        assert_eq!(mesh.opaque_indices, 36);
    }

    #[test]
    fn runs_merge_and_hidden_faces_drop() {
        let mut m = VoxelModel::new([8, 1, 1], [0.0; 3]);
        let red = m.material(Material::opaque([200, 0, 0]));
        m.fill([0, 0, 0], [8, 1, 1], red);
        let mesh = build_mesh(&m);
        // ±Y and ±Z faces merge into one quad each; two end caps.
        assert_eq!(mesh.vertices.len(), 6 * 4);
    }

    #[test]
    fn glass_shows_faces_behind_and_sits_last() {
        let mut m = VoxelModel::new([2, 1, 1], [0.0; 3]);
        let red = m.material(Material::opaque([200, 0, 0]));
        let glass = m.material(Material::glass([150, 200, 220]));
        m.set(0, 0, 0, red);
        m.set(1, 0, 0, glass);
        let mesh = build_mesh(&m);
        // Red cube: 6 faces (its +X face shows through the glass); glass: 5.
        assert_eq!(mesh.vertices.len(), 11 * 4);
        assert_eq!(mesh.opaque_indices, 36);
        // Triangles face outward: +Y face of the red cube has CCW winding
        // seen from above (normal · (b-a)×(c-a) > 0 with y up).
        let v = &mesh.vertices;
        for tri in mesh.indices.chunks(3) {
            let (a, b, c) = (v[tri[0] as usize], v[tri[1] as usize], v[tri[2] as usize]);
            let e1 = [
                b.pos[0] - a.pos[0],
                b.pos[1] - a.pos[1],
                b.pos[2] - a.pos[2],
            ];
            let e2 = [
                c.pos[0] - a.pos[0],
                c.pos[1] - a.pos[1],
                c.pos[2] - a.pos[2],
            ];
            let cr = [
                e1[1] * e2[2] - e1[2] * e2[1],
                e1[2] * e2[0] - e1[0] * e2[2],
                e1[0] * e2[1] - e1[1] * e2[0],
            ];
            let n = FACE_NORMALS[a.normal as usize];
            let dot = cr[0] * n[0] as f32 + cr[1] * n[1] as f32 + cr[2] * n[2] as f32;
            assert!(dot > 0.0, "triangle winds against its normal");
        }
    }
}
