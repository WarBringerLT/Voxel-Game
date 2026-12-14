//! The starter combine harvester: voxel model, drive spec, 5 m header,
//! grain tank and unloading auger.
//!
//! Same scale as the tractors (1 cell = 1 inch) and the same drive sim,
//! with rear-wheel steering like a real combine. Everything is authored in
//! the vehicle frame (x right, y up, z forward) with the origin at the
//! rear-axle centre on the ground.
//!
//! The harvester knows nothing about fields. The game passes a closure to
//! [`Harvester::harvest`] that cuts the swept header bar and returns litres,
//! and adds what [`Harvester::unload`] returns to the trailer.

use std::f32::consts::{FRAC_PI_2, TAU};

use glam::{Mat4, Vec3};
use voxel_bricks::VoxelPos;
use voxel_player::SolidWorld;

use crate::articulated::{Articulated, Motion, Part, PoseInput};
use crate::collide::YawBox;
use crate::draw::{MeshId, VehicleInstance, articulated_instances};
use crate::implements::{ImplementKind, ImplementState, TRAILER_HALF};
use crate::model::{Mat, Material, VoxelModel};
use crate::sim::{DriveInput, DriveSpec, TowLoad, VehicleState};

/// UI / catalog name.
pub const HARVESTER_NAME: &str = "Harvester";
/// Grain tank capacity (litres).
pub const HARVESTER_TANK_L: f32 = 5000.0;
/// Auger pour rate (litres per second).
pub const HARVESTER_UNLOAD_LPS: f32 = 100.0;
/// Speed cap with the header running (km/h).
pub const HARVESTER_CUT_KMH: f32 = 8.0;

/// Seconds for the auger to swing fully out or back.
const AUGER_SECS: f32 = 2.5;
/// Reel speed (radians per second); the trough auger turns three times that.
const REEL_RAD_S: f32 = 4.0;

const WHEELBASE: f32 = 130.0;
const REAR_R: f32 = 22.0;
const FRONT_R: f32 = 36.0;
/// Half header width (cubes): 198 cubes ≈ 5.03 m.
const HEADER_HALF: i32 = 99;
/// Cutter bar position along z.
const KNIFE_Z: f32 = 200.0;
/// Auger pivot on the grain tank and the open spout mouth.
const AUGER_PIVOT: [f32; 3] = [-46.0, 112.0, 40.0];
const SPOUT: [f32; 3] = [-152.0, 96.0, 40.0];
/// How far the grain surface rises from empty to full (cubes).
const GRAIN_RISE: f32 = 32.0;

/// Drive characteristics of the harvester.
pub fn harvester_spec() -> DriveSpec {
    DriveSpec {
        wheelbase: WHEELBASE,
        rear_track: 92.0,
        front_track: 116.0,
        half_width: 62.0,
        rear_overhang: 28.0,
        // Body only: the header is collided and boxed separately.
        front_overhang: 172.0,
        height: 132.0,
        max_forward_ms: 6.9, // 25 km/h
        max_reverse_ms: 2.8, // 10 km/h
        accel_ms2: 1.4,
        gentle_brake_ms2: 2.0,
        hard_brake_ms2: 5.5,
        rolling_ms2: 0.35,
        engine_brake_ms2: 0.9,
        max_steer_rad: 0.55,
        steer_rate_rad_s: 1.1,
        fuel_capacity_l: 400.0,
        fuel_idle_lph: 5.0,
        fuel_full_lph: 40.0,
        idle_rpm: 850.0,
        max_rpm: 2100.0,
        mass_kg: 9500.0,
        max_step: 14.0,
        seat_eye: [0.0, 116.0, 134.0],
        exit_offset: [-100.0, 0.0, 90.0],
    }
}

/// Live state of one harvester.
#[derive(Debug, Clone, PartialEq)]
pub struct Harvester {
    pub state: VehicleState,
    /// Grain in the tank (litres).
    pub tank_l: f32,
    /// Header switched on; it spins while the engine also runs.
    pub header_on: bool,
    /// Auger position: 0 = folded back, 1 = out over the left side.
    pub auger: f32,
    /// Where the auger is heading.
    pub auger_target: f32,
    /// Reel rotation (radians).
    reel: f32,
    last_bar: Option<[[f32; 2]; 2]>,
}

