//! The home farmstead: the north-west quadrant of the player's own property.
//!
//! Red barn with a brick base, cream farmhouse with a slate roof, woodshed,
//! storehouse on stone stilts, white workshop, kitchen garden, woodpiles,
//! fences and yard trees. Coordinates are absolute cubes (1 cube = 1 inch,
//! +X east, +Z north). Ground top is at `y0`.

use super::*;

/// Barn footprint `(x0, x1, z0, z1)`; big doors on the east gable.
pub(super) const BARN: (i32, i32, i32, i32) = (2320, 3040, -1640, -1060);
/// Barn gate opening along Z.
pub(super) const BARN_DOOR_Z: (i32, i32) = (-1490, -1210);
/// Farmhouse footprint; the porch faces south onto the yard.
pub(super) const HOUSE: (i32, i32, i32, i32) = (3180, 3760, -960, -700);
/// Porch step in front of the door (the game's sleep / wait spot).
pub(super) const PORCH: [i32; 2] = [3470, -1046];

/// Gravel parts of the yard `(x0, x1, z0, z1)`; the rest is lawn.
const GRAVEL: [(i32, i32, i32, i32); 4] = [
    (3040, 3980, -1800, -1100),
    (3420, 3520, -1100, -1036),
    (2320, 3070, -2072, -1830),
    (3840, 3980, -1100, -640),
];

/// Building footprints: nothing grows through their floors.
const FOOTPRINTS: [(i32, i32, i32, i32); 5] = [
    (BARN.0, BARN.1, BARN.2, BARN.3),
    (HOUSE.0, 3900, HOUSE.2, HOUSE.3),
    (2340, 2840, -1810, -1643),
    (2370, 2580, -950, -750),
    (3710, 3930, -2010, -1810),
];

pub(super) fn under_roof(x: i32, z: i32) -> bool {
    FOOTPRINTS
        .iter()
        .any(|&(x0, x1, z0, z1)| (x0..x1).contains(&x) && (z0..z1).contains(&z))
}

pub(super) fn on_gravel(x: i32, z: i32) -> bool {
    GRAVEL
        .iter()
        .any(|&(x0, x1, z0, z1)| (x0..x1).contains(&x) && (z0..z1).contains(&z))
}

/// Box from `min` to `max` (max exclusive).
fn bx(w: &mut BrickMap, min: [i32; 3], max: [i32; 3], id: u16) {
    fill(
        w,
        min,
        [max[0] - min[0], max[1] - min[1], max[2] - min[2]],
        id,
    );
}

/// One outer wall face: `u` runs along the wall, depth is measured outward
/// from the wall's outer cube layer (0 = that layer, negative = inward).
#[derive(Clone, Copy)]
struct Face {
    /// True: the wall is a constant-X plane and `u` is Z.
    x_wall: bool,
    at: i32,
    out: i32,
}

impl Face {
    fn west(x0: i32) -> Self {
        Self {
            x_wall: true,
            at: x0,
            out: -1,
        }
    }
    fn east(x1: i32) -> Self {
        Self {
            x_wall: true,
            at: x1 - 1,
            out: 1,
        }
    }
    fn south(z0: i32) -> Self {
        Self {
            x_wall: false,
            at: z0,
            out: -1,
        }
    }
    fn north(z1: i32) -> Self {
        Self {
            x_wall: false,
            at: z1 - 1,
            out: 1,
        }
    }

    /// Fills `u × y` over depths `d0..d1`.
    fn fill(self, w: &mut BrickMap, u: (i32, i32), y: (i32, i32), d: (i32, i32), id: u16) {
        let a = self.at + self.out * d.0;
        let b = self.at + self.out * (d.1 - 1);
        let (lo, hi) = (a.min(b), a.max(b) + 1);
        if self.x_wall {
            bx(w, [lo, y.0, u.0], [hi, y.1, u.1], id);
        } else {
            bx(w, [u.0, y.0, lo], [u.1, y.1, hi], id);
        }
    }
}

/// Recessed window with a proud frame, cross bars and a sill.
fn window(w: &mut BrickMap, p: &Palette, f: Face, u: i32, y: i32, wid: i32, h: i32) {
    f.fill(w, (u, u + wid), (y, y + h), (-1, 1), AIR);
    f.fill(w, (u, u + wid), (y, y + h), (-3, -1), p.pane);
    let t = 4;
    f.fill(w, (u - t, u + wid + t), (y + h, y + h + t), (1, 3), p.trim);
    f.fill(w, (u - t, u), (y, y + h), (1, 2), p.trim);
    f.fill(w, (u + wid, u + wid + t), (y, y + h), (1, 2), p.trim);
    f.fill(w, (u - t - 2, u + wid + t + 2), (y - t, y), (1, 5), p.trim);
    f.fill(
        w,
        (u + wid / 2 - 1, u + wid / 2 + 1),
        (y, y + h),
        (-1, 0),
        p.trim,
    );
    f.fill(
        w,
        (u, u + wid),
        (y + h * 3 / 5, y + h * 3 / 5 + 2),
        (-1, 0),
        p.trim,
    );
}

