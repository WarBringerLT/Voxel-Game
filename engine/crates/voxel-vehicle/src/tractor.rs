//! The farm tractor: voxel model and drive spec.
//!
//! A mid-size red farm tractor at real scale (1 cell = 1 inch): ~4.9 m long,
//! ~3.1 m wide over the mirrors, ~3.3 m to the beacon. Lugged rear tyres
//! (1.75 m), steered front axle, tapered bonnet with grille slats and
//! headlights, exhaust stack and air pre-cleaner, fuel tank and steps, a
//! four-post cab with glass, roof, beacon and work lights, seat, steering
//! wheel and dash inside, fenders with lights, front weights and a
//! three-point hitch. Left/right symmetric parts are authored on the left
//! and mirrored.

use crate::model::{Material, VoxelModel};

/// Tractor drive mass (kg) — implements slow it in proportion.
pub const TRACTOR_MASS_KG: f32 = 5200.0;
use crate::sim::DriveSpec;

/// Model width (x), height (y), length (z) in cubes.
pub const TRACTOR_SIZE: [i32; 3] = [124, 132, 204];
/// Lateral centre of the model.
const CX: i32 = 62;
/// Rear axle position along z, and wheel radii.
const REAR_Z: f32 = 52.0;
const FRONT_Z: f32 = 160.0;
const REAR_R: f32 = 34.5;
const FRONT_R: f32 = 21.5;

/// Drive characteristics matching the model (axle positions, tyre sizes).
pub fn tractor_spec() -> DriveSpec {
    DriveSpec {
        wheelbase: FRONT_Z - REAR_Z,
        rear_track: 92.0,
        front_track: 80.0,
        // Body extents relative to the rear-axle centre (cubes).
        half_width: 50.0,
        rear_overhang: REAR_Z - 4.0,
        front_overhang: TRACTOR_SIZE[2] as f32 - REAR_Z,
        height: 128.0,
        max_forward_ms: 11.1, // 40 km/h
        max_reverse_ms: 4.2,  // 15 km/h
        accel_ms2: 2.0,
        gentle_brake_ms2: 2.2,
        hard_brake_ms2: 7.0,
        rolling_ms2: 0.35,
        engine_brake_ms2: 0.8,
        max_steer_rad: 0.62,
        steer_rate_rad_s: 1.4,
        fuel_capacity_l: 160.0,
        fuel_idle_lph: 6.1,
        fuel_full_lph: 53.3,
        idle_rpm: 850.0,
        max_rpm: 2300.0,
        mass_kg: TRACTOR_MASS_KG,
        max_step: 14.0,
        seat_eye: [0.0, 112.0, 5.0],
        exit_offset: [-96.0, 0.0, 30.0],
    }
}

/// Builds the tractor model with its wheels (pivot: rear-axle centre on
/// the ground). Play uses [`tractor_parts`] (rolling, steering wheels).
pub fn tractor_model() -> VoxelModel {
    build_tractor(true).0
}

/// Model-grid hitch eye (drawbar pin) of the tractor.
const HITCH_GRID: [f32; 3] = [CX as f32, 22.0, 2.0];

/// Tractor hitch point in the drive frame (rear-axle centre on the ground).
/// Rear drawbar pin. Attachments that trail behind meet this point.
/// [`tractor_rear_hitch`] is the same point.
pub fn tractor_hitch() -> [f32; 3] {
    tractor_rear_hitch()
}

/// Rear drawbar pin in the drive frame.
pub fn tractor_rear_hitch() -> [f32; 3] {
    [
        HITCH_GRID[0] - CX as f32,
        HITCH_GRID[1],
        HITCH_GRID[2] - REAR_Z,
    ]
}

/// Front hitch point of the mid tractor, vehicle space.
///
/// The mid model keeps its bumper and front weights. The point is the
/// bumper centre, so a front tool has a defined pin without changing the
/// tractor the owner already likes. The grass-tutorial mower belongs on
/// [`crate::tractors::TractorKind::Mower`], whose front hitch is a
/// three-point ahead of the nose.
pub fn tractor_front_hitch() -> [f32; 3] {
    [0.0, 28.0, TRACTOR_SIZE[2] as f32 - REAR_Z]
}