impl Harvester {
    /// A parked harvester: engine off, tank empty, auger folded. Restore a
    /// save by setting `tank_l` and `state.fuel_l` afterwards.
    pub fn parked(pos: [f32; 3], yaw: f32) -> Self {
        Self {
            state: VehicleState::parked(&harvester_spec(), pos, yaw),
            tank_l: 0.0,
            header_on: false,
            auger: 0.0,
            auger_target: 0.0,
            reel: 0.0,
            last_bar: None,
        }
    }

    /// The header is spinning (and cuts when driven forward).
    pub fn header_running(&self) -> bool {
        self.header_on && self.state.engine_on
    }

    pub fn toggle_header(&mut self) {
        self.header_on = !self.header_on;
    }

    /// Opens or closes the unloading auger.
    pub fn toggle_auger(&mut self) {
        self.auger_target = if self.auger_target > 0.5 { 0.0 } else { 1.0 };
    }

    pub fn auger_open(&self) -> bool {
        self.auger >= 0.999
    }

    /// Room left in the grain tank (litres).
    pub fn tank_room_l(&self) -> f32 {
        (HARVESTER_TANK_L - self.tank_l).max(0.0)
    }

    /// Advances one fixed tick: drive, header spin and auger swing.
    pub fn step(&mut self, input: &DriveInput, dt: f32, world: &impl SolidWorld) {
        let spec = harvester_spec();
        let load = if self.header_on {
            TowLoad {
                mass_kg: 0.0,
                max_speed_ms: HARVESTER_CUT_KMH / 3.6,
                draft_ms2: 0.2,
            }
        } else {
            TowLoad::NONE
        };
        let before = self.state.clone();
        self.state.step_towing(&spec, input, dt, world, &load);

        // The shared sim pivots about the rear axle (front steer). Shift so
        // the front axle tracks instead and the tail swings: rear steer.
        let [ox, oz] = before.forward_xz();
        let [nx, nz] = self.state.forward_xz();
        self.state.pos[0] += spec.wheelbase * (ox - nx);
        self.state.pos[2] += spec.wheelbase * (oz - nz);

        let blocked = self.state.body_hits(&spec, world) > before.body_hits(&spec, world)
            || header_hits(&self.state, world) > header_hits(&before, world);
        if blocked {
            let (fuel_l, engine_on, rpm) =
                (self.state.fuel_l, self.state.engine_on, self.state.rpm);
            self.state = VehicleState {
                fuel_l,
                engine_on,
                rpm,
                speed: 0.0,
                bumped: true,
                ..before
            };
        }

        if self.header_running() {
            self.reel = (self.reel + REEL_RAD_S * dt).rem_euclid(TAU);
        }
        let swing = dt / AUGER_SECS;
        if self.auger < self.auger_target {
            self.auger = (self.auger + swing).min(self.auger_target);
        } else {
            self.auger = (self.auger - swing).max(self.auger_target);
        }
    }

    /// Cutter bar ends (world XZ), left then right.
    pub fn header_bar(&self) -> [[f32; 2]; 2] {
        let half = HEADER_HALF as f32;
        let a = self.state.to_world([-half, 0.0, KNIFE_Z]);
        let b = self.state.to_world([half, 0.0, KNIFE_Z]);
        [[a[0], a[2]], [b[0], b[2]]]
    }

    /// Call once per tick after [`Self::step`]. While the header runs, the
    /// machine rolls forward and the tank has room, calls
    /// `cut(previous_bar, bar, heading_yaw, room_l)`, which harvests the
    /// swept ground and returns the litres taken. Returns the litres added
    /// to the tank.
    pub fn harvest(
        &mut self,
        cut: impl FnOnce([[f32; 2]; 2], [[f32; 2]; 2], f32, f32) -> f32,
    ) -> f32 {
        let room = self.tank_room_l();
        if !self.header_running() || self.state.speed <= 0.05 || room <= 0.0 {
            self.last_bar = None;
            return 0.0;
        }
        let bar = self.header_bar();
        let added = match self.last_bar.replace(bar) {
            Some(last) => cut(last, bar, self.state.yaw, room).clamp(0.0, room),
            None => 0.0,
        };
        self.tank_l += added;
        added
    }

    /// Spout mouth in world space with the auger fully open.
    pub fn spout_world(&self) -> [f32; 3] {
        self.state.to_world(SPOUT)
    }