/// Pitched roof. The ridge runs along X when `ridge_x`, else along Z.
/// `span` is the wall extent across the ridge, `len` along it.
struct Roof {
    ridge_x: bool,
    len: (i32, i32),
    span: (i32, i32),
    eave: i32,
    rise: i32,
    over: i32,
    roof: u16,
    /// Gable-end wall block (under both ends).
    gable: u16,
    /// Barge boards along the gable edges.
    trim: u16,
    /// Raised seam every this many cubes along the ridge (0 = none).
    seam: i32,
}

impl Roof {
    fn put(&self, w: &mut BrickMap, u: (i32, i32), y: (i32, i32), v: (i32, i32), id: u16) {
        if self.ridge_x {
            bx(w, [u.0, y.0, v.0], [u.1, y.1, v.1], id);
        } else {
            bx(w, [v.0, y.0, u.0], [v.1, y.1, u.1], id);
        }
    }

    fn height_at(&self, v: i32) -> i32 {
        let mid2 = self.span.0 + self.span.1;
        let half = (self.span.1 - self.span.0) / 2 + self.over;
        let d = (2 * v + 1 - mid2).abs() / 2;
        self.eave + self.rise * (half - d).max(0) / half
    }

    fn build(&self, w: &mut BrickMap) {
        let (u0, u1) = (self.len.0 - self.over, self.len.1 + self.over);
        for v in self.span.0 - self.over..self.span.1 + self.over {
            let h = self.height_at(v);
            let row = (v, v + 1);
            self.put(w, (u0, u1), (h, h + 6), row, self.roof);
            self.put(w, (u0, u0 + 4), (h - 4, h + 8), row, self.trim);
            self.put(w, (u1 - 4, u1), (h - 4, h + 8), row, self.trim);
            if self.seam > 0 {
                for u in (u0 + self.seam..u1 - 8).step_by(self.seam as usize) {
                    self.put(w, (u, u + 2), (h + 6, h + 7), row, self.roof);
                }
            }
            if v >= self.span.0 && v < self.span.1 && h > self.eave {
                for u in [self.len.0, self.len.1 - 5] {
                    self.put(w, (u, u + 5), (self.eave, h), row, self.gable);
                }
            }
        }
        // Ridge cap.
        let mid = (self.span.0 + self.span.1) / 2;
        let top = self.height_at(mid);
        self.put(
            w,
            (u0, u1),
            (top + 5, top + 10),
            (mid - 5, mid + 5),
            self.trim,
        );
    }
}

/// Stacked split firewood: end grain in a brick-like pattern.
fn cordwood(w: &mut BrickMap, p: &Palette, min: [i32; 3], max: [i32; 3]) {
    const D: i32 = 9;
    let mut row = 0;
    let mut y = min[1];
    while y < max[1] {
        let mut x = min[0] + (row % 2) * 4;
        while x + D - 1 <= max[0] {
            let h = hash01(x, y, min[2], 301);
            let id = if h < 0.55 { p.board } else { p.log };
            bx(
                w,
                [x, y, min[2]],
                [x + D - 1, (y + D - 1).min(max[1]), max[2]],
                id,
            );
            x += D;
        }
        y += D;
        row += 1;
    }
}

fn barrel(w: &mut BrickMap, p: &Palette, x: i32, y: i32, z: i32) {
    bx(w, [x - 9, y, z - 12], [x + 9, y + 34, z + 12], p.plank);
    bx(w, [x - 12, y, z - 9], [x + 12, y + 34, z + 9], p.plank);
    for band in [6, 26] {
        bx(
            w,
            [x - 13, y + band, z - 9],
            [x + 13, y + band + 3, z + 9],
            p.metal,
        );
        bx(
            w,
            [x - 9, y + band, z - 13],
            [x + 9, y + band + 3, z + 13],
            p.metal,
        );
    }
}

fn bale(w: &mut BrickMap, p: &Palette, x: i32, y: i32, z: i32) {
    bx(w, [x, y, z], [x + 46, y + 26, z + 28], p.straw);
    for s in [12, 32] {
        bx(w, [x + s, y, z - 1], [x + s + 2, y + 27, z + 29], p.fence);
    }
}

