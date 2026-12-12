//! Dense voxel model with its own material palette.
//!
//! Model space: `x` right, `y` up, `z` forward (the nose). One cell is one
//! world cube (1 inch). [`VoxelModel::pivot`] is the model point that sits
//! at the vehicle's reference position (rear-axle centre on the ground).

/// How a material renders.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Surface {
    Opaque,
    /// See-through (cab glass), drawn blended after opaque geometry.
    Glass,
    /// Lamp: adds its colour on top of lighting.
    Lamp,
}

/// One palette entry. Colours are sRGB bytes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Material {
    pub color: [u8; 3],
    pub surface: Surface,
    /// Glossiness 0..1 (paint and chrome get a small sun highlight).
    pub gloss: f32,
}

impl Material {
    pub const fn opaque(color: [u8; 3]) -> Self {
        Self {
            color,
            surface: Surface::Opaque,
            gloss: 0.0,
        }
    }

    pub const fn paint(color: [u8; 3], gloss: f32) -> Self {
        Self {
            color,
            surface: Surface::Opaque,
            gloss,
        }
    }

    pub const fn glass(color: [u8; 3]) -> Self {
        Self {
            color,
            surface: Surface::Glass,
            gloss: 0.8,
        }
    }

    pub const fn lamp(color: [u8; 3]) -> Self {
        Self {
            color,
            surface: Surface::Lamp,
            gloss: 0.0,
        }
    }
}

/// Palette index (0 = empty).
pub type Mat = u8;

/// Dense grid of palette indices.
#[derive(Debug, Clone)]
pub struct VoxelModel {
    pub size: [i32; 3],
    cells: Vec<Mat>,
    /// `palette[0]` is unused (empty).
    pub palette: Vec<Material>,
    /// Model cell that sits at the vehicle reference point.
    pub pivot: [f32; 3],
}

impl VoxelModel {
    pub fn new(size: [i32; 3], pivot: [f32; 3]) -> Self {
        let n = (size[0] * size[1] * size[2]) as usize;
        Self {
            size,
            cells: vec![0; n],
            palette: vec![Material::opaque([255, 0, 255])],
            pivot,
        }
    }

    /// Adds a material and returns its index.
    pub fn material(&mut self, m: Material) -> Mat {
        assert!(self.palette.len() < 255, "palette full");
        self.palette.push(m);
        (self.palette.len() - 1) as Mat
    }

    fn index(&self, x: i32, y: i32, z: i32) -> Option<usize> {
        let [w, h, d] = self.size;
        ((0..w).contains(&x) && (0..h).contains(&y) && (0..d).contains(&z))
            .then(|| ((z * h + y) * w + x) as usize)
    }

    pub fn get(&self, x: i32, y: i32, z: i32) -> Mat {
        self.index(x, y, z).map_or(0, |i| self.cells[i])
    }

    /// Writes one cell (outside the grid is ignored).
    pub fn set(&mut self, x: i32, y: i32, z: i32, m: Mat) {
        if let Some(i) = self.index(x, y, z) {
            self.cells[i] = m;
        }
    }

    /// Fills `min..min+size` (half-open).
    pub fn fill(&mut self, min: [i32; 3], size: [i32; 3], m: Mat) {
        for z in min[2]..min[2] + size[2] {
            for y in min[1]..min[1] + size[1] {
                for x in min[0]..min[0] + size[0] {
                    self.set(x, y, z, m);
                }
            }
        }
    }

    /// Fills cells whose centre satisfies `inside(x, y, z)` within a box.
    pub fn fill_where(
        &mut self,
        min: [i32; 3],
        max: [i32; 3],
        m: Mat,
        inside: impl Fn(f32, f32, f32) -> bool,
    ) {
        for z in min[2]..max[2] {
            for y in min[1]..max[1] {
                for x in min[0]..max[0] {
                    if inside(x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5) {
                        self.set(x, y, z, m);
                    }
                }
            }
        }
    }

    /// Cylinder along X (wheels, axles): centre `(cy, cz)`, radius `r`,
    /// `x0..x1`.
    pub fn cylinder_x(&mut self, x0: i32, x1: i32, cy: f32, cz: f32, r: f32, m: Mat) {
        let (y0, y1) = ((cy - r).floor() as i32, (cy + r).ceil() as i32 + 1);
        let (z0, z1) = ((cz - r).floor() as i32, (cz + r).ceil() as i32 + 1);
        self.fill_where([x0, y0, z0], [x1, y1, z1], m, |_, y, z| {
            (y - cy).powi(2) + (z - cz).powi(2) <= r * r
        });
    }

    /// Cylinder along Y (pipes, stacks).
    pub fn cylinder_y(&mut self, y0: i32, y1: i32, cx: f32, cz: f32, r: f32, m: Mat) {
        let (x0, x1) = ((cx - r).floor() as i32, (cx + r).ceil() as i32 + 1);
        let (z0, z1) = ((cz - r).floor() as i32, (cz + r).ceil() as i32 + 1);
        self.fill_where([x0, y0, z0], [x1, y1, z1], m, |x, _, z| {
            (x - cx).powi(2) + (z - cz).powi(2) <= r * r
        });
    }

    /// Thick line between two points (links, rails).
    pub fn line(&mut self, a: [f32; 3], b: [f32; 3], r: f32, m: Mat) {
        let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-3);
        let steps = (len * 2.0).ceil() as i32;
        let ri = r.ceil() as i32;
        for s in 0..=steps {
            let t = s as f32 / steps as f32;
            let p = [a[0] + d[0] * t, a[1] + d[1] * t, a[2] + d[2] * t];
            for dz in -ri..=ri {
                for dy in -ri..=ri {
                    for dx in -ri..=ri {
                        if (dx * dx + dy * dy + dz * dz) as f32 <= r * r + 0.25 {
                            self.set(
                                (p[0] + dx as f32).floor() as i32,
                                (p[1] + dy as f32).floor() as i32,
                                (p[2] + dz as f32).floor() as i32,
                                m,
                            );
                        }
                    }
                }
            }
        }
    }

    /// Mirrors every cell with `x < size.x / 2` onto the other half
    /// (left/right symmetric bodies are authored once).
    pub fn mirror_x_left_to_right(&mut self) {
        let [w, h, d] = self.size;
        for z in 0..d {
            for y in 0..h {
                for x in 0..w / 2 {
                    let m = self.get(x, y, z);
                    if m != 0 {
                        self.set(w - 1 - x, y, z, m);
                    }
                }
            }
        }
    }

    pub fn filled_count(&self) -> usize {
        self.cells.iter().filter(|&&c| c != 0).count()
    }

    pub fn material_of(&self, m: Mat) -> &Material {
        &self.palette[m as usize]
    }
}