    /// True when the open spout position is above `trailer`'s box.
    pub fn spout_over(&self, trailer: &ImplementState) -> bool {
        if trailer.kind != ImplementKind::GrassTrailer {
            return false;
        }
        let p = trailer
            .matrix()
            .inverse()
            .transform_point3(Vec3::from(self.spout_world()));
        p.x.abs() <= (TRAILER_HALF - 3) as f32
            && (-74.0..=68.0).contains(&p.z)
            && (60.0..=150.0).contains(&p.y)
    }

    /// Pours into `trailer` (with `room_l` litres free) for one tick.
    /// Needs the engine running, the auger open and the spout over the box.
    /// Returns the litres moved out of the tank; the caller adds them to the
    /// trailer.
    pub fn unload(&mut self, trailer: &ImplementState, room_l: f32, dt: f32) -> f32 {
        if !self.state.engine_on || !self.auger_open() || !self.spout_over(trailer) {
            return 0.0;
        }
        let moved = (HARVESTER_UNLOAD_LPS * dt)
            .min(self.tank_l)
            .min(room_l)
            .max(0.0);
        self.tank_l -= moved;
        moved
    }

    /// True when a player at `eye` looking along `dir` is within `reach`.
    pub fn in_reach(&self, eye: [f32; 3], dir: [f32; 3], reach: f32) -> bool {
        self.state
            .ray_hit(&harvester_spec(), eye, dir, reach)
            .is_some()
    }

    /// Player collision boxes: rear body, front body with cab, header and
    /// auger tube.
    pub fn boxes(&self) -> [YawBox; 4] {
        let [fx, fz] = self.state.forward_xz();
        let p = self.state.pos;
        let boxed = |x: [f32; 2], y: [f32; 2], z: [f32; 2]| {
            let (cx, cz) = ((x[0] + x[1]) * 0.5, (z[0] + z[1]) * 0.5);
            YawBox {
                center: [p[0] + fz * cx + fx * cz, p[2] - fx * cx + fz * cz],
                fwd: [fx, fz],
                right: [fz, -fx],
                half: [(x[1] - x[0]) * 0.5, (z[1] - z[0]) * 0.5],
                y0: p[1] + y[0],
                y1: p[1] + y[1],
            }
        };
        let half = HEADER_HALF as f32;
        let auger = if self.auger > 0.5 {
            boxed([-157.0, -46.0], [96.0, 118.0], [34.0, 46.0])
        } else {
            boxed([-52.0, -40.0], [96.0, 118.0], [-70.0, 46.0])
        };
        [
            boxed([-54.0, 54.0], [0.0, 126.0], [-28.0, 94.0]),
            boxed([-70.0, 70.0], [0.0, 132.0], [94.0, 170.0]),
            boxed([-half, half], [0.0, 48.0], [170.0, 208.0]),
            auger,
        ]
    }

    /// Pose for drawing: `fold` swings the auger, rear wheels counter-steer.
    fn pose(&self) -> PoseInput {
        PoseInput {
            fold: self.auger,
            rolled: self.state.rolled,
            steer: -self.state.steer,
        }
    }

    /// Per part: drive-frame matrix, with the reel, trough auger and grain
    /// level applied. `parts` comes from [`harvester_parts`].
    pub fn part_matrices(&self, parts: &Articulated) -> Vec<Mat4> {
        let mut out = parts.part_matrices(self.pose());
        for (m, part) in out.iter_mut().zip(&parts.parts) {
            *m *= self.extra(part.name);
        }
        out
    }

    fn extra(&self, part: &str) -> Mat4 {
        match part {
            "reel" => Mat4::from_rotation_x(self.reel),
            "trough_auger" => Mat4::from_rotation_x(self.reel * 3.0),
            "grain" => {
                let fill = (self.tank_l / HARVESTER_TANK_L).clamp(0.0, 1.0);
                Mat4::from_translation(Vec3::new(0.0, fill * GRAIN_RISE, 0.0))
            }
            _ => Mat4::IDENTITY,
        }
    }

    /// Draw instances; `meshes` come from `VehicleDrawer::add_articulated`
    /// on the same `parts`.
    pub fn instances(
        &self,
        parts: &Articulated,
        meshes: &[MeshId],
        lamps_on: bool,
        beacon_phase: f32,
    ) -> Vec<VehicleInstance> {
        let world = Mat4::from_cols_array_2d(&self.state.model_matrix());
        let mut out =
            articulated_instances(parts, meshes, world, self.pose(), lamps_on, beacon_phase);
        for (instance, part) in out.iter_mut().zip(&parts.parts) {
            let m = Mat4::from_cols_array_2d(&instance.model) * self.extra(part.name);
            instance.model = m.to_cols_array_2d();
        }
        out
    }
}