/// Builds the barn; returns a red wall cube (test probe).
fn barn(w: &mut BrickMap, p: &Palette, y0: i32) -> VoxelPos {
    let (x0, x1, z0, z1) = BARN;
    let base = y0 + 85;
    let eave = y0 + 271;
    bx(w, [x0, y0, z0], [x1, y0 + 1, z1], p.concrete);
    shell(w, x0, x1, z0, z1, y0 + 1, base - y0 - 1, 6, p.brick);
    shell(w, x0, x1, z0, z1, base, eave - base, 6, p.red);
    // White band between brick and boards.
    for f in [Face::west(x0), Face::east(x1)] {
        f.fill(w, (z0, z1), (base - 2, base + 4), (1, 3), p.trim);
    }
    for f in [Face::south(z0), Face::north(z1)] {
        f.fill(w, (x0, x1), (base - 2, base + 4), (1, 3), p.trim);
    }
    // Board battens and corner boards.
    for x in (x0 + 14..x1 - 12).step_by(22) {
        for f in [Face::south(z0), Face::north(z1)] {
            f.fill(w, (x, x + 4), (base + 4, eave), (1, 2), p.red);
        }
    }
    for z in (z0 + 14..z1 - 12).step_by(22) {
        for f in [Face::west(x0), Face::east(x1)] {
            f.fill(w, (z, z + 4), (base + 4, eave), (1, 2), p.red);
        }
    }
    for (cx, cz) in [
        (x0 - 3, z0 - 3),
        (x0 - 3, z1 - 7),
        (x1 - 7, z0 - 3),
        (x1 - 7, z1 - 7),
    ] {
        bx(w, [cx, base, cz], [cx + 10, eave, cz + 10], p.trim);
    }
    Roof {
        ridge_x: true,
        len: (x0, x1),
        span: (z0, z1),
        eave,
        rise: 230,
        over: 26,
        roof: p.zinc,
        gable: p.red,
        trim: p.trim,
        seam: 40,
    }
    .build(w);

    // Small white windows in the brick base, taller ones in the boards.
    for x in [x0 + 90, x0 + 260, x0 + 430, x0 + 600] {
        for f in [Face::south(z0), Face::north(z1)] {
            window(w, p, f, x, y0 + 34, 40, 30);
            window(w, p, f, x, y0 + 140, 40, 56);
        }
    }
    for z in [z0 + 120, z0 + 270, z0 + 420] {
        window(w, p, Face::west(x0), z, y0 + 34, 40, 30);
        window(w, p, Face::west(x0), z, y0 + 150, 40, 56);
    }

    // East gable: gates, sliding leaves, loft windows and hoist beam.
    let east = Face::east(x1);
    let (d0, d1) = BARN_DOOR_Z;
    let top = y0 + 211;
    east.fill(w, (d0, d1), (y0 + 1, top), (-6, 4), AIR);
    east.fill(w, (d0 - 10, d0), (y0 + 1, top), (1, 3), p.trim);
    east.fill(w, (d1, d1 + 10), (y0 + 1, top), (1, 3), p.trim);
    east.fill(
        w,
        (d0 - 150, d1 + 150),
        (top + 2, top + 10),
        (1, 8),
        p.metal,
    );
    let leaf = (d1 - d0) / 2;
    for u in [d0 - leaf - 10, d1 + 10] {
        let (a, b, lo, hi) = (u, u + leaf, y0 + 3, top);
        east.fill(w, (a, b), (lo, hi), (3, 6), p.red);
        for (lo2, hi2) in [(lo, lo + 8), (hi - 8, hi), (y0 + 100, y0 + 108)] {
            east.fill(w, (a, b), (lo2, hi2), (6, 7), p.trim);
        }
        east.fill(w, (a, a + 8), (lo, hi), (6, 7), p.trim);
        east.fill(w, (b - 8, b), (lo, hi), (6, 7), p.trim);
        // Diagonal braces in both halves.
        for (lo2, hi2) in [(lo + 8, y0 + 100), (y0 + 108, hi - 8)] {
            for dy in 0..hi2 - lo2 {
                let du = dy * (leaf - 24) / (hi2 - lo2);
                east.fill(
                    w,
                    (a + 8 + du, a + 16 + du),
                    (lo2 + dy, lo2 + dy + 1),
                    (6, 7),
                    p.trim,
                );
                east.fill(
                    w,
                    (b - 16 - du, b - 8 - du),
                    (lo2 + dy, lo2 + dy + 1),
                    (6, 7),
                    p.trim,
                );
            }
        }
    }
    for z in [z0 + 40, z1 - 80] {
        window(w, p, east, z, y0 + 34, 40, 30);
    }
    let mid = (z0 + z1) / 2;
    window(w, p, east, mid - 56, y0 + 318, 50, 74);
    window(w, p, east, mid + 6, y0 + 318, 50, 74);
    window(w, p, Face::west(x0), mid - 30, y0 + 320, 60, 60);
    bx(
        w,
        [x1 - 4, y0 + 430, mid - 5],
        [x1 + 44, y0 + 442, mid + 5],
        p.plank,
    );
    bx(
        w,
        [x1 + 34, y0 + 380, mid - 1],
        [x1 + 36, y0 + 430, mid + 1],
        p.fence,
    );
    bx(
        w,
        [x1 + 31, y0 + 372, mid - 4],
        [x1 + 39, y0 + 382, mid + 4],
        p.metal,
    );

    // Ridge cupola.
    let cx = (x0 + x1) / 2;
    let ridge = eave + 230;
    bx(
        w,
        [cx - 40, ridge - 20, mid - 40],
        [cx + 40, ridge + 60, mid + 40],
        p.trim,
    );
    for y in (ridge + 16..ridge + 52).step_by(10) {
        bx(
            w,
            [cx - 41, y, mid - 28],
            [cx + 41, y + 4, mid + 28],
            p.pane,
        );
        bx(
            w,
            [cx - 28, y, mid - 41],
            [cx + 28, y + 4, mid + 41],
            p.pane,
        );
    }
    for s in 0..8 {
        let r = 54 - s * 7;
        bx(
            w,
            [cx - r, ridge + 60 + s * 6, mid - r],
            [cx + r, ridge + 66 + s * 6, mid + r],
            p.slate,
        );
    }
    bx(
        w,
        [cx - 2, ridge + 108, mid - 2],
        [cx + 2, ridge + 140, mid + 2],
        p.metal,
    );
    bx(
        w,
        [cx - 18, ridge + 128, mid - 1],
        [cx + 18, ridge + 134, mid + 1],
        p.metal,
    );

    // Inside: posts against the side walls, tie beams, hay loft, workbench.
    for x in [x0 + 180, x0 + 360, x0 + 540] {
        bx(w, [x, y0 + 1, z0 + 6], [x + 12, y0 + 240, z0 + 18], p.plank);
        bx(w, [x, y0 + 1, z1 - 18], [x + 12, y0 + 240, z1 - 6], p.plank);
        bx(
            w,
            [x, y0 + 240, z0 + 6],
            [x + 12, y0 + 254, z1 - 6],
            p.plank,
        );
    }
    bx(
        w,
        [x0 + 6, y0 + 232, z0 + 6],
        [x0 + 192, y0 + 240, z1 - 6],
        p.board,
    );
    for (i, z) in (z0 + 24..z1 - 80).step_by(64).enumerate() {
        bale(w, p, x0 + 20, y0 + 240, z);
        if i % 2 == 0 {
            bale(w, p, x0 + 74, y0 + 240, z + 10);
            bale(w, p, x0 + 40, y0 + 266, z + 4);
        }
    }
    for y in (y0 + 16..y0 + 232).step_by(14) {
        bx(
            w,
            [x0 + 192, y, z0 + 20],
            [x0 + 196, y + 3, z0 + 50],
            p.board,
        );
    }
    for z in [z0 + 20, z0 + 48] {
        bx(
            w,
            [x0 + 192, y0 + 1, z],
            [x0 + 196, y0 + 250, z + 3],
            p.board,
        );
    }
    bx(
        w,
        [x0 + 470, y0 + 34, z1 - 34],
        [x0 + 640, y0 + 39, z1 - 6],
        p.board,
    );
    for x in [x0 + 474, x0 + 630] {
        bx(w, [x, y0 + 1, z1 - 32], [x + 6, y0 + 34, z1 - 26], p.plank);
    }
    bx(
        w,
        [x0 + 470, y0 + 80, z1 - 16],
        [x0 + 640, y0 + 83, z1 - 6],
        p.board,
    );
    for x in (x0 + 482..x0 + 620).step_by(34) {
        bx(
            w,
            [x, y0 + 39, z1 - 24],
            [x + 16, y0 + 49, z1 - 12],
            p.metal,
        );
        bx(
            w,
            [x + 2, y0 + 83, z1 - 14],
            [x + 14, y0 + 97, z1 - 8],
            p.red,
        );
    }
    barrel(w, p, x0 + 40, y0 + 1, z0 + 40);
    barrel(w, p, x0 + 72, y0 + 1, z0 + 34);
    bale(w, p, x1 - 90, y0 + 1, z0 + 10);
    bale(w, p, x1 - 90, y0 + 27, z0 + 10);
    VoxelPos::new(x0 + 2, y0 + 120, z0 + 40)
}