/// Tractor as parts: body, rolling rear wheels, steered rolling front
/// wheels.
pub fn tractor_parts() -> crate::articulated::Articulated {
    use crate::articulated::{Articulated, Part};
    let (body, wheels) = build_tractor(false);
    let mut a = Articulated {
        parts: Vec::new(),
        origin: [CX as f32, 0.0, REAR_Z],
    };
    let hinge = body.pivot;
    let b = a.push(Part::new("body", body, hinge).shadow());
    for (name, model, hinge, radius, steers) in wheels {
        let mut part = Part::new(name, model, hinge).child_of(b).wheel(radius);
        if steers {
            part = part.steering();
        }
        a.push(part);
    }
    a
}

type WheelPart = (&'static str, VoxelModel, [f32; 3], f32, bool);

fn build_tractor(with_wheels: bool) -> (VoxelModel, Vec<WheelPart>) {
    let mut m = VoxelModel::new(TRACTOR_SIZE, [CX as f32, 0.0, REAR_Z]);
    let red = m.material(Material::paint([196, 22, 18], 0.55));
    let red_dark = m.material(Material::paint([142, 14, 12], 0.4));
    let tyre = m.material(Material::opaque([30, 30, 32]));
    let tyre_lug = m.material(Material::opaque([22, 22, 24]));
    let rim = m.material(Material::paint([176, 30, 22], 0.5));
    let hub = m.material(Material::opaque([70, 70, 74]));
    let steel = m.material(Material::paint([88, 90, 96], 0.3));
    let steel_light = m.material(Material::paint([150, 154, 160], 0.5));
    let black = m.material(Material::opaque([24, 24, 26]));
    let grille = m.material(Material::opaque([36, 36, 40]));
    let glass = m.material(Material::glass([150, 190, 210]));
    let white = m.material(Material::paint([236, 234, 226], 0.3));
    let seat = m.material(Material::opaque([48, 46, 44]));
    let head = m.material(Material::lamp([255, 244, 214]));
    let tail = m.material(Material::lamp([235, 30, 24]));
    let amber = m.material(Material::lamp([255, 150, 20]));
    let gauge = m.material(Material::lamp([120, 220, 160]));
    let decal = m.material(Material::paint([240, 210, 60], 0.3));

    // --- wheels (left side; mirrored later) -------------------------------
    let wheel =
        |m: &mut VoxelModel, x0: i32, x1: i32, cy: f32, cz: f32, r: f32, outer_left: bool| {
            // Tyre carcass + chevron lugs.
            m.cylinder_x(x0, x1, cy, cz, r - 2.0, tyre);
            let lugs = (r * 0.85) as i32;
            for x in x0..x1 {
                let t = (x - x0) as f32 / (x1 - x0) as f32;
                for k in 0..lugs {
                    // Chevron: the lug angle shifts toward the tyre's centreline.
                    let a =
                        (k as f32 / lugs as f32) * std::f32::consts::TAU + (t - 0.5).abs() * 0.5;
                    let (s, c) = a.sin_cos();
                    for dr in 0..3 {
                        let rr = r - 2.0 + dr as f32;
                        for w in -1..=1 {
                            let aw = a + w as f32 * 0.6 / r;
                            let (sw, cw) = aw.sin_cos();
                            let _ = (s, c);
                            m.set(x, (cy + sw * rr) as i32, (cz + cw * rr) as i32, tyre_lug);
                        }
                    }
                }
            }
            // Rim (dish) on the outer face, hub and wheel nuts.
            let face = if outer_left { x0 } else { x1 - 2 };
            // Dished rim: outer ring flush, centre plate recessed with
            // lightening holes, hub standing proud of the plate.
            m.cylinder_x(face, face + 2, cy, cz, r * 0.62, rim);
            m.cylinder_x(face, face + 2, cy, cz, r * 0.5, 0);
            m.cylinder_x(face + 2, face + 3, cy, cz, r * 0.5, red_dark);
            for k in 0..6 {
                let a = k as f32 / 6.0 * std::f32::consts::TAU + 0.3;
                let (s, c) = a.sin_cos();
                m.cylinder_x(
                    face + 2,
                    face + 3,
                    cy + s * r * 0.34,
                    cz + c * r * 0.34,
                    r * 0.075,
                    black,
                );
            }
            m.cylinder_x(face + 1, face + 3, cy, cz, r * 0.2, hub);
            for k in 0..8 {
                let a = k as f32 / 8.0 * std::f32::consts::TAU;
                let (s, c) = a.sin_cos();
                m.cylinder_x(
                    face,
                    face + 1,
                    cy + s * r * 0.15,
                    cz + c * r * 0.15,
                    1.2,
                    steel_light,
                );
            }
            // Dark ring between rim and tyre so the rim reads.
            m.fill_where(
                [face, (cy - r) as i32, (cz - r) as i32],
                [face + 2, (cy + r) as i32 + 1, (cz + r) as i32 + 1],
                black,
                |_, y, z| {
                    let d = ((y - cy).powi(2) + (z - cz).powi(2)).sqrt();
                    d > r * 0.62 && d < r * 0.68
                },
            );
        };
    let mut wheel_parts: Vec<WheelPart> = Vec::new();
    if with_wheels {
        wheel(&mut m, 2, 26, REAR_R, REAR_Z, REAR_R, true);
        wheel(&mut m, 14, 29, FRONT_R, FRONT_Z, FRONT_R, true);
    } else {
        let w = TRACTOR_SIZE[0];
        for (name, x0, x1, r, cz, left, steers) in [
            ("rear_left", 2, 26, REAR_R, REAR_Z, true, false),
            ("rear_right", w - 26, w - 2, REAR_R, REAR_Z, false, false),
            ("front_left", 14, 29, FRONT_R, FRONT_Z, true, true),
            ("front_right", w - 29, w - 14, FRONT_R, FRONT_Z, false, true),
        ] {
            let ri = r.ceil() as i32 + 2;
            let mut wm = VoxelModel::framed(
                [x0 - 3, 0, cz as i32 - ri],
                [x1 + 3, (2.0 * r) as i32 + 3, cz as i32 + ri + 1],
                [(x0 + x1) as f32 * 0.5, r, cz],
            )
            .with_palette(&m);
            wheel(&mut wm, x0, x1, r, cz, r, left);
            wheel_parts.push((name, wm, [(x0 + x1) as f32 * 0.5, r, cz], r, steers));
        }
    }

    // Axles.
    m.cylinder_x(26, CX, REAR_R, REAR_Z, 4.0, steel);
    m.cylinder_x(29, CX, FRONT_R, FRONT_Z, 3.0, steel);
    // Front axle beam + pivot.
    m.fill(
        [29, FRONT_R as i32 - 4, FRONT_Z as i32 - 4],
        [CX - 29, 8, 8],
        steel,
    );

    // --- chassis, engine, bonnet ------------------------------------------
    // Transmission housing between the rear wheels, frame rails forward.
    m.fill([36, 24, 26], [CX - 36, 26, 52], steel);
    m.fill([42, 20, 74], [CX - 42, 22, 110], steel);
    // Engine block (visible below the bonnet) with a darker sump.
    m.fill([44, 30, 100], [CX - 44, 22, 78], red_dark);
    m.fill([46, 22, 104], [CX - 46, 8, 70], black);
    // Bonnet: rounded top edge, slight taper toward the nose.
    for z in 98..186 {
        let taper = ((z - 98) as f32 / 88.0 * 4.0) as i32;
        let x0 = 40 + taper;
        let top = 84 - taper / 2;
        for x in x0..CX {
            let edge = x - x0;
            // Round the outer top corner (radius 6).
            let round = if edge < 6 {
                6 - ((36 - (6 - edge) * (6 - edge)) as f32).sqrt() as i32
            } else {
                0
            };
            for y in 50..top - round {
                m.set(x, y, z, red);
            }
        }
    }
    // Side vents on the bonnet + a yellow model stripe.
    for z in (112..168).step_by(7) {
        m.fill([40, 58, z], [3, 14, 3], grille);
    }
    m.fill([40, 74, 104], [2, 3, 72], decal);
    // Grille: nose panel with slats, headlights in the corners.
    m.fill([44, 48, 186], [CX - 44, 34, 3], grille);
    for y in (51..80).step_by(4) {
        m.fill([46, y, 188], [CX - 46, 2, 1], steel_light);
    }
    m.fill([44, 68, 188], [8, 10, 2], head);
    m.fill([44, 56, 188], [8, 6, 2], amber);
    // Front weights + bumper.
    for k in 0..5 {
        m.fill([36, 18 + k * 6, 190], [CX - 36, 5, 12], steel);
    }
    m.fill([34, 48, 190], [CX - 34, 4, 14], black);
    // Front mudguards over the steered wheels.
    for i in 0..=24 {
        let a = std::f32::consts::PI * (0.12 + 0.76 * i as f32 / 24.0);
        let (s, c) = a.sin_cos();
        let (y, z) = (FRONT_R + (FRONT_R + 4.0) * s, FRONT_Z + (FRONT_R + 4.0) * c);
        m.fill([12, y as i32, z as i32 - 1], [19, 3, 3], red);
    }

    // Exhaust stack with cap, air pre-cleaner (right side, mirrored below
    // would duplicate them, so these are placed after mirroring).

    // --- fenders, fuel tank, steps ------------------------------------------
    for i in 0..=40 {
        let a = std::f32::consts::PI * (0.02 + 0.96 * i as f32 / 40.0);
        let (s, c) = a.sin_cos();
        let rr = REAR_R + 6.0;
        let (y, z) = (REAR_R + rr * s, REAR_Z + rr * c);
        m.fill([0, y as i32, z as i32 - 1], [30, 4, 3], red);
    }
    // Fender lights: amber front, red rear.
    m.fill([1, 42, REAR_Z as i32 + 40], [5, 4, 3], amber);
    m.fill([1, 42, REAR_Z as i32 - 42], [5, 6, 3], tail);
    // Fuel tank ahead of the left rear wheel.
    m.fill([28, 28, 88], [12, 22, 16], black);
    m.fill([31, 50, 92], [4, 3, 4], steel_light);
    // Cab steps.
    for k in 0..3 {
        m.fill([24, 22 + k * 11, 78], [10, 2, 12], steel_light);
    }
    m.fill([24, 20, 77], [2, 34, 2], black);

    // --- cab --------------------------------------------------------------
    let (cz0, cz1) = (24, 96);
    let (cy0, cy1) = (54, 122);
    let cx0 = 30;
    // Floor / platform.
    m.fill([cx0, cy0 - 4, cz0], [CX - cx0, 4, cz1 - cz0], black);
    // Corner posts (A and C pillars) and a mid B post.
    for z in [cz0, cz1 - 4, 64] {
        m.fill([cx0, cy0, z], [4, cy1 - cy0, 4], black);
    }
    // Glass: side panes (door on the left), front and rear screens.
    m.fill(
        [cx0, cy0 + 2, cz0 + 4],
        [1, cy1 - cy0 - 2, 60 - 24 - 4],
        glass,
    );
    m.fill([cx0, cy0 + 2, 68], [1, cy1 - cy0 - 2, cz1 - 4 - 68], glass);
    m.fill(
        [cx0 + 4, cy0 + 2, cz1 - 2],
        [CX - cx0 - 4, cy1 - cy0 - 2, 1],
        glass,
    );
    m.fill(
        [cx0 + 4, cy0 + 22, cz0],
        [CX - cx0 - 4, cy1 - cy0 - 22, 1],
        glass,
    );
    m.fill([cx0 + 4, cy0, cz0], [CX - cx0 - 4, 22, 2], red_dark);
    // Door handle + window frame band.
    m.fill([cx0 - 1, cy0 + 40, 54], [1, 2, 5], steel_light);
    m.fill([cx0, cy0 + 20, cz0], [1, 2, cz1 - cz0], black);
    // Roof: red with white cap, overhang, sun visor.
    m.fill(
        [cx0 - 4, cy1, cz0 - 4],
        [CX - cx0 + 4, 5, cz1 - cz0 + 10],
        red,
    );
    m.fill(
        [cx0 - 2, cy1 + 5, cz0 - 2],
        [CX - cx0 + 2, 2, cz1 - cz0 + 6],
        white,
    );
    m.fill([cx0 - 4, cy1 - 2, cz1 + 2], [CX - cx0 + 4, 2, 6], black);
    // Work lights on the roof front corners, red tail lamps at the back.
    m.fill([cx0 - 2, cy1 + 1, cz1 + 4], [6, 4, 2], head);
    m.fill([cx0 - 2, cy1 + 1, cz0 - 5], [6, 3, 2], tail);
    // Mirror arm + mirror.
    m.line([cx0 as f32, 106.0, 94.0], [8.0, 112.0, 98.0], 0.8, black);
    m.fill([4, 104, 96], [6, 14, 2], black);
    m.fill([5, 106, 98], [4, 10, 1], steel_light);
    // Seat (base, back, armrest) and dash.
    m.fill([50, cy0, 38], [CX - 50, 10, 18], seat);
    m.fill([50, cy0 + 10, 34], [CX - 50, 26, 5], seat);
    m.fill([46, cy0 + 8, 40], [3, 6, 14], seat);
    m.fill([44, 74, 84], [CX - 44, 8, 10], black);
    m.fill([56, 82, 86], [CX - 56, 3, 3], gauge);
    // Rear hitch: lower link + lift arm (left), PTO and top link (centre).
    m.line([46.0, 26.0, 28.0], [44.0, 18.0, 6.0], 1.5, steel);
    m.line([46.0, 46.0, 26.0], [46.0, 30.0, 10.0], 1.2, steel_light);
    // Lower-link ends and their hook claws.
    m.fill([42, 15, 4], [5, 5, 4], black);

    m.mirror_x_left_to_right();

    // Asymmetric parts: exhaust + pre-cleaner (right of the cab), beacon,
    // steering wheel, PTO / top link, number plate.
    let ex = (CX + 18) as f32;
    m.cylinder_y(80, 128, ex, 112.0, 2.6, black);
    m.cylinder_y(126, 130, ex, 112.0, 3.2, steel);
    let ax = (CX - 18) as f32;
    m.cylinder_y(80, 108, ax, 110.0, 2.2, black);
    m.cylinder_y(108, 118, ax, 110.0, 5.0, black);
    m.cylinder_y(118, 120, ax, 110.0, 5.6, steel_light);
    // Beacon on the roof, rear left.
    m.cylinder_y(
        cy1 + 7,
        cy1 + 11,
        (cx0 + 8) as f32,
        (cz0 + 10) as f32,
        3.5,
        amber,
    );
    // Steering column + wheel.
    m.line([CX as f32, 64.0, 82.0], [CX as f32, 88.0, 74.0], 1.0, black);
    for k in 0..28 {
        let a = k as f32 / 28.0 * std::f32::consts::TAU;
        let (s, c) = a.sin_cos();
        m.set(CX + (c * 9.0) as i32, 89, 74 + (s * 8.0) as i32, black);
        m.set(CX + (c * 9.0) as i32, 90, 74 + (s * 8.0) as i32, black);
    }
    m.cylinder_x(CX - 3, CX + 3, 30.0, 16.0, 2.5, steel_light);
    m.line([CX as f32, 50.0, 24.0], [CX as f32, 40.0, 4.0], 1.4, steel);
    m.fill([CX - 10, 12, 18], [20, 10, 2], white);
    // Swinging drawbar under the PTO with a pin at the hitch point, and a
    // pick-up hitch hook frame above it.
    m.fill([CX - 5, 18, -1], [10, 4, 26], steel);
    m.cylinder_y(17, 27, HITCH_GRID[0], HITCH_GRID[2] + 1.0, 2.0, steel_light);
    m.fill([CX - 12, 22, 20], [24, 14, 4], black);
    (m, wheel_parts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::build_mesh;

    #[test]
    fn tractor_builds_a_reasonable_mesh() {
        let m = tractor_model();
        assert!(m.filled_count() > 100_000, "{} cells", m.filled_count());
        let mesh = build_mesh(&m);
        assert!(
            mesh.indices.len() < 3_000_000,
            "{} indices",
            mesh.indices.len()
        );
        assert!(mesh.opaque_indices > 0 && (mesh.opaque_indices as usize) < mesh.indices.len());
        // Wheels touch the ground at the pivot height.
        let lowest = mesh
            .vertices
            .iter()
            .map(|v| v.pos[1])
            .fold(f32::MAX, f32::min);
        assert!(lowest.abs() < 1.01, "lowest vertex {lowest}");
    }
}