/// Header sample points inside solid cubes (the header is wider than the
/// body the drive sim tests).
fn header_hits(state: &VehicleState, world: &impl SolidWorld) -> usize {
    let mut hits = 0;
    for k in 0..8 {
        let x = -98.0 + k as f32 * 28.0;
        for y in [24.0, 40.0] {
            for z in [172.0, 206.0] {
                let w = state.to_world([x, y, z]);
                let cell = VoxelPos::new(
                    w[0].floor() as i32,
                    w[1].floor() as i32,
                    w[2].floor() as i32,
                );
                hits += usize::from(world.is_solid_at(cell));
            }
        }
    }
    hits
}

// ---------------------------------------------------------------------------
// Model
// ---------------------------------------------------------------------------

struct Paint {
    red: Mat,
    red_dark: Mat,
    white: Mat,
    black: Mat,
    tyre: Mat,
    rim: Mat,
    steel: Mat,
    polished: Mat,
    glass: Mat,
    seat: Mat,
    yellow: Mat,
    grain: Mat,
    head: Mat,
    tail: Mat,
    amber: Mat,
}

fn palette() -> (VoxelModel, Paint) {
    let mut m = VoxelModel::new([1, 1, 1], [0.0; 3]);
    let paint = Paint {
        red: m.material(Material::paint([196, 22, 18], 0.55)),
        red_dark: m.material(Material::paint([142, 14, 12], 0.4)),
        white: m.material(Material::paint([236, 234, 226], 0.3)),
        black: m.material(Material::opaque([24, 24, 26])),
        tyre: m.material(Material::opaque([30, 30, 32])),
        rim: m.material(Material::paint([176, 30, 22], 0.5)),
        steel: m.material(Material::paint([88, 90, 96], 0.3)),
        polished: m.material(Material::paint([150, 154, 160], 0.5)),
        glass: m.material(Material::glass([150, 190, 210])),
        seat: m.material(Material::opaque([48, 46, 44])),
        yellow: m.material(Material::paint([240, 210, 60], 0.3)),
        grain: m.material(Material::opaque([214, 172, 72])),
        head: m.material(Material::lamp([255, 244, 214])),
        tail: m.material(Material::lamp([235, 30, 24])),
        amber: m.material(Material::lamp([255, 150, 20])),
    };
    (m, paint)
}