/// Lean-to against the barn's south wall, full of firewood.
fn woodshed(w: &mut BrickMap, p: &Palette, y0: i32) {
    let (x0, x1) = (2340, 2840);
    let (z0, z1) = (BARN.2 - 170, BARN.2 - 3);
    for z in z0 - 14..z1 {
        let h = y0 + 120 + (z - z0).max(-14) * 70 / (z1 - z0);
        bx(w, [x0 - 12, h, z], [x1 + 12, h + 6, z + 1], p.zinc);
    }
    for x in [x0, x0 + 164, x0 + 328, x1 - 9] {
        bx(w, [x, y0 + 1, z0], [x + 9, y0 + 122, z0 + 9], p.plank);
    }
    for x in [x0 + 14, x0 + 178, x0 + 342] {
        cordwood(w, p, [x, y0 + 1, z1 - 70], [x + 140, y0 + 90, z1 - 4]);
    }
}

fn farmhouse(w: &mut BrickMap, p: &Palette, y0: i32) -> VoxelPos {
    let (x0, x1, z0, z1) = HOUSE;
    let eave = y0 + 231;
    bx(
        w,
        [x0 - 8, y0 - 6, z0 - 8],
        [x1 + 8, y0 + 15, z1 + 8],
        p.stone,
    );
    bx(
        w,
        [x0 + 5, y0 + 8, z0 + 5],
        [x1 - 5, y0 + 15, z1 - 5],
        p.board,
    );
    shell(w, x0, x1, z0, z1, y0 + 15, eave - y0 - 15, 5, p.house);
    let south = Face::south(z0);
    let north = Face::north(z1);
    let west = Face::west(x0);
    let east = Face::east(x1);
    for x in (x0 + 16..x1 - 12).step_by(18) {
        south.fill(w, (x, x + 3), (y0 + 15, eave), (1, 2), p.house);
        north.fill(w, (x, x + 3), (y0 + 15, eave), (1, 2), p.house);
    }
    for z in (z0 + 16..z1 - 12).step_by(18) {
        west.fill(w, (z, z + 3), (y0 + 15, eave), (1, 2), p.house);
        east.fill(w, (z, z + 3), (y0 + 15, eave), (1, 2), p.house);
    }
    for f in [south, north] {
        f.fill(w, (x0 - 2, x1 + 2), (y0 + 122, y0 + 128), (1, 4), p.trim);
        f.fill(w, (x0 - 2, x1 + 2), (eave - 8, eave), (1, 4), p.trim);
    }
    for f in [west, east] {
        f.fill(w, (z0 - 2, z1 + 2), (y0 + 122, y0 + 128), (1, 4), p.trim);
    }
    for (cx, cz) in [
        (x0 - 3, z0 - 3),
        (x0 - 3, z1 - 6),
        (x1 - 6, z0 - 3),
        (x1 - 6, z1 - 6),
    ] {
        bx(w, [cx, y0 + 15, cz], [cx + 9, eave, cz + 9], p.trim);
    }
    for x in [x0 + 28, x0 + 92, x1 - 130, x1 - 66] {
        window(w, p, south, x, y0 + 52, 38, 54);
        window(w, p, north, x, y0 + 52, 38, 54);
        window(w, p, north, x, y0 + 150, 38, 50);
        window(w, p, south, x, y0 + 150, 38, 50);
        // Flower box under each front window.
        south.fill(w, (x - 4, x + 42), (y0 + 36, y0 + 46), (1, 9), p.plank);
        for fx in (x - 2..x + 38).step_by(6) {
            let pick = [p.flower_red, p.flower_red, p.flower_white, p.flower_yellow]
                [(hash01(fx, 0, z0, 302) * 4.0) as usize % 4];
            south.fill(w, (fx, fx + 4), (y0 + 46, y0 + 52), (3, 7), pick);
        }
    }
    for z in [z0 + 50, z1 - 90] {
        window(w, p, west, z, y0 + 52, 38, 54);
        window(w, p, west, z, y0 + 150, 38, 50);
    }
    window(w, p, east, z0 + 30, y0 + 160, 34, 44);
    Roof {
        ridge_x: true,
        len: (x0, x1),
        span: (z0, z1),
        eave,
        rise: 175,
        over: 24,
        roof: p.slate,
        gable: p.house,
        trim: p.trim,
        seam: 0,
    }
    .build(w);
    window(w, p, west, (z0 + z1) / 2 - 20, eave + 34, 40, 40);
    window(w, p, east, (z0 + z1) / 2 - 20, eave + 34, 40, 40);

    // Front cross gable above the porch.
    let (gx0, gx1) = (x0 + 190, x0 + 390);
    Roof {
        ridge_x: false,
        len: (z0 - 4, z0 + 130),
        span: (gx0, gx1),
        eave,
        rise: 115,
        over: 16,
        roof: p.slate,
        gable: p.house,
        trim: p.trim,
        seam: 0,
    }
    .build(w);
    window(w, p, Face::south(z0 - 4), gx0 + 78, eave + 14, 44, 50);
    window(w, p, south, gx0 + 78, y0 + 150, 44, 50);

    // Chimney.
    bx(
        w,
        [x1 - 112, y0 + 260, z0 + 108],
        [x1 - 70, y0 + 470, z0 + 150],
        p.brick,
    );
    bx(
        w,
        [x1 - 118, y0 + 470, z0 + 102],
        [x1 - 64, y0 + 480, z0 + 156],
        p.stone,
    );
    for x in [x1 - 108, x1 - 88] {
        bx(
            w,
            [x, y0 + 480, z0 + 116],
            [x + 12, y0 + 498, z0 + 142],
            p.brick,
        );
    }

    // Front door and porch.
    let (px0, px1) = (x0 + 150, x0 + 430);
    let door = x0 + 270;
    south.fill(
        w,
        (door - 6, door + 46),
        (y0 + 15, y0 + 112),
        (1, 3),
        p.trim,
    );
    south.fill(w, (door, door + 40), (y0 + 15, y0 + 106), (1, 4), p.plank);
    south.fill(w, (door + 8, door + 32), (y0 + 76, y0 + 96), (4, 5), p.pane);
    south.fill(
        w,
        (door + 32, door + 35),
        (y0 + 56, y0 + 62),
        (4, 6),
        p.straw,
    );
    bx(w, [px0, y0 + 1, z0 - 70], [px1, y0 + 8, z0 - 8], p.board);
    bx(
        w,
        [door - 20, y0 + 1, z0 - 86],
        [door + 60, y0 + 4, z0 - 70],
        p.board,
    );
    let posts = [px0, door - 34, door + 66, px1 - 9];
    for x in posts {
        bx(w, [x, y0 + 8, z0 - 70], [x + 9, y0 + 118, z0 - 61], p.trim);
    }
    for z in z0 - 82..z0 {
        let h = y0 + 114 + (z - (z0 - 82)) * 22 / 82;
        bx(w, [px0 - 10, h, z], [px1 + 10, h + 6, z + 1], p.slate);
    }
    bx(
        w,
        [px0, y0 + 108, z0 - 70],
        [px1, y0 + 116, z0 - 64],
        p.trim,
    );
    // Railing, open at the steps.
    for (a, b) in [(px0 + 9, door - 34), (door + 75, px1 - 9)] {
        bx(w, [a, y0 + 40, z0 - 68], [b, y0 + 44, z0 - 63], p.trim);
        for x in (a + 8..b - 3).step_by(13) {
            bx(w, [x, y0 + 8, z0 - 67], [x + 3, y0 + 40, z0 - 64], p.trim);
        }
    }
    // Porch bench.
    bx(
        w,
        [px0 + 20, y0 + 24, z0 - 30],
        [px0 + 90, y0 + 29, z0 - 12],
        p.plank,
    );
    bx(
        w,
        [px0 + 20, y0 + 29, z0 - 14],
        [px0 + 90, y0 + 50, z0 - 10],
        p.plank,
    );
    for x in [px0 + 24, px0 + 82] {
        bx(w, [x, y0 + 8, z0 - 28], [x + 5, y0 + 24, z0 - 14], p.fence);
    }

    // Single-storey kitchen wing to the east.
    let (ax0, ax1, az0, az1) = (x1, x1 + 140, z0 + 40, z1 - 20);
    bx(
        w,
        [ax0, y0 - 6, az0 - 6],
        [ax1 + 6, y0 + 15, az1 + 6],
        p.stone,
    );
    shell(w, ax0, ax1, az0, az1, y0 + 15, 118, 5, p.house);
    Roof {
        ridge_x: true,
        len: (ax0 + 16, ax1),
        span: (az0, az1),
        eave: y0 + 133,
        rise: 80,
        over: 16,
        roof: p.slate,
        gable: p.house,
        trim: p.trim,
        seam: 0,
    }
    .build(w);
    window(w, p, Face::south(az0), ax0 + 30, y0 + 52, 34, 46);
    window(w, p, Face::south(az0), ax0 + 86, y0 + 52, 34, 46);
    window(w, p, Face::east(ax1), az0 + 60, y0 + 52, 34, 46);
    VoxelPos::new(x0 + 2, y0 + 60, z0 + 2)
}

