//! Petrol (gas) station point of interest.
//!
//! Placed by the map generator beside a road: the designed farm has one at
//! its edge and the open world scatters more (see `crate::frontier`).
//! Coordinates are absolute cubes (1 cube = 1 inch, +X east, +Z north).

use super::*;

/// Footprint of a station along the road (cubes, ≈ 30 m).
pub(crate) const PETROL_LEN: i32 = 1180;
/// Footprint depth away from the road (cubes, ≈ 22 m).
pub(crate) const PETROL_DEPTH: i32 = 870;

/// Which side of the station's footprint faces the road.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoadSide {
    /// Road runs along X on the station's north edge (+Z).
    North,
    /// Road runs along X on the south edge (−Z).
    South,
    /// Road runs along Z on the east edge (+X).
    East,
    /// Road runs along Z on the west edge (−X).
    West,
}

impl RoadSide {
    /// Footprint `(width_x, depth_z)` in cubes for this orientation.
    pub fn footprint(self) -> (i32, i32) {
        match self {
            Self::North | Self::South => (PETROL_LEN, PETROL_DEPTH),
            Self::East | Self::West => (PETROL_DEPTH, PETROL_LEN),
        }
    }
}

/// What the game needs to know about a built station.
#[derive(Debug, Clone, PartialEq)]
pub struct PetrolStation {
    /// Footprint `[x0, z0, x1, z1]` (half-open, cubes).
    pub rect: [i32; 4],
    /// Spots (cubes, at ground level) where a vehicle stands to refuel:
    /// one beside each pump, in the drive-through lanes.
    pub pumps: Vec<[i32; 3]>,
    /// Kiosk door (cubes), for prompts and the map icon.
    pub kiosk: [i32; 3],
}

/// Local→world mapping: `u` runs along the road, `v` away from it.
#[derive(Clone, Copy)]
struct Frame {
    x0: i32,
    z0: i32,
    y0: i32,
    side: RoadSide,
}

impl Frame {
    /// World `(x, z)` of the local cube column `(u, v)`.
    fn xz(&self, u: i32, v: i32) -> (i32, i32) {
        let (w, d) = self.side.footprint();
        match self.side {
            RoadSide::South => (self.x0 + u, self.z0 + v),
            RoadSide::North => (self.x0 + u, self.z0 + d - 1 - v),
            RoadSide::West => (self.x0 + v, self.z0 + u),
            RoadSide::East => (self.x0 + w - 1 - v, self.z0 + u),
        }
    }

    /// Fills a local box: `u..u+su`, `v..v+sv`, heights `h..h+sh` above `y0`.
    fn put(&self, world: &mut BrickMap, [u, v, h]: [i32; 3], [su, sv, sh]: [i32; 3], id: u16) {
        if su <= 0 || sv <= 0 || sh <= 0 {
            return;
        }
        let (ax, az) = self.xz(u, v);
        let (bx, bz) = self.xz(u + su - 1, v + sv - 1);
        let (mx, mz) = (ax.min(bx), az.min(bz));
        let (sx, sz) = ((ax - bx).abs() + 1, (az - bz).abs() + 1);
        fill(world, [mx, self.y0 + h, mz], [sx, sh, sz], id);
    }

    fn cell(&self, u: i32, v: i32) -> [i32; 3] {
        let (x, z) = self.xz(u, v);
        [x, self.y0 + 1, z]
    }
}

fn block(name: &str, fallback: u16) -> u16 {
    voxel_blocks::BlockTable::builtin()
        .by_name(name)
        .map_or(fallback, |b| b.id)
}

/// Grass strip with an inner kerb on the given sides `[u_min, u_max, v_min, v_max]`.
fn strip(
    f: &Frame,
    world: &mut BrickMap,
    p: &Palette,
    [u, v]: [i32; 2],
    [su, sv]: [i32; 2],
    kerbs: [bool; 4],
) {
    const K: i32 = 6;
    f.put(world, [u, v, 0], [su, sv, 1], p.grass);
    if kerbs[0] {
        f.put(world, [u, v, 1], [K, sv, 5], p.concrete);
    }
    if kerbs[1] {
        f.put(world, [u + su - K, v, 1], [K, sv, 5], p.concrete);
    }
    if kerbs[2] {
        f.put(world, [u, v, 1], [su, K, 5], p.concrete);
    }
    if kerbs[3] {
        f.put(world, [u, v + sv - K, 1], [su, K, 5], p.concrete);
    }
}