/// The harvester as parts: body, grain surface, header, reel, trough auger,
/// unloading auger and four wheels (the rear pair steers).
pub fn harvester_parts() -> Articulated {
    let (pal, p) = palette();
    let grid = |min, max, hinge| VoxelModel::framed(min, max, hinge).with_palette(&pal);
    let mut a = Articulated::default();

    let mut body = grid([-50, 0, -28], [50, 137, 178], [0.0; 3]);
    paint_body(&mut body, &p);
    let body = a.push(Part::new("body", body, [0.0; 3]).shadow());

    // Flat grain surface, hidden inside the body when the tank is empty.
    let mut grain = grid([-38, 87, 32], [38, 92, 94], [0.0, 90.0, 62.0]);
    grain.block([-37, 88, 33], [36, 90, 92], p.grain);
    a.push(Part::new("grain", grain, [0.0, 90.0, 62.0]).child_of(body));

    let mut header = grid([-100, 0, 168], [100, 50, 208], [0.0, 6.0, 174.0]);
    paint_header(&mut header, &p);
    let header = a.push(
        Part::new("header", header, [0.0, 6.0, 174.0])
            .child_of(body)
            .shadow(),
    );

    let hinge = [0.0, 17.0, 182.0];
    let mut trough = grid([-97, 6, 172], [97, 29, 193], hinge);
    trough.cylinder_x(-95, 95, 17.0, 182.0, 4.0, p.steel);
    for x in -95..95 {
        // Flights of opposite hand feed the crop to the centre.
        let turn = (x as f32 + 0.5).abs() * 0.35;
        for r in 4..=8 {
            for w in -1..=1 {
                let (s, c) = (turn + w as f32 * 0.12).sin_cos();
                let y = (17.0 + s * r as f32).floor() as i32;
                let z = (182.0 + c * r as f32).floor() as i32;
                trough.set(x, y, z, p.polished);
            }
        }
    }
    a.push(Part::new("trough_auger", trough, hinge).child_of(header));

    let hinge = [0.0, 36.0, 194.0];
    let mut reel = grid([-97, 18, 176], [97, 54, 212], hinge);
    reel.cylinder_x(-96, 96, 36.0, 194.0, 2.0, p.steel);
    for k in 0..5 {
        let (s, c) = (k as f32 / 5.0 * TAU).sin_cos();
        let (y, z) = (36.0 + 12.0 * s, 194.0 + 12.0 * c);
        let (yi, zi) = (y.floor() as i32, z.floor() as i32);
        reel.block([-95, yi, zi], [94, yi + 1, zi + 1], p.yellow);
        for x in [-95, -48, -1, 47, 94] {
            let x = x as f32 + 0.5;
            reel.line([x, 36.0, 194.0], [x, y, z], 0.8, p.black);
        }
    }
    a.push(Part::new("reel", reel, hinge).child_of(header));

    let mut tube = grid([-160, 94, 32], [-38, 120, 48], AUGER_PIVOT);
    tube.cylinder_x(-156, -44, 112.0, 40.0, 6.0, p.red);
    tube.cylinder_x(-100, -96, 112.0, 40.0, 7.0, p.black);
    tube.block([-157, 96, 35], [-148, 116, 44], p.black);
    a.push(
        Part::new("unload_auger", tube, AUGER_PIVOT)
            .child_of(body)
            .stage(
                Motion::RotY {
                    closed: -FRAC_PI_2,
                    open: 0.0,
                },
                0.0,
                1.0,
            ),
    );

    for (name, x0, x1, z, r, left, steers) in [
        ("front_left", -70, -46, WHEELBASE, FRONT_R, true, false),
        ("front_right", 46, 70, WHEELBASE, FRONT_R, false, false),
        ("rear_left", -54, -38, 0.0, REAR_R, true, true),
        ("rear_right", 38, 54, 0.0, REAR_R, false, true),
    ] {
        let hinge = [(x0 + x1) as f32 * 0.5, r, z];
        let ri = r as i32 + 2;
        let mut w = grid(
            [x0 - 1, 0, z as i32 - ri],
            [x1 + 1, 2 * ri, z as i32 + ri],
            hinge,
        );
        paint_wheel(&mut w, &p, x0, x1, r, z, left);
        let mut part = Part::new(name, w, hinge).child_of(body).wheel(r);
        if steers {
            part = part.steering();
        }
        a.push(part);
    }
    a
}

/// Lugged tyre with a red rim (axle along X), resting on y = 0.
fn paint_wheel(m: &mut VoxelModel, p: &Paint, x0: i32, x1: i32, r: f32, z: f32, left: bool) {
    m.cylinder_x(x0, x1, r, z, r - 1.5, p.tyre);
    // A multiple of four so one lug sits exactly on the ground.
    let lugs = (r * 0.9) as i32 / 4 * 4;
    for k in 0..lugs {
        let (s, c) = (k as f32 / lugs as f32 * TAU).sin_cos();
        let off = if k % 2 == 0 { 0 } else { (x1 - x0) / 3 };
        for x in x0 + off..x0 + off + (x1 - x0) * 2 / 3 {
            m.set(
                x,
                (r + s * (r - 0.5)) as i32,
                (z + c * (r - 0.5)) as i32,
                p.black,
            );
        }
    }
    let face = if left { x0 } else { x1 - 2 };
    m.cylinder_x(face, face + 2, r, z, r * 0.6, p.rim);
    m.cylinder_x(face, face + 2, r, z, r * 0.45, 0);
    m.cylinder_x(face + 2, face + 3, r, z, r * 0.45, p.red_dark);
    m.cylinder_x(face + 1, face + 3, r, z, r * 0.18, p.steel);
}