/// Raised storehouse on stone feet (a Scandinavian *stabbur*).
fn storehouse(w: &mut BrickMap, p: &Palette, y0: i32) {
    let (x0, x1, z0, z1) = (2370, 2580, -950, -750);
    for (x, z) in [
        (x0 + 8, z0 + 8),
        (x1 - 36, z0 + 8),
        (x0 + 8, z1 - 36),
        (x1 - 36, z1 - 36),
    ] {
        bx(w, [x, y0 + 1, z], [x + 28, y0 + 30, z + 28], p.stone);
        bx(
            w,
            [x - 4, y0 + 30, z - 4],
            [x + 32, y0 + 36, z + 32],
            p.stone,
        );
    }
    bx(w, [x0, y0 + 36, z0], [x1, y0 + 44, z1], p.plank);
    shell(w, x0, x1, z0, z1, y0 + 44, 110, 5, p.red);
    for (cx, cz) in [
        (x0 - 3, z0 - 3),
        (x0 - 3, z1 - 5),
        (x1 - 5, z0 - 3),
        (x1 - 5, z1 - 5),
    ] {
        bx(w, [cx, y0 + 44, cz], [cx + 8, y0 + 154, cz + 8], p.trim);
    }
    Roof {
        ridge_x: false,
        len: (z0, z1),
        span: (x0, x1),
        eave: y0 + 154,
        rise: 100,
        over: 28,
        roof: p.slate,
        gable: p.red,
        trim: p.trim,
        seam: 0,
    }
    .build(w);
    let south = Face::south(z0);
    south.fill(w, (x0 + 80, x0 + 130), (y0 + 44, y0 + 130), (1, 3), p.trim);
    south.fill(w, (x0 + 86, x0 + 124), (y0 + 44, y0 + 124), (1, 4), p.plank);
    window(w, p, south, x0 + 90, y0 + 166, 30, 32);
    window(w, p, Face::east(x1), z0 + 80, y0 + 84, 36, 36);
    for s in 0..3 {
        bx(
            w,
            [x0 + 80, y0 + 1, z0 - 26 - s * 18],
            [x0 + 130, y0 + 33 - s * 12, z0 - 8 - s * 18],
            p.board,
        );
    }
}