/// One fuel dispenser with its footprint at `(u, v)` (30 × 20 cubes).
fn dispenser(f: &Frame, world: &mut BrickMap, p: &Palette, u: i32, v: i32) {
    let top = 7; // island kerb height
    f.put(world, [u, v, top], [30, 20, 50], p.trim);
    f.put(world, [u, v, top + 50], [30, 20, 8], p.red);
    f.put(world, [u, v, top + 30], [30, 20, 3], p.red);
    // Displays and hose holsters on both lane faces.
    for dv in [0, 18] {
        f.put(world, [u + 4, v + dv, top + 36], [22, 2, 12], p.pane);
        f.put(world, [u + 20, v + dv, top + 10], [6, 2, 14], p.metal);
    }
}

/// Builds a station whose footprint's min corner is `(x0, z0)` with its
/// forecourt floor at `y0` (the ground top). Returns the refuel spots.
pub(super) fn build_petrol_station(
    world: &mut BrickMap,
    p: &Palette,
    x0: i32,
    y0: i32,
    z0: i32,
    side: RoadSide,
) -> PetrolStation {
    let (w, d) = side.footprint();
    let f = Frame { x0, z0, y0, side };
    let (l, dep) = (PETROL_LEN, PETROL_DEPTH);
    let yellow = block("marker_yellow", p.trim);

    // Forecourt: asphalt everywhere, concrete under the canopy and kiosk apron.
    f.put(world, [0, 0, 0], [l, dep, 1], p.asphalt);
    f.put(world, [200, 200, 0], [800, 380, 1], p.concrete);
    f.put(world, [400, 650, 0], [380, 42, 1], p.concrete);

    // Painted markings.
    f.put(world, [200, 36, 0], [800, 4, 1], yellow); // forecourt edge line
    f.put(world, [60, 100, 0], [1060, 3, 1], p.trim); // lane edge
    f.put(world, [190, 60, 0], [4, 200, 1], p.trim); // stop line (entry side)
    f.put(world, [1006, 60, 0], [4, 200, 1], p.trim);
    for i in 0..8 {
        // dashed centre lines in the lanes
        let u = 230 + i * 100;
        f.put(world, [u, 389, 0], [50, 3, 1], p.trim);
        f.put(world, [u, 599, 0], [50, 3, 1], p.trim);
        f.put(world, [u, 179, 0], [50, 3, 1], p.trim);
    }

    // Kerbed planting strips; the road side between u=200..1000 stays open.
    strip(&f, world, p, [0, 0], [200, 30], [false, true, false, true]);
    strip(
        &f,
        world,
        p,
        [1000, 0],
        [180, 30],
        [true, false, false, true],
    );
    strip(
        &f,
        world,
        p,
        [0, 30],
        [30, dep - 30],
        [false, true, false, false],
    );
    strip(
        &f,
        world,
        p,
        [l - 30, 30],
        [30, dep - 30],
        [true, false, false, false],
    );
    strip(
        &f,
        world,
        p,
        [30, 850],
        [l - 60, 20],
        [false, false, true, false],
    );
    // Hedge bushes in the side strips.
    for i in 0..6 {
        let v = 120 + i * 110;
        f.put(world, [4, v, 1], [22, 40, 22], p.bush);
        f.put(world, [l - 26, v, 1], [22, 40, 22], p.bush);
    }

    // Price totem near the road entrance.
    f.put(world, [92, 7, 1], [16, 16, 480], p.metal);
    f.put(world, [30, 5, 440], [140, 20, 210], p.red);
    f.put(world, [36, 4, 446], [128, 2, 198], p.trim);
    f.put(world, [42, 3, 452], [116, 2, 186], p.red);
    for (i, id) in [yellow, yellow, yellow].into_iter().enumerate() {
        let h = 470 + i as i32 * 52;
        f.put(world, [52, 2, h], [96, 1, 38], p.pane);
        f.put(world, [58, 1, h + 8], [30, 1, 22], id);
    }

    // Canopy: pillars standing on the island ends, flat roof, fascia, lights.
    let (cu0, cu1, cv0, cv1) = (200, 1000, 200, 580);
    let (clear, roof_t) = (226, 12);
    for &(iv, ulo, uhi) in &[(260, 260, 940), (480, 260, 940)] {
        // Raised island kerbs (15 cm).
        f.put(world, [ulo, iv, 1], [uhi - ulo, 40, 6], p.concrete);
        f.put(world, [ulo, iv + 14, 7], [uhi - ulo, 12, 1], yellow);
        for pu in [300, 880] {
            f.put(world, [pu, iv + 10, 7], [20, 20, clear - 7], p.metal);
        }
    }
    f.put(
        world,
        [cu0, cv0, clear],
        [cu1 - cu0, cv1 - cv0, roof_t],
        p.shed_metal,
    );
    // Fascia band round the roof edge.
    let fh = 36;
    let fz = clear - 6;
    f.put(world, [cu0, cv0, fz], [cu1 - cu0, 6, fh], p.red);
    f.put(world, [cu0, cv1 - 6, fz], [cu1 - cu0, 6, fh], p.red);
    f.put(world, [cu0, cv0, fz], [6, cv1 - cv0, fh], p.red);
    f.put(world, [cu1 - 6, cv0, fz], [6, cv1 - cv0, fh], p.red);
    f.put(world, [cu0, cv0 - 1, fz + 14], [cu1 - cu0, 1, 8], p.trim);
    // Light panels under the roof.
    for i in 0..6 {
        let u = 250 + i * 130;
        for v in [250, 380, 500] {
            f.put(world, [u, v, clear - 4], [50, 24, 4], p.trim);
        }
    }

    // Dispensers: two per island, facing both neighbouring lanes.
    for iv in [260, 480] {
        for du in [420, 780] {
            dispenser(&f, world, p, du, iv + 10);
        }
    }
    // Refuel spots (centred in each lane beside a dispenser).
    let mut pumps = Vec::new();
    for du in [435, 795] {
        pumps.push(f.cell(du, 180)); // lane before island A
        pumps.push(f.cell(du, 390)); // lane between islands
        pumps.push(f.cell(du, 600)); // lane behind island B
    }

    // Kiosk at the back.
    let (ku0, ku1, kv0, kv1) = (410, 770, 692, 842);
    let wall_h = 112;
    let t = 6;
    f.put(
        world,
        [ku0, kv0, 1],
        [ku1 - ku0, kv1 - kv0, wall_h],
        p.house,
    );
    f.put(
        world,
        [ku0 + t, kv0 + t, 1],
        [ku1 - ku0 - 2 * t, kv1 - kv0 - 2 * t, wall_h],
        AIR,
    );
    f.put(
        world,
        [ku0 - 12, kv0 - 12, wall_h + 1],
        [ku1 - ku0 + 24, kv1 - kv0 + 20, 8],
        p.shed_metal,
    );
    f.put(
        world,
        [ku0 - 12, kv0 - 14, wall_h - 6],
        [ku1 - ku0 + 24, 6, 36],
        p.red,
    );
    f.put(
        world,
        [ku0 + 70, kv0 - 15, wall_h + 4],
        [ku1 - ku0 - 140, 2, 20],
        p.trim,
    );
    let door_u = (ku0 + ku1) / 2 - 18;
    for (a, b) in [(ku0 + 16, door_u - 6), (door_u + 42, ku1 - 16)] {
        f.put(world, [a, kv0, 28], [b - a, t, 70], p.pane);
    }
    f.put(world, [door_u, kv0, 1], [36, t, 86], AIR);
    f.put(world, [door_u - 4, kv0 - 1, 87], [44, 1, 4], p.trim);
    let kiosk = f.cell(door_u + 18, kv0 - 2);

    // Extras: air/water post, bins, AdBlue tank, tank pad.
    f.put(world, [1070, 220, 1], [14, 14, 90], p.metal);
    f.put(world, [1066, 218, 60], [22, 18, 30], p.red);
    f.put(world, [1068, 217, 70], [18, 1, 12], p.pane);
    for bu in [380, 780] {
        f.put(world, [bu, 676, 1], [20, 20, 36], p.metal);
        f.put(world, [bu - 1, 675, 36], [22, 22, 3], p.red);
    }
    f.put(world, [830, 720, 1], [90, 100, 6], p.concrete);
    f.put(world, [840, 730, 7], [70, 80, 90], p.shed_metal);
    f.put(world, [840, 730, 97], [70, 80, 6], p.trim);
    f.put(world, [855, 728, 40], [40, 2, 14], p.red);

    PetrolStation {
        rect: [x0, z0, x0 + w, z0 + d],
        pumps,
        kiosk,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn station_stays_inside_rect() {
        let table = voxel_blocks::BlockTable::builtin();
        let p = Palette::load(table);
        for side in [
            RoadSide::North,
            RoadSide::South,
            RoadSide::East,
            RoadSide::West,
        ] {
            let mut world = BrickMap::new();
            let (x0, y0, z0) = (3000, 100, 3000);
            let st = build_petrol_station(&mut world, &p, x0, y0, z0, side);
            let [rx0, rz0, rx1, rz1] = st.rect;
            assert_eq!((rx1 - rx0, rz1 - rz0), side.footprint());
            assert_eq!(st.pumps.len(), 6);
            for s in st.pumps.iter().chain([&st.kiosk]) {
                assert!(s[0] >= rx0 && s[0] < rx1 && s[2] >= rz0 && s[2] < rz1);
            }
            for (x, z) in [
                (rx0 - 1, rz0 + 5),
                (rx1, rz0 + 5),
                (rx0 + 5, rz0 - 1),
                (rx0 + 5, rz1),
            ] {
                for y in [y0, y0 + 10, y0 + 100, y0 + 300] {
                    assert_eq!(world.get(VoxelPos::new(x, y, z)), AIR);
                }
            }
        }
    }
}