fn paint_body(m: &mut VoxelModel, p: &Paint) {
    // Left half (x < 0), mirrored below.
    m.block([-26, 24, -20], [-1, 45, 150], p.steel);
    m.cylinder_x(-46, 0, FRONT_R, WHEELBASE, 5.0, p.steel);
    m.cylinder_x(-38, 0, REAR_R, 0.0, 3.0, p.steel);
    // Threshing body, stripe, vents and the straw chute at the back.
    m.block([-40, 46, -24], [-1, 91, 112], p.red);
    m.block([-41, 70, -24], [-41, 74, 112], p.white);
    for z in (0..60).step_by(8) {
        m.block([-41, 52, z], [-41, 64, z + 3], p.black);
    }
    m.block([-32, 30, -27], [-1, 56, -25], p.black);
    m.block([-36, 80, -25], [-31, 86, -25], p.tail);
    // Grain tank: open box on top of the body.
    m.block([-40, 92, 30], [-38, 125, 95], p.red);
    m.block([-40, 92, 30], [-1, 125, 32], p.red);
    m.block([-40, 92, 93], [-1, 125, 95], p.red);
    m.block([-40, 126, 30], [-38, 126, 95], p.black);
    // Cab on a platform ahead of the tank.
    m.block([-24, 46, 112], [-1, 71, 140], p.red);
    m.block([-30, 72, 112], [-1, 76, 157], p.black);
    for z in [112, 155] {
        m.block([-30, 77, z], [-28, 127, z + 2], p.black);
    }
    m.block([-30, 77, 115], [-30, 127, 154], p.glass);
    m.block([-27, 77, 157], [-1, 127, 157], p.glass);
    m.block([-27, 96, 112], [-1, 127, 112], p.glass);
    m.block([-33, 128, 108], [-1, 129, 161], p.red);
    m.block([-32, 130, 109], [-1, 131, 160], p.white);
    m.block([-29, 128, 162], [-23, 130, 162], p.head);
    m.block([-8, 77, 122], [-1, 86, 134], p.seat);
    m.block([-8, 87, 120], [-1, 106, 123], p.seat);
    // Feeder house sloping down to the header.
    for z in 150..176 {
        let low = 44 - (z - 150) * 34 / 26;
        m.block([-18, low, z], [-1, low + 20, z], p.red_dark);
    }
    m.mirror_frame_x();

    // Ladder to the cab (left), exhaust (right), steering wheel, beacon and
    // the auger turret on the tank.
    for y in [28, 40, 52, 64] {
        m.block([-45, y, 116], [-31, y + 1, 128], p.polished);
    }
    m.cylinder_y(92, 134, 34.0, 4.0, 3.5, p.black);
    m.line([0.0, 77.0, 148.0], [0.0, 96.0, 140.0], 1.0, p.black);
    m.line([-7.0, 97.0, 140.0], [7.0, 97.0, 140.0], 0.8, p.black);
    m.cylinder_y(132, 136, 20.0, 116.0, 3.5, p.amber);
    m.block([-48, 92, 34], [-41, 118, 46], p.red_dark);
}