/// White workshop with a slate roof.
fn workshop(w: &mut BrickMap, p: &Palette, y0: i32) {
    let (x0, x1, z0, z1) = (3710, 3930, -2010, -1810);
    bx(
        w,
        [x0 - 4, y0 - 6, z0 - 4],
        [x1 + 4, y0 + 8, z1 + 4],
        p.stone,
    );
    shell(w, x0, x1, z0, z1, y0 + 8, 126, 5, p.trim);
    for x in (x0 + 12..x1 - 8).step_by(16) {
        Face::south(z0).fill(w, (x, x + 3), (y0 + 8, y0 + 134), (1, 2), p.trim);
    }
    Roof {
        ridge_x: false,
        len: (z0, z1),
        span: (x0, x1),
        eave: y0 + 134,
        rise: 90,
        over: 18,
        roof: p.slate,
        gable: p.trim,
        trim: p.house,
        seam: 0,
    }
    .build(w);
    let north = Face::north(z1);
    north.fill(w, (x0 + 56, x1 - 56), (y0 + 1, y0 + 108), (1, 2), p.plank);
    north.fill(
        w,
        ((x0 + x1) / 2 - 2, (x0 + x1) / 2 + 2),
        (y0 + 1, y0 + 108),
        (2, 3),
        p.fence,
    );
    window(w, p, north, (x0 + x1) / 2 - 16, y0 + 146, 32, 32);
    window(w, p, Face::west(x0), z0 + 50, y0 + 52, 40, 40);
    window(w, p, Face::west(x0), z0 + 120, y0 + 52, 40, 40);
    window(w, p, Face::south(z0), x0 + 90, y0 + 52, 40, 40);
    barrel(w, p, x1 - 24, y0 + 1, z1 + 24);
}

