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
#[derive(Debug)]
pub struct VoxelModel {
    pub size: [i32; 3],
    cells: Vec<Mat>,
    /// `palette[0]` is unused (empty).
    pub palette: Vec<Material>,
    /// Model cell that sits at the vehicle reference point.
    pub pivot: [f32; 3],
    /// Authoring frame offset: `set(x, y, z)` writes cell `(x, y, z) − origin`.
    /// Parts are authored in their vehicle's frame and stored in a tight grid.
    origin: [i32; 3],
    /// Filled-cell bounds. Collision boxes ask for this every sim tick, and
    /// scanning every cell of every implement part was about 25 ms.
    bounds: std::sync::Mutex<CachedBounds>,
}

/// `None` until the first scan. The inner option is `None` for an empty model.
type CachedBounds = Option<Option<([i32; 3], [i32; 3])>>;

impl Clone for VoxelModel {
    fn clone(&self) -> Self {
        let bounds = *self
            .bounds
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Self {
            size: self.size,
            cells: self.cells.clone(),
            palette: self.palette.clone(),
            pivot: self.pivot,
            origin: self.origin,
            bounds: std::sync::Mutex::new(bounds),
        }
    }
}

impl VoxelModel {
    pub fn new(size: [i32; 3], pivot: [f32; 3]) -> Self {
        let n = (size[0] * size[1] * size[2]) as usize;
        Self {
            size,
            cells: vec![0; n],
            palette: vec![Material::opaque([255, 0, 255])],
            pivot,
            origin: [0; 3],
            bounds: std::sync::Mutex::new(None),
        }
    }

    /// A part authored in a vehicle frame: cells `min..max` (half-open) of
    /// that frame, mesh vertices relative to `hinge` (frame coordinates).
    pub fn framed(min: [i32; 3], max: [i32; 3], hinge: [f32; 3]) -> Self {
        let size = [max[0] - min[0], max[1] - min[1], max[2] - min[2]];
        let mut m = Self::new(
            size,
            [
                hinge[0] - min[0] as f32,
                hinge[1] - min[1] as f32,
                hinge[2] - min[2] as f32,
            ],
        );
        m.origin = min;
        m
    }

    /// Tight bounds of the filled cells in the authoring frame: `(min,
    /// max)` with `max` exclusive. `None` for an empty model.
    pub fn frame_bounds(&self) -> Option<([i32; 3], [i32; 3])> {
        let mut slot = self
            .bounds
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(cached) = *slot {
            return cached;
        }
        let computed = self.scan_frame_bounds();
        *slot = Some(computed);
        computed
    }

    fn scan_frame_bounds(&self) -> Option<([i32; 3], [i32; 3])> {
        let mut lo = [i32::MAX; 3];
        let mut hi = [i32::MIN; 3];
        for z in 0..self.size[2] {
            for y in 0..self.size[1] {
                for x in 0..self.size[0] {
                    if self.get(x, y, z) != 0 {
                        for (a, v) in [x, y, z].into_iter().enumerate() {
                            lo[a] = lo[a].min(v);
                            hi[a] = hi[a].max(v + 1);
                        }
                    }
                }
            }
        }
        (lo[0] <= hi[0]).then(|| {
            (
                [
                    lo[0] + self.origin[0],
                    lo[1] + self.origin[1],
                    lo[2] + self.origin[2],
                ],
                [
                    hi[0] + self.origin[0],
                    hi[1] + self.origin[1],
                    hi[2] + self.origin[2],
                ],
            )
        })
    }

    /// Copies the palette of `other` (parts of one vehicle share colours).
    pub fn with_palette(mut self, other: &VoxelModel) -> Self {
        self.palette = other.palette.clone();
        self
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

    /// Grid cell (grid coordinates, not the authoring frame).
    pub fn get(&self, x: i32, y: i32, z: i32) -> Mat {
        self.index(x, y, z).map_or(0, |i| self.cells[i])
    }

    /// Cell at authoring-frame coordinates.
    pub fn at(&self, x: i32, y: i32, z: i32) -> Mat {
        let o = self.origin;
        self.get(x - o[0], y - o[1], z - o[2])
    }

    /// Writes one cell at authoring-frame coordinates (outside the grid is
    /// ignored).
    pub fn set(&mut self, x: i32, y: i32, z: i32, m: Mat) {
        let o = self.origin;
        if let Some(i) = self.index(x - o[0], y - o[1], z - o[2]) {
            self.cells[i] = m;
            *self
                .bounds
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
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
                        let i = self.index(w - 1 - x, y, z).expect("in grid");
                        self.cells[i] = m;
                        *self
                            .bounds
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
                    }
                }
            }
        }
    }

    /// Mirrors frame cells with `x < 0` onto `x > 0` about the frame's
    /// `x = 0` plane (cell `x` ↔ `−1 − x`).
    pub fn mirror_frame_x(&mut self) {
        let o = self.origin;
        let [w, h, d] = self.size;
        for gz in 0..d {
            for gy in 0..h {
                for gx in 0..w {
                    let x = gx + o[0];
                    if x >= 0 {
                        continue;
                    }
                    let m = self.get(gx, gy, gz);
                    if m != 0 {
                        self.set(-1 - x, gy + o[1], gz + o[2], m);
                    }
                }
            }
        }
    }

    /// Cylinder along Z.
    pub fn cylinder_z(&mut self, z0: i32, z1: i32, cx: f32, cy: f32, r: f32, m: Mat) {
        let (x0, x1) = ((cx - r).floor() as i32, (cx + r).ceil() as i32 + 1);
        let (y0, y1) = ((cy - r).floor() as i32, (cy + r).ceil() as i32 + 1);
        self.fill_where([x0, y0, z0], [x1, y1, z1], m, |x, y, _| {
            (x - cx).powi(2) + (y - cy).powi(2) <= r * r
        });
    }

    /// Box with inclusive corners (handier for authoring than half-open).
    pub fn block(&mut self, a: [i32; 3], b: [i32; 3], m: Mat) {
        let lo = [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])];
        let hi = [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])];
        self.fill(
            lo,
            [hi[0] - lo[0] + 1, hi[1] - lo[1] + 1, hi[2] - lo[2] + 1],
            m,
        );
    }

    pub fn filled_count(&self) -> usize {
        self.cells.iter().filter(|&&c| c != 0).count()
    }

    pub fn material_of(&self, m: Mat) -> &Material {
        &self.palette[m as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_bounds_cache_follows_edits() {
        let mut model = VoxelModel::framed([0, 0, 0], [4, 2, 3], [0.0; 3]);
        assert_eq!(model.frame_bounds(), None);
        model.set(1, 0, 2, 1);
        assert_eq!(model.frame_bounds(), Some(([1, 0, 2], [2, 1, 3])));
        assert_eq!(model.frame_bounds(), Some(([1, 0, 2], [2, 1, 3])));
        model.set(3, 1, 0, 1);
        assert_eq!(model.frame_bounds(), Some(([1, 0, 0], [4, 2, 3])));
    }
}