fn paint_header(m: &mut VoxelModel, p: &Paint) {
    let end = -HEADER_HALF;
    // Trough floor, back wall and end sheet (left half, mirrored).
    m.block([end, 6, 172], [-1, 7, 196], p.steel);
    m.block([end, 8, 170], [-1, 40, 172], p.red);
    m.block([end, 6, 170], [end + 2, 30, 198], p.red);
    // Pointed crop divider and the reel arm.
    let x = end as f32 + 1.5;
    m.line([x, 18.0, 196.0], [x, 8.0, 206.0], 1.2, p.yellow);
    m.line([x, 40.0, 171.0], [x, 36.0, 194.0], 1.2, p.black);
    // Cutter bar with teeth.
    m.block([end + 3, 5, 197], [-1, 6, 199], p.black);
    for x in (end + 4..-2).step_by(6) {
        m.block([x, 5, 200], [x + 1, 5, 202], p.polished);
    }
    m.mirror_frame_x();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::build_mesh;
    use voxel_bricks::{Aabb, VOXEL_SIZE_M};

    const DT: f32 = 1.0 / 60.0;

    /// Flat ground at y = 0, optionally with a wall ahead on the right that
    /// only the header is wide enough to hit.
    struct Flat {
        wall: bool,
    }

    impl SolidWorld for Flat {
        fn box_hits_solid(&self, aabb: Aabb) -> bool {
            aabb.min[1] < 0.0
        }

        fn is_solid_at(&self, p: VoxelPos) -> bool {
            p.y < 0 || (self.wall && p.x >= 80 && (240..250).contains(&p.z) && p.y < 60)
        }
    }

    const OPEN: Flat = Flat { wall: false };

    fn running() -> Harvester {
        let mut h = Harvester::parked([0.0; 3], 0.0);
        h.state.engine_on = true;
        h
    }

    fn forward() -> DriveInput {
        DriveInput {
            forward: true,
            ..DriveInput::default()
        }
    }

    #[test]
    fn model_meshes_with_a_five_metre_header_on_the_ground() {
        let parts = harvester_parts();
        let mut lowest = i32::MAX;
        for part in &parts.parts {
            let (lo, hi) = part.model.frame_bounds().expect("part has cells");
            lowest = lowest.min(lo[1]);
            assert!(!build_mesh(&part.model).indices.is_empty(), "{}", part.name);
            if part.name == "header" {
                let width = (hi[0] - lo[0]) as f32 * VOXEL_SIZE_M;
                assert!((width - 5.0).abs() < 0.1, "header {width} m");
            }
        }
        assert_eq!(lowest, 0);
    }

    #[test]
    fn auger_swings_from_the_back_to_the_left() {
        let parts = harvester_parts();
        let i = parts
            .parts
            .iter()
            .position(|p| p.name == "unload_auger")
            .expect("auger");
        let mut h = running();
        let folded = parts.posed_point(i, SPOUT, h.pose());
        assert!((folded[0] - AUGER_PIVOT[0]).abs() < 0.1 && folded[2] < -60.0);
        h.toggle_auger();
        for _ in 0..200 {
            h.step(&DriveInput::default(), DT, &OPEN);
        }
        assert!(h.auger_open());
        let open = parts.posed_point(i, SPOUT, h.pose());
        assert!((open[0] - SPOUT[0]).abs() < 0.1 && (open[2] - SPOUT[2]).abs() < 0.1);
    }

    #[test]
    fn cuts_only_with_the_header_running_and_stops_at_a_full_tank() {
        let mut h = running();
        for _ in 0..60 {
            h.step(&forward(), DT, &OPEN);
            assert_eq!(h.harvest(|_, _, _, _| 10.0), 0.0);
        }
        h.toggle_header();
        for _ in 0..60 {
            h.step(&forward(), DT, &OPEN);
            h.harvest(|_, _, _, _| 10.0);
        }
        assert!(h.tank_l > 0.0);
        h.step(&forward(), DT, &OPEN);
        h.harvest(|_, _, _, _| 1.0e9);
        assert_eq!(h.tank_l, HARVESTER_TANK_L);
        h.step(&forward(), DT, &OPEN);
        assert_eq!(h.harvest(|_, _, _, _| panic!("tank is full")), 0.0);
    }

    #[test]
    fn unloads_into_a_trailer_under_the_open_spout() {
        let mut h = running();
        h.tank_l = 150.0;
        let under =
            ImplementState::parked(ImplementKind::GrassTrailer, [SPOUT[0], 0.0, SPOUT[2]], 0.0);
        let away = ImplementState::parked(ImplementKind::GrassTrailer, [300.0, 0.0, 0.0], 0.0);
        assert_eq!(h.unload(&under, 3500.0, 1.0), 0.0, "auger still folded");
        h.toggle_auger();
        for _ in 0..200 {
            h.step(&DriveInput::default(), DT, &OPEN);
        }
        assert_eq!(h.unload(&away, 3500.0, 1.0), 0.0);
        assert_eq!(h.unload(&under, 3500.0, 1.0), HARVESTER_UNLOAD_LPS);
        assert_eq!(h.unload(&under, 20.0, 1.0), 20.0);
        assert_eq!(h.unload(&under, 3500.0, 1.0), 30.0);
        assert_eq!(h.tank_l, 0.0);
    }

    #[test]
    fn rear_steer_swings_the_tail_out() {
        let mut h = running();
        let input = DriveInput {
            right: true,
            ..forward()
        };
        for _ in 0..90 {
            h.step(&input, DT, &OPEN);
        }
        assert!(h.state.yaw > 0.0, "turns right");
        assert!(h.state.pos[0] < 0.0, "tail goes left: {:?}", h.state.pos);
    }

    #[test]
    fn the_header_is_stopped_by_a_wall() {
        let mut h = running();
        let world = Flat { wall: true };
        let mut bumped = false;
        for _ in 0..240 {
            h.step(&forward(), DT, &world);
            bumped |= h.state.bumped;
        }
        assert!(bumped);
        assert!(h.state.pos[2] + 206.0 < 241.0, "{:?}", h.state.pos);
    }
}