/// Fenced kitchen garden with raised beds.
fn garden(w: &mut BrickMap, p: &Palette, y0: i32) {
    let (x0, x1, z0, z1) = (3090, 3510, -2060, -1845);
    for (i, z) in (z0 + 16..z1 - 40).step_by(48).enumerate() {
        bx(w, [x0 + 20, y0 + 1, z], [x1 - 20, y0 + 7, z + 34], p.board);
        bx(
            w,
            [x0 + 24, y0 + 1, z + 4],
            [x1 - 24, y0 + 8, z + 30],
            p.soil,
        );
        let leaf = [p.carrot_leaf, p.potato_leaf, p.carrot_leaf, p.vine][i % 4];
        for x in (x0 + 32..x1 - 34).step_by(16) {
            for zz in [z + 9, z + 21] {
                let h = 4 + (hash01(x, i as i32, zz, 303) * 7.0) as i32;
                bx(w, [x, y0 + 8, zz], [x + 7, y0 + 8 + h, zz + 6], leaf);
                if i == 2 && hash01(x, 7, zz, 304) < 0.3 {
                    bx(
                        w,
                        [x + 2, y0 + 8 + h, zz + 1],
                        [x + 5, y0 + 11 + h, zz + 4],
                        p.flower_white,
                    );
                }
            }
        }
    }
    let gate = ((x0 + x1) / 2 - 40, (x0 + x1) / 2 + 40);
    fence(
        w,
        p,
        y0,
        &[
            [gate.1, z1],
            [x1, z1],
            [x1, z0],
            [x0, z0],
            [x0, z1],
            [gate.0, z1],
        ],
        36,
    );
}

/// Post-and-rail fence along `path` (axis-aligned legs): white posts with
/// slate caps and two or three rails that run post centre to post centre, so
/// every bay and corner joins. A path that does not close on itself gets a
/// taller gate post at each end.
fn fence(w: &mut BrickMap, p: &Palette, y0: i32, path: &[[i32; 2]], height: i32) {
    const BAY: i32 = 64;
    // Post centred on (x, z): `half` wide each side, with an overhanging cap.
    let post = |w: &mut BrickMap, [x, z]: [i32; 2], half: i32, tall: i32| {
        bx(
            w,
            [x - half, y0 + 1, z - half],
            [x + half, y0 + tall, z + half],
            p.trim,
        );
        bx(
            w,
            [x - half - 1, y0 + tall, z - half - 1],
            [x + half + 1, y0 + tall + 3, z + half + 1],
            p.slate,
        );
        bx(
            w,
            [x - 2, y0 + tall + 3, z - 2],
            [x + 2, y0 + tall + 6, z + 2],
            p.slate,
        );
    };
    let rails = [height / 4, height / 2 + 1, height * 3 / 4 + 2];
    for leg in path.windows(2) {
        let (a, b) = (leg[0], leg[1]);
        for y in rails {
            bx(
                w,
                [a[0].min(b[0]) - 1, y0 + y, a[1].min(b[1]) - 1],
                [a[0].max(b[0]) + 2, y0 + y + 4, a[1].max(b[1]) + 2],
                p.trim,
            );
        }
        let len = (b[0] - a[0]).abs() + (b[1] - a[1]).abs();
        let bays = ((len + BAY / 2) / BAY).max(1);
        for i in 0..=bays {
            let at = [
                a[0] + (b[0] - a[0]) * i / bays,
                a[1] + (b[1] - a[1]) * i / bays,
            ];
            post(w, at, 4, height);
        }
    }
    if let (Some(&first), Some(&last)) = (path.first(), path.last())
        && first != last
    {
        for end in [first, last] {
            post(w, end, 6, height + 12);
        }
    }
}

/// Woodpiles, loose poles, bales, flagpole, mailbox, table and trees.
fn yard_details(w: &mut BrickMap, p: &Palette, y0: i32) {
    cordwood(w, p, [3560, y0 + 1, -1960], [3670, y0 + 55, -1915]);
    cordwood(w, p, [3560, y0 + 1, -2040], [3670, y0 + 37, -1995]);
    // Long timber waiting to be cut.
    for i in 0..7 {
        let z = -1868 + i * 9 % 40;
        let y = y0 + 4 + i / 3 * 8;
        branch(
            w,
            [3530 + i * 5, y, z],
            [3690 - i * 3, y + 2, z + (i % 3) * 6 - 6],
            7,
            p.board,
        );
    }
    bx(w, [3540, y0 + 1, -1900], [3562, y0 + 22, -1878], p.log);
    bx(w, [3548, y0 + 22, -1891], [3551, y0 + 40, -1888], p.board);
    bx(w, [3544, y0 + 34, -1893], [3558, y0 + 42, -1886], p.metal);

    bale(w, p, 3060, y0 + 1, -1050);
    bale(w, p, 3112, y0 + 1, -1046);
    bale(w, p, 3084, y0 + 27, -1048);
    barrel(w, p, 3062, y0 + 1, -1565);
    barrel(w, p, 3092, y0 + 1, -1575);

    // Flagpole with a red pennant.
    let (fx, fz) = (3080, -860);
    bx(
        w,
        [fx - 8, y0 + 1, fz - 8],
        [fx + 8, y0 + 8, fz + 8],
        p.stone,
    );
    bx(
        w,
        [fx - 2, y0 + 1, fz - 2],
        [fx + 2, y0 + 430, fz + 2],
        p.trim,
    );
    bx(
        w,
        [fx - 3, y0 + 430, fz - 3],
        [fx + 3, y0 + 436, fz + 3],
        p.straw,
    );
    for i in 0..10 {
        bx(
            w,
            [fx + 2 + i * 7, y0 + 384 + i * 2, fz],
            [fx + 9 + i * 7, y0 + 424 - i * 2, fz + 2],
            p.flower_red,
        );
    }

    // Picnic table under the oak.
    let (tx, tz) = (2900, -860);
    bx(w, [tx, y0 + 28, tz], [tx + 80, y0 + 32, tz + 40], p.board);
    for z in [tz - 20, tz + 48] {
        bx(w, [tx, y0 + 18, z], [tx + 80, y0 + 21, z + 12], p.board);
        for x in [tx + 6, tx + 70] {
            bx(w, [x, y0 + 1, z + 3], [x + 5, y0 + 18, z + 8], p.fence);
        }
    }
    for x in [tx + 8, tx + 68] {
        bx(w, [x, y0 + 1, tz + 8], [x + 6, y0 + 28, tz + 32], p.fence);
    }

    // Mailbox and milk churns at the gate by the lane.
    bx(w, [3946, y0 + 1, -664], [3951, y0 + 40, -659], p.fence);
    bx(w, [3938, y0 + 40, -672], [3960, y0 + 56, -652], p.red);
    bx(w, [3937, y0 + 56, -673], [3961, y0 + 59, -651], p.slate);
    for z in [-706, -734] {
        bx(w, [3940, y0 + 1, z], [3958, y0 + 27, z + 18], p.zinc);
        bx(w, [3944, y0 + 27, z + 4], [3954, y0 + 34, z + 14], p.zinc);
    }

    // Flower beds either side of the porch.
    for (a, b) in [(3184, 3320), (3620, 3756)] {
        bx(w, [a, y0 + 1, -984], [b, y0 + 6, -970], p.soil);
        for x in (a + 3..b - 5).step_by(9) {
            let pick = [p.flower_red, p.flower_yellow, p.flower_white, p.flower_blue]
                [(hash01(x, 1, -984, 305) * 4.0) as usize % 4];
            bx(w, [x + 2, y0 + 6, -979], [x + 3, y0 + 14, -978], p.vine);
            bx(w, [x, y0 + 14, -981], [x + 5, y0 + 18, -976], pick);
        }
    }

    // The property fence, one line round the corners, open at three gates.
    fence(w, p, y0, &[[3000, -2082], [3966, -2082], [3966, -1840]], 46);
    fence(w, p, y0, &[[3966, -1070], [3966, -790]], 46);
    fence(
        w,
        p,
        y0,
        &[[3800, -636], [2250, -636], [2250, -2082], [2900, -2082]],
        46,
    );

    for (kind, x, z, scale) in [
        (TreeKind::Oak, 2780, -780, 1.15),
        (TreeKind::Birch, 2660, -930, 1.1),
        (TreeKind::Birch, 2290, -1010, 1.2),
        (TreeKind::Birch, 3920, -880, 0.95),
        (TreeKind::Oak, 2450, -700, 0.9),
    ] {
        plant_tree(w, p, kind, x, y0 + 1, z, scale);
    }
}

/// Builds the whole farmstead. Returns `(house wall, barn wall)` probes.
pub(super) fn build(w: &mut BrickMap, p: &Palette, y0: i32) -> (VoxelPos, VoxelPos) {
    let barn_wall = barn(w, p, y0);
    woodshed(w, p, y0);
    let house_wall = farmhouse(w, p, y0);
    storehouse(w, p, y0);
    workshop(w, p, y0);
    garden(w, p, y0);
    yard_details(w, p, y0);
    (house_wall, barn_wall)
}
