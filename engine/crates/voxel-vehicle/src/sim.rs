//! Drive simulation on the brick world.
//!
//! A kinematic bicycle model (rear-axle reference, steered front axle) is
//! accurate for a tractor at farm speeds and never tunnels or jitters the
//! way a rigid-body solver on inch cubes would. Every tick:
//!
//! 1. engine / pedals / steering update the forward speed and steer angle;
//! 2. the vehicle moves along its heading and turns `v / L · tan(steer)`;
//! 3. each wheel finds the ground under it, searching from where that wheel
//!    stood last tick with room to climb in proportion to the distance
//!    moved (slopes up to ~48° climb at any speed; a barn roof above never
//!    counts; a step too tall is a wall);
//! 4. the padded hull is tested against *obstacles*: solid cubes that rise
//!    abruptly (walls, trunks, fences). Ground that rises gently (a hill
//!    under the bumper) is terrain the wheels will climb, never a wall;
//!    flora (crops, grass, leaves) is driven through;
//! 5. pitch and roll follow the four contacts; the vehicle sticks to slopes,
//!    falls with gravity off ledges and lands;
//! 6. a vehicle that has sunk into the ground (fell through, or land was
//!    built round it) is lifted back on top and dropped a short way;
//! 7. fuel burns with load.
//!
//! Units: positions in cubes (1 inch), speeds in m/s, yaw like the player
//! (0 = +Z north, increasing toward +X east).

use voxel_bricks::{VOXEL_SIZE_M, VoxelPos};
use voxel_player::SolidWorld;

/// Fuel burns this many times faster than a real tractor so the gauge moves
/// within a play session (a full tank lasts roughly an hour of hard work).
pub const FUEL_GAME_SCALE: f32 = 6.0;

/// Padding of the collision hull around the vehicle footprint on all four
/// sides (cubes). One brick; tunable: larger keeps the tractor further from
/// fences and walls, smaller lets it squeeze through tighter gaps.
pub const HULL_PAD: f32 = 8.0;
/// Largest gap between neighbouring hull samples along the perimeter
/// (cubes), so a 3-4 cube fence rail cannot slip between two samples.
pub const HULL_SPACING: f32 = 3.0;
/// Vertical gap between hull sample rows (cubes).
const HULL_ROW_STEP: f32 = 10.0;
/// Tyre half width beyond the track centre line (cubes).
const TYRE_HALF_WIDTH: f32 = 5.0;
/// Tyre radius: how far a tyre sticks out past its axle (cubes).
const TYRE_RADIUS: f32 = 12.0;
/// Fraction of the impact speed given back as recoil.
pub const RESTITUTION: f32 = 0.3;
/// Smallest impact speed that bounces; slower taps just stop (m/s).
const BOUNCE_MIN_MS: f32 = 0.4;
/// Impacts above this speed recoil at least [`RECOIL_MIN_MS`] (m/s).
const BOUNCE_HARD_MS: f32 = 1.5;
/// Minimum recoil speed of a hard impact (m/s).
const RECOIL_MIN_MS: f32 = 0.6;
/// Fastest recoil (m/s).
const RECOIL_MAX_MS: f32 = 2.5;
/// How long pedals are ignored after an impact so the recoil plays (s).
const RECOIL_SECS: f32 = 0.35;
/// Largest depenetration push per tick (cubes).
const DEPEN_MAX: f32 = 1.5;
/// Steepest slope the wheels follow without treating it as a step: rise per
/// cube of travel (1.1 ≈ 48°). Gravity along the pitch still slows a
/// climb, so very steep hills stall a heavy train.
pub const MAX_GRADE: f32 = 1.1;
/// How far below a wheel the ground search looks before calling it a void
/// (cubes, ≈ 10 m). Below that the vehicle holds still (land not built yet).
const FALL_SCAN: f32 = 400.0;
/// Gravity (cubes/s²).
const GRAVITY: f32 = 9.81 / VOXEL_SIZE_M;
/// Ground this much lower than slope-following allows makes the vehicle
/// airborne (cubes).
const AIR_GAP: f32 = 4.0;
/// Landing faster than this bumps (and wears the vehicle): cubes/s,
/// ≈ 7.6 m/s, a drop of about 3 m. A rescue drop (1.2 m) stays below it.
const LAND_BUMP: f32 = 300.0;
/// A rescued vehicle is put this far above the ground and falls (cubes,
/// 6 bricks ≈ 1.2 m), so it can't sink straight back in. Tunable.
pub const RESCUE_LIFT: f32 = 48.0;
/// A contact point this deep in solid ground counts as buried (cubes).
const BURY_DEPTH: f32 = 6.0;
/// Inward distance of the terrain test next to a hull sample (cubes).
const INNER_D: f32 = 8.0;
/// Rescue search height above a buried vehicle (cubes, ≈ 30 m).
const RESCUE_SCAN: f32 = 1200.0;
/// Below this height a vehicle has fallen out of the world (cubes).
const WORLD_FLOOR_Y: f32 = -800.0;
/// Contact height not known yet (spawned, teleported).
const UNKNOWN_Y: f32 = f32::MIN;

/// Most of the slope pull (m/s²) a driven vehicle cancels under throttle:
/// about the pull of a 32° slope, the practical limit of a farm tractor.
const CLIMB_TRACTION_MS2: f32 = 3.1;

/// What a wheel finds under it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Probe {
    /// Ground top (cubes) inside the search window.
    Ground(f32),
    /// The column is solid above the climbable window: a wall, or a step
    /// too tall to climb.
    Wall,
    /// Nothing solid within the window below (a drop deeper than the scan,
    /// or land that is not built yet).
    Void,
}

/// Ground under `(x, z)` for a wheel standing at `from`: the highest solid
/// top between `from - down` and `from + up`.
pub fn probe_ground(
    world: &impl SolidWorld,
    x: f32,
    z: f32,
    from: f32,
    up: f32,
    down: f32,
) -> Probe {
    let (xi, zi) = (x.floor() as i32, z.floor() as i32);
    let top = (from + up).floor() as i32;
    if world.is_solid_at(VoxelPos::new(xi, top + 1, zi))
        && world.is_solid_at(VoxelPos::new(xi, top, zi))
    {
        return Probe::Wall;
    }
    let bottom = (from - down).floor() as i32;
    let mut y = top;
    while y >= bottom {
        if world.is_solid_at(VoxelPos::new(xi, y, zi)) {
            return Probe::Ground(y as f32 + 1.0);
        }
        y -= 1;
    }
    Probe::Void
}

/// Top of the solid run at `(x, z)` that contains height `y`: the first
/// height at or above `y` with two air cubes, searching up to `max_up`.
/// `y` itself when it is already in air.
pub fn surface_above(world: &impl SolidWorld, x: f32, z: f32, y: f32, max_up: f32) -> Option<f32> {
    let (xi, zi) = (x.floor() as i32, z.floor() as i32);
    let mut yi = y.floor() as i32;
    let end = (y + max_up).floor() as i32;
    while yi <= end {
        if !world.is_solid_at(VoxelPos::new(xi, yi, zi))
            && !world.is_solid_at(VoxelPos::new(xi, yi + 1, zi))
        {
            return Some(yi as f32);
        }
        yi += 1;
    }
    None
}

/// What a collision sample point meets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampleHit {
    /// Air (or flora).
    Free,
    /// Solid, but ground the wheels will climb: a gentle slope, or a bank no
    /// taller than this tick's climb.
    Terrain,
    /// A wall, trunk, fence rail, building: stops the vehicle.
    Obstacle,
    /// Solid only because it is past the invisible world-edge wall.
    Edge,
}

/// Terrain rules for classifying samples this tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TerrainTest {
    /// Ground plane (wheel contacts) under the sample, cubes;
    /// `f32::NEG_INFINITY` skips the bank rule.
    pub plane_y: f32,
    /// What the wheels climb this tick (cubes): banks whose top is no
    /// higher than this above the plane are ground, and slope ground may
    /// stand this far below the sample further in.
    pub climb: f32,
    /// How far in (toward the vehicle) the slope rule looks (cubes): more
    /// than the vehicle moved this tick, so a fast hit on a wall can't sink
    /// a sample past the test point.
    pub reach: f32,
}

/// Classifies world point `p` (see [`SampleHit`]). The common case (air)
/// costs one lookup; the bank, slope and world-edge tests run only for
/// samples already inside solid cubes.
///
/// - **Edge**: the column is past the world limits (invisible wall).
/// - **Bank**: the solid run at `p` ends no higher than `plane_y + climb`
///   (a raised track, kerb or field edge the wheels take this tick).
/// - **Slope**: `reach` cubes further in (unit `inward`, toward the
///   vehicle) ground still stands within `climb` below `p`. In front of a
///   wall, trunk or fence that point is air. `inward = [0, 0]` skips it.
pub fn classify_sample(
    world: &impl SolidWorld,
    p: [f32; 3],
    inward: [f32; 2],
    t: &TerrainTest,
) -> SampleHit {
    let (xi, yi, zi) = (
        p[0].floor() as i32,
        p[1].floor() as i32,
        p[2].floor() as i32,
    );
    if !world.is_solid_at(VoxelPos::new(xi, yi, zi)) {
        return SampleHit::Free;
    }
    if world.is_world_edge(xi, zi) {
        return SampleHit::Edge;
    }
    if t.plane_y.is_finite() {
        let limit = (t.plane_y + t.climb).floor() as i32;
        if yi <= limit {
            // Air somewhere up to one above the limit: a bank, not a wall.
            if (yi + 1..=limit + 1).any(|y| !world.is_solid_at(VoxelPos::new(xi, y, zi))) {
                return SampleHit::Terrain;
            }
        }
    }
    if inward == [0.0, 0.0] {
        return SampleHit::Obstacle;
    }
    let q = VoxelPos::new(
        (p[0] + inward[0] * t.reach).floor() as i32,
        (p[1] - t.climb).floor() as i32,
        (p[2] + inward[1] * t.reach).floor() as i32,
    );
    if world.is_solid_at(q) {
        SampleHit::Terrain
    } else {
        SampleHit::Obstacle
    }
}

/// What a blocked or rough tick ran into (set for one tick). The game wears
/// vehicles only for [`Impact::damages`] kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Impact {
    #[default]
    None,
    /// The body hit a wall, trunk, fence or building.
    Obstacle,
    /// A wheel met a step too tall to climb: the vehicle stops, no damage.
    Step,
    /// The invisible wall at the world edge: stops, no damage.
    WorldEdge,
    /// A hard landing after a drop.
    Landing,
}

impl Impact {
    /// Whether this kind of impact wears the machine.
    pub fn damages(self) -> bool {
        matches!(self, Self::Obstacle | Self::Landing)
    }
}

/// Result of placing the wheels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Contact {
    /// On the ground (or flying toward it).
    Ok,
    /// A wheel faces a wall / step too tall (`true`: the world edge).
    Wall(bool),
    /// No ground under any wheel within [`FALL_SCAN`]: hold still.
    Void,
}

/// Result of one hull scan.
#[derive(Debug, Default, Clone, Copy)]
struct HullScan {
    /// Samples in obstacles or past the world edge.
    hits: usize,
    /// Of those, past the world edge.
    edge: usize,
    sum_x: f32,
    sum_z: f32,
}

/// Padded hull in vehicle space: half width and rear / front z (cubes).
/// Encloses body, tyres and [`HULL_PAD`] on every side.
fn hull_extents(spec: &DriveSpec) -> (f32, f32, f32) {
    let wheels = (spec.rear_track.max(spec.front_track)) * 0.5 + TYRE_HALF_WIDTH;
    let hx = spec.half_width.max(wheels) + HULL_PAD;
    let z0 = -spec.rear_overhang.max(TYRE_RADIUS) - HULL_PAD;
    let z1 = spec.front_overhang.max(spec.wheelbase + TYRE_RADIUS) + HULL_PAD;
    (hx, z0, z1)
}

/// Static characteristics of a vehicle type (cubes / m/s / litres).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DriveSpec {
    /// Rear axle → front axle (cubes).
    pub wheelbase: f32,
    pub rear_track: f32,
    pub front_track: f32,
    /// Body half width without mirrors (cubes).
    pub half_width: f32,
    /// Body behind / in front of the rear axle (cubes).
    pub rear_overhang: f32,
    pub front_overhang: f32,
    pub height: f32,
    pub max_forward_ms: f32,
    pub max_reverse_ms: f32,
    pub accel_ms2: f32,
    /// `S` while rolling forward (and `W` while rolling back).
    pub gentle_brake_ms2: f32,
    /// Space.
    pub hard_brake_ms2: f32,
    pub rolling_ms2: f32,
    /// Extra drag with the engine running and no pedal.
    pub engine_brake_ms2: f32,
    pub max_steer_rad: f32,
    pub steer_rate_rad_s: f32,
    pub fuel_capacity_l: f32,
    pub fuel_idle_lph: f32,
    pub fuel_full_lph: f32,
    pub idle_rpm: f32,
    pub max_rpm: f32,
    /// Drive mass (kg).
    pub mass_kg: f32,
    /// Highest ground step a wheel climbs (cubes).
    pub max_step: f32,
    /// Driver eye relative to the rear-axle centre (x right, y up, z fwd).
    pub seat_eye: [f32; 3],
    /// Where the driver steps out (vehicle space).
    pub exit_offset: [f32; 3],
}

/// What a hitched implement asks of the tractor this tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TowLoad {
    /// Implement mass (kg): accelerating and braking are shared with it.
    pub mass_kg: f32,
    /// Speed cap while towing it in its current state (m/s).
    pub max_speed_ms: f32,
    /// Soil drag while it works (m/s² at speed), 0 when not working.
    pub draft_ms2: f32,
}

impl TowLoad {
    pub const NONE: Self = Self {
        mass_kg: 0.0,
        max_speed_ms: f32::MAX,
        draft_ms2: 0.0,
    };

    /// Front and rear attachments on the same tractor.
    pub fn combine(self, other: Self) -> Self {
        Self {
            mass_kg: self.mass_kg + other.mass_kg,
            max_speed_ms: self.max_speed_ms.min(other.max_speed_ms),
            draft_ms2: self.draft_ms2 + other.draft_ms2,
        }
    }
}

impl Default for TowLoad {
    fn default() -> Self {
        Self::NONE
    }
}

/// Pedals and wheel for one tick.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct DriveInput {
    /// `W`: throttle forward (gentle brake while rolling back).
    pub forward: bool,
    /// `S`: gentle brake, then reverse once stopped.
    pub back: bool,
    pub left: bool,
    pub right: bool,
    /// Space: hard brake.
    pub brake: bool,
    /// `E` edge: start / stop the engine.
    pub toggle_engine: bool,
    /// Analog accelerator 0..1 (pedal, trigger). `None` = keys, full
    /// throttle. With neither direction key held, accelerates forward.
    pub pedal: Option<f32>,
    /// Proportional brake 0..1, independent of the digital parking brake.
    pub analog_brake: f32,
    /// Analog steering -1 (left) .. 1 (right). `None` = `left`/`right`.
    pub wheel: Option<f32>,
}

/// Which way the drive is engaged (shown on the HUD).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gear {
    Neutral,
    Forward,
    Reverse,
}

impl Gear {
    pub fn label(self) -> &'static str {
        match self {
            Self::Neutral => "N",
            Self::Forward => "F",
            Self::Reverse => "R",
        }
    }
}

/// Live state of one vehicle.
#[derive(Debug, Clone, PartialEq)]
pub struct VehicleState {
    /// Rear-axle centre on the ground (cubes).
    pub pos: [f32; 3],
    pub yaw: f32,
    /// Nose-up positive.
    pub pitch: f32,
    /// Right side down positive.
    pub roll: f32,
    /// Signed speed along the heading (m/s).
    pub speed: f32,
    pub steer: f32,
    pub engine_on: bool,
    pub rpm: f32,
    pub fuel_l: f32,
    /// Game-scale litres burned per hour at the present load; 0 when the
    /// engine is off. Feeds the HUD fuel-efficiency readout.
    pub fuel_lph: f32,
    pub gear: Gear,
    /// Set for one tick when the body hit something.
    pub bumped: bool,
    /// Accumulated wheel rotation (radians) for wheel animation / HUD.
    pub odometer_m: f32,
    /// Signed distance rolled (cubes) — wheel spin.
    pub rolled: f32,
    /// Speed (m/s) of the last impact; set for one tick like `bumped`.
    pub last_impact_ms: f32,
    /// Seconds of recoil left, during which pedals do not fight it.
    pub recoil_s: f32,
    /// Hull samples inside solids at the last move (0 = free).
    pub hull_hits: u32,
    /// Wear state 0..1 (1 = new); the game wears and repairs it.
    pub condition: f32,
    /// Vertical speed while airborne (cubes/s, up positive).
    pub vel_y: f32,
    /// Off the ground (driven off a ledge, or dropped after a rescue).
    pub airborne: bool,
    /// Ground height under each wheel last tick (rear L, rear R, front L,
    /// front R); the next search starts there.
    pub wheel_y: [f32; 4],
    /// Set for one tick when the vehicle was lifted out of the ground.
    pub rescued: bool,
    /// What this tick's block or landing was (one tick, like `bumped`).
    pub impact: Impact,
}

impl VehicleState {
    pub fn parked(spec: &DriveSpec, pos: [f32; 3], yaw: f32) -> Self {
        Self {
            pos,
            yaw,
            pitch: 0.0,
            roll: 0.0,
            speed: 0.0,
            steer: 0.0,
            engine_on: false,
            rpm: 0.0,
            fuel_l: spec.fuel_capacity_l * 0.75,
            fuel_lph: 0.0,
            gear: Gear::Neutral,
            bumped: false,
            odometer_m: 0.0,
            rolled: 0.0,
            last_impact_ms: 0.0,
            recoil_s: 0.0,
            hull_hits: 0,
            condition: 1.0,
            vel_y: 0.0,
            airborne: false,
            wheel_y: [UNKNOWN_Y; 4],
            rescued: false,
            impact: Impact::None,
        }
    }

    /// Forgets where the wheels stood (call after moving the vehicle by
    /// hand: teleport, spawn, load): the next tick searches from the pose.
    pub fn reset_contacts(&mut self) {
        self.wheel_y = [UNKNOWN_Y; 4];
        self.vel_y = 0.0;
        self.airborne = false;
        self.hull_hits = 0;
    }

    pub fn speed_kmh(&self) -> f32 {
        self.speed * 3.6
    }

    /// Unit heading (x, z).
    pub fn forward_xz(&self) -> [f32; 2] {
        let (s, c) = self.yaw.sin_cos();
        [s, c]
    }

    /// Vehicle space (x right, y up, z forward; rear-axle origin) → world.
    pub fn to_world(&self, local: [f32; 3]) -> [f32; 3] {
        let b = self.basis();
        [
            self.pos[0] + b[0][0] * local[0] + b[1][0] * local[1] + b[2][0] * local[2],
            self.pos[1] + b[0][1] * local[0] + b[1][1] * local[1] + b[2][1] * local[2],
            self.pos[2] + b[0][2] * local[0] + b[1][2] * local[1] + b[2][2] * local[2],
        ]
    }

    /// World → vehicle space (inverse of [`Self::to_world`]).
    pub fn to_local(&self, world: [f32; 3]) -> [f32; 3] {
        let b = self.basis();
        let d = [
            world[0] - self.pos[0],
            world[1] - self.pos[1],
            world[2] - self.pos[2],
        ];
        let dot = |a: [f32; 3]| a[0] * d[0] + a[1] * d[1] + a[2] * d[2];
        [dot(b[0]), dot(b[1]), dot(b[2])]
    }

    /// Orthonormal `[right, up, forward]` with yaw, pitch and roll.
    pub fn basis(&self) -> [[f32; 3]; 3] {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        let (sr, cr) = self.roll.sin_cos();
        // Heading-only frame, then pitch about right, roll about forward.
        let f0 = [sy, 0.0, cy];
        let r0 = [cy, 0.0, -sy];
        let up0 = [0.0, 1.0, 0.0];
        let fwd = [f0[0] * cp + up0[0] * sp, sp, f0[2] * cp];
        let up1 = [-f0[0] * sp, cp, -f0[2] * sp];
        let right = [
            r0[0] * cr - up1[0] * sr,
            r0[1] * cr - up1[1] * sr,
            r0[2] * cr - up1[2] * sr,
        ];
        let up = [
            up1[0] * cr + r0[0] * sr,
            up1[1] * cr + r0[1] * sr,
            up1[2] * cr + r0[2] * sr,
        ];
        [right, up, fwd]
    }

    /// Column-major 4×4 model matrix (vehicle space → world).
    pub fn model_matrix(&self) -> [[f32; 4]; 4] {
        let [r, u, f] = self.basis();
        [
            [r[0], r[1], r[2], 0.0],
            [u[0], u[1], u[2], 0.0],
            [f[0], f[1], f[2], 0.0],
            [self.pos[0], self.pos[1], self.pos[2], 1.0],
        ]
    }

    /// Fuel left as 0..1.
    pub fn fuel_fraction(&self, spec: &DriveSpec) -> f32 {
        (self.fuel_l / spec.fuel_capacity_l).clamp(0.0, 1.0)
    }

    /// Tank litres drained per km at the present speed and load; 0 when
    /// the engine is off or the vehicle is standing.
    pub fn litres_per_km(&self) -> f32 {
        let kmh = self.speed.abs() * 3.6;
        if !self.engine_on || kmh < 1.0 {
            0.0
        } else {
            self.fuel_lph / kmh
        }
    }

    /// Advances one fixed tick with nothing hitched.
    pub fn step(&mut self, spec: &DriveSpec, input: &DriveInput, dt: f32, world: &impl SolidWorld) {
        self.step_towing(spec, input, dt, world, &TowLoad::NONE);
    }

    /// Advances one fixed tick towing `load`: heavier is slower to speed
    /// up and to stop, capped at the implement's speed, dragged by soil
    /// while it works.
    pub fn step_towing(
        &mut self,
        spec: &DriveSpec,
        input: &DriveInput,
        dt: f32,
        world: &impl SolidWorld,
        load: &TowLoad,
    ) {
        let share = spec.mass_kg / (spec.mass_kg + load.mass_kg.max(0.0));
        let max_fwd = spec.max_forward_ms.min(load.max_speed_ms);
        let max_rev = spec.max_reverse_ms.min(load.max_speed_ms);
        let accel = spec.accel_ms2 * share;
        // Tractor brakes stop the train; extra mass lengthens it less.
        let brake_k = share.sqrt();
        self.bumped = false;
        self.last_impact_ms = 0.0;
        self.impact = Impact::None;
        let recoiling = self.recoil_s > 0.0;
        self.recoil_s = (self.recoil_s - dt).max(0.0);
        if input.toggle_engine {
            if self.engine_on {
                self.engine_on = false;
            } else if self.fuel_l > 0.0 {
                self.engine_on = true;
                self.rpm = spec.idle_rpm * 0.6;
            }
        }

        // --- pedals -------------------------------------------------------
        let v = self.speed;
        let toward_zero = |v: f32, rate: f32| {
            if v > 0.0 {
                (v - rate * dt).max(0.0)
            } else {
                (v + rate * dt).min(0.0)
            }
        };
        let mut throttle = 0.0f32;
        let pedal = input.pedal.map_or(1.0, |p| p.clamp(0.0, 1.0));
        let mut speed = v;
        let analog_brake = input.analog_brake.clamp(0.0, 1.0);
        let forward = input.forward || (!input.back && input.pedal.is_some_and(|p| p > 0.0));
        if input.brake || analog_brake > 0.0 {
            speed = toward_zero(
                speed,
                spec.hard_brake_ms2 * brake_k * if input.brake { 1.0 } else { analog_brake },
            );
        } else if recoiling {
            // Bouncing off an obstacle: pedals wait, drag fades the recoil.
            let drag = spec.rolling_ms2
                + if self.engine_on {
                    spec.engine_brake_ms2
                } else {
                    0.0
                };
            speed = toward_zero(speed, drag);
        } else if forward && !input.back {
            if v < -0.15 {
                speed = toward_zero(speed, spec.gentle_brake_ms2 * brake_k);
            } else if self.engine_on {
                throttle = pedal;
                let top = max_fwd * pedal;
                let room = (1.0 - v / max_fwd).clamp(0.0, 1.0);
                speed = v + accel * pedal * (0.25 + 0.75 * room) * dt;
                if speed > top {
                    // Over the cap (just hitched / unfolded): ease down.
                    speed = (v - spec.gentle_brake_ms2 * dt).max(top);
                }
            } else {
                speed = toward_zero(speed, spec.rolling_ms2);
            }
        } else if input.back && !input.forward {
            if v > 0.15 {
                speed = toward_zero(speed, spec.gentle_brake_ms2 * brake_k);
            } else if self.engine_on {
                throttle = 0.7 * pedal;
                let room = (1.0 + v / max_rev).clamp(0.0, 1.0);
                speed = v - accel * 0.7 * pedal * (0.25 + 0.75 * room) * dt;
                speed = speed.max(-max_rev * pedal);
            } else {
                speed = toward_zero(speed, spec.rolling_ms2);
            }
        } else {
            let drag = spec.rolling_ms2
                + if self.engine_on {
                    spec.engine_brake_ms2
                } else {
                    0.0
                };
            speed = toward_zero(speed, drag);
        }
        // Working implements drag in the soil (a plough most of all).
        if load.draft_ms2 > 0.0 && speed > 0.0 {
            speed = toward_zero(speed, load.draft_ms2 * (0.3 + speed / max_fwd.max(0.1)));
            throttle = throttle.max(if forward { pedal } else { 0.0 });
        }
        // Slopes pull the vehicle (gravity along the pitch), except when
        // braking or stopped with no pedal (parking brake).
        let parked = speed.abs() < 0.05 && !forward && !input.back;
        if !input.brake && analog_brake == 0.0 && !parked {
            let pull = 9.81 * self.pitch.sin() * 0.6;
            speed -= pull * dt;
            // Low gear on a climb: under throttle the drive holds the slope
            // up to its traction limit (heavier trains less), at a lower top
            // speed. Steeper than that, the vehicle stalls and rolls back.
            let climbing = (forward && !input.back && pull > 0.0)
                || (input.back && !input.forward && pull < 0.0);
            if climbing && self.engine_on && !recoiling {
                let hold = pull.abs().min(CLIMB_TRACTION_MS2 * share.sqrt()) * pedal;
                let crawl = (1.0 - self.pitch.sin().abs() * 1.4).max(0.3);
                if pull > 0.0 {
                    if speed < max_fwd * pedal * crawl {
                        speed += hold * dt;
                    }
                } else if speed > -max_rev * pedal * crawl {
                    speed -= hold * dt;
                }
            }
        }
        self.speed = speed;
        self.gear = if self.speed > 0.05 || (forward && self.engine_on) {
            Gear::Forward
        } else if self.speed < -0.05 || (input.back && self.engine_on && v <= 0.15) {
            Gear::Reverse
        } else {
            Gear::Neutral
        };

        // --- steering (less lock at speed) --------------------------------
        let keys = f32::from(u8::from(input.right)) - f32::from(u8::from(input.left));
        let dir = input.wheel.map_or(keys, |w| w.clamp(-1.0, 1.0));
        let lock = spec.max_steer_rad / (1.0 + self.speed.abs() / 7.0);
        let target = dir * lock;
        let step = spec.steer_rate_rad_s * dt;
        let centring = if dir == 0.0 { 1.6 } else { 1.0 };
        self.steer += (target - self.steer).clamp(-step * centring, step * centring);

        // --- move ---------------------------------------------------------
        let v_cubes = self.speed / VOXEL_SIZE_M;
        self.rescued = false;
        let before = self.clone();
        let impact = self.speed;
        let travel = v_cubes * dt;
        if self.speed != 0.0 {
            self.yaw += v_cubes / spec.wheelbase * self.steer.tan() * dt;
            let [fx, fz] = self.forward_xz();
            self.pos[0] += fx * travel;
            self.pos[2] += fz * travel;
        }
        let contact = self.follow_ground(spec, world, dt, travel.abs());
        let grounded = contact == Contact::Ok;
        let scan = if grounded && (self.speed != 0.0 || before.hull_hits > 0) {
            self.scan_hull(spec, world, travel.abs())
        } else {
            HullScan::default()
        };
        let moved = self.speed != 0.0;
        let mut kind = Impact::None;
        let blocked = match contact {
            _ if !moved => false,
            Contact::Ok => {
                if scan.hits == 0 {
                    false
                } else {
                    let was = before.scan_hull(spec, world, travel.abs());
                    let worse = scan.hits > was.hits;
                    if worse {
                        // Only new world-edge samples: the invisible wall.
                        kind = if scan.hits - scan.edge > was.hits - was.edge {
                            Impact::Obstacle
                        } else {
                            Impact::WorldEdge
                        };
                    }
                    worse
                }
            }
            // A wheel faces too tall a step: only backing out of an
            // existing overlap is allowed, so nothing wedges.
            Contact::Wall(edge) => {
                kind = if edge {
                    Impact::WorldEdge
                } else {
                    Impact::Step
                };
                !(before.hull_hits > 0 && self.speed < 0.0)
            }
            // No land under the wheels within reach (not built yet): wait.
            Contact::Void => true,
        };
        let (before_pitch, before_roll) = (before.pitch, before.roll);
        if blocked {
            let fuel = self.fuel_l;
            *self = before;
            self.fuel_l = fuel;
            if contact == Contact::Void || recoiling {
                self.speed = 0.0;
                self.recoil_s = 0.0;
            } else if kind == Impact::Step {
                // A kerb too tall: stop with a nudge back, not a crash.
                self.bounce(impact * 0.5);
            } else {
                self.bounce(impact);
            }
            self.impact = kind;
        } else if grounded {
            self.hull_hits = scan.hits as u32;
            if scan.hits > 0 {
                self.depenetrate(spec, world, &scan, dt);
            }
        }
        if !moved && contact != Contact::Ok {
            // Standing still on a wall result (buried) or a void: no
            // vertical change this tick; the rescue below sorts out buried.
            self.pitch = before_pitch;
            self.roll = before_roll;
        }
        self.rescue_if_buried(spec, world);
        self.odometer_m += (self.speed * dt).abs();
        self.rolled += self.speed / VOXEL_SIZE_M * dt;

        // --- engine + fuel ------------------------------------------------
        if self.engine_on {
            let towing = 1.0 + load.mass_kg / spec.mass_kg * 0.5 + load.draft_ms2 * 0.4;
            let load = ((throttle * (0.4 + 0.6 * (self.speed.abs() / spec.max_forward_ms)))
                .max(0.12 * (self.speed.abs() / spec.max_forward_ms))
                * towing)
                .min(1.0);
            let target = spec.idle_rpm + (spec.max_rpm - spec.idle_rpm) * load.min(1.0);
            self.rpm += (target - self.rpm) * (dt * 4.0).min(1.0);
            let lph = spec.fuel_idle_lph + (spec.fuel_full_lph - spec.fuel_idle_lph) * load;
            self.fuel_lph = lph * FUEL_GAME_SCALE;
            self.fuel_l = (self.fuel_l - self.fuel_lph * dt / 3600.0).max(0.0);
            if self.fuel_l <= 0.0 {
                // Out of fuel: the engine dies.
                self.engine_on = false;
                self.fuel_lph = 0.0;
            }
        } else {
            self.fuel_lph = 0.0;
            self.rpm += (0.0 - self.rpm) * (dt * 3.0).min(1.0);
        }
    }

    /// Wheel contact points in vehicle space (rear L, rear R, front L, front R).
    fn contacts(spec: &DriveSpec) -> [[f32; 3]; 4] {
        let (rh, fh) = (spec.rear_track * 0.5, spec.front_track * 0.5);
        [
            [-rh, 0.0, 0.0],
            [rh, 0.0, 0.0],
            [-fh, 0.0, spec.wheelbase],
            [fh, 0.0, spec.wheelbase],
        ]
    }

    /// Places the wheels on the ground: each wheel searches from where it
    /// stood last tick, with room to climb `max_step` plus [`MAX_GRADE`]
    /// per cube travelled. The rear axle sticks to slopes, falls with
    /// gravity off ledges and lands; pitch and roll settle on the contacts.
    fn follow_ground(
        &mut self,
        spec: &DriveSpec,
        world: &impl SolidWorld,
        dt: f32,
        travel: f32,
    ) -> Contact {
        let flat = VehicleState {
            pitch: 0.0,
            roll: 0.0,
            ..self.clone()
        };
        let climb = spec.max_step + travel * MAX_GRADE;
        let contacts = Self::contacts(spec);
        let mut h = [0.0f32; 4];
        let mut found = [false; 4];
        for (k, c) in contacts.iter().enumerate() {
            let p = flat.to_world(*c);
            // Where the wheel stood last tick; the posed estimate when that
            // is unknown or stale (the vehicle was moved by hand).
            let estimate = self.to_world(*c)[1];
            let last = self.wheel_y[k];
            let from = if last != UNKNOWN_Y && (last - estimate).abs() < 40.0 {
                last
            } else {
                estimate
            };
            // Airborne: look from the body down, so a fall is found.
            let up = if self.airborne { 0.0 } else { climb };
            match probe_ground(world, p[0], p[2], from, up, FALL_SCAN) {
                Probe::Ground(g) => {
                    h[k] = g;
                    found[k] = true;
                }
                Probe::Wall if self.airborne => {
                    // Falling into a column that is solid at the body: land
                    // on its top (the rescue handles deep burial).
                    h[k] = surface_above(world, p[0], p[2], from, climb).unwrap_or(from);
                    found[k] = true;
                }
                Probe::Wall => {
                    let edge = world.is_world_edge(p[0].floor() as i32, p[2].floor() as i32);
                    return Contact::Wall(edge);
                }
                Probe::Void => {}
            }
        }
        if !found.iter().any(|&f| f) {
            return Contact::Void;
        }
        // A wheel over a void hangs at the lowest found contact.
        let lowest = (0..4)
            .filter(|&k| found[k])
            .map(|k| h[k])
            .fold(f32::MAX, f32::min);
        for k in 0..4 {
            if !found[k] {
                h[k] = lowest;
            }
        }
        self.wheel_y = h;
        let rear = (h[0] + h[1]) * 0.5;
        let front = (h[2] + h[3]) * 0.5;
        let left = (h[0] + h[2]) * 0.5;
        let right = (h[1] + h[3]) * 0.5;
        let pitch = ((front - rear) / spec.wheelbase).atan();
        let track = (spec.rear_track + spec.front_track) * 0.5;
        let roll = ((left - right) / track).atan();
        // Suspension feel on the ground; slow drift in the air.
        let k = if self.airborne {
            (dt * 3.0).min(1.0)
        } else {
            (dt * 14.0).min(1.0)
        };
        self.pitch += (pitch - self.pitch) * k;
        self.roll += (roll - self.roll) * k;
        let target = rear;
        if self.airborne {
            self.vel_y -= GRAVITY * dt;
            self.pos[1] += self.vel_y * dt;
            if self.pos[1] <= target {
                if self.vel_y < -LAND_BUMP {
                    self.bumped = true;
                    self.last_impact_ms = -self.vel_y * VOXEL_SIZE_M;
                    self.impact = Impact::Landing;
                }
                self.pos[1] = target;
                self.vel_y = 0.0;
                self.airborne = false;
            }
        } else if target >= self.pos[1] {
            // Up a slope or onto a step: never sink into the ground.
            self.pos[1] = target;
        } else if self.pos[1] - target <= travel * MAX_GRADE + AIR_GAP {
            // Down a slope: stick to it (a short settle when standing).
            if travel > 0.0 {
                self.pos[1] = target;
            } else {
                self.pos[1] += (target - self.pos[1]) * (dt * 10.0).min(1.0);
            }
        } else {
            // Off a ledge: fall from here, keeping the forward speed.
            self.airborne = true;
            self.vel_y = 0.0;
        }
        Contact::Ok
    }

    /// Lifts a vehicle that has sunk into the ground back on top: same
    /// spot, [`RESCUE_LIFT`] above the highest ground under it, falling.
    /// Buried means a wheel sits [`BURY_DEPTH`] deep in solid cubes where it
    /// stands now (its last ground contact; ground built over it, or a
    /// fall-through), or the middle of the body does while three wheels do.
    /// A barn floor, a low beam or a wall ahead never trips it: a wall
    /// stops the move first, and the wheels then stand where they stood.
    /// Also catches a fall out of the world.
    fn rescue_if_buried(&mut self, spec: &DriveSpec, world: &impl SolidWorld) {
        if self.airborne && self.vel_y < 0.0 && self.pos[1] >= WORLD_FLOOR_Y {
            // Still falling toward found ground: let it land first.
            return;
        }
        let contacts = Self::contacts(spec);
        let solid = |x: f32, y: f32, z: f32| {
            world.is_solid_at(VoxelPos::new(
                x.floor() as i32,
                y.floor() as i32,
                z.floor() as i32,
            ))
        };
        let flat = VehicleState {
            pitch: 0.0,
            roll: 0.0,
            ..self.clone()
        };
        let out_of_world = self.pos[1] < WORLD_FLOOR_Y;
        let mut wheels_buried = 0;
        for (k, c) in contacts.iter().enumerate() {
            let p = flat.to_world(*c);
            let ground = if self.wheel_y[k] != UNKNOWN_Y {
                self.wheel_y[k]
            } else {
                self.to_world(*c)[1]
            };
            if solid(p[0], ground + BURY_DEPTH, p[2]) {
                wheels_buried += 1;
            }
        }
        let mid = self.to_world([0.0, BURY_DEPTH, spec.wheelbase * 0.5]);
        let mid_buried = solid(mid[0], mid[1], mid[2]);
        let buried = wheels_buried >= 1 && (wheels_buried >= 2 || mid_buried || !self.airborne);
        if !buried && !out_of_world {
            return;
        }
        let mut points: Vec<[f32; 3]> = contacts.to_vec();
        points.push([0.0, 0.0, spec.wheelbase * 0.5]);
        let mut top: Option<f32> = None;
        for c in &points {
            let p = flat.to_world(*c);
            let s = if out_of_world {
                match probe_ground(
                    world,
                    p[0],
                    p[2],
                    RESCUE_SCAN,
                    0.0,
                    RESCUE_SCAN - WORLD_FLOOR_Y,
                ) {
                    Probe::Ground(g) => Some(g),
                    _ => None,
                }
            } else {
                surface_above(world, p[0], p[2], self.to_world(*c)[1], RESCUE_SCAN)
            };
            if let Some(s) = s {
                top = Some(top.map_or(s, |t: f32| t.max(s)));
            }
        }
        let Some(top) = top else {
            return;
        };
        self.pos[1] = top + RESCUE_LIFT;
        self.pitch = 0.0;
        self.roll = 0.0;
        self.speed = 0.0;
        self.recoil_s = 0.0;
        self.wheel_y = [UNKNOWN_Y; 4];
        self.vel_y = 0.0;
        self.airborne = true;
        self.hull_hits = 0;
        self.rescued = true;
    }

    /// The pose the wheels actually stand in: pitch and roll fitted to the
    /// last ground contacts (no suspension lag), so a fast climb onto a
    /// raised track doesn't leave the collision hull pointing into it.
    fn contact_frame(&self, spec: &DriveSpec) -> VehicleState {
        let h = self.wheel_y;
        if self.airborne || h.contains(&UNKNOWN_Y) {
            return self.clone();
        }
        let rear = (h[0] + h[1]) * 0.5;
        let front = (h[2] + h[3]) * 0.5;
        let track = (spec.rear_track + spec.front_track) * 0.5;
        let mut frame = self.clone();
        frame.pitch = ((front - rear) / spec.wheelbase).atan();
        frame.roll = (((h[0] + h[2]) - (h[1] + h[3])) * 0.5 / track).atan();
        frame.pos[1] = rear;
        frame
    }

    /// Walks the padded hull perimeter (see [`HULL_PAD`]) in the contact
    /// frame and counts samples in obstacles or past the world edge,
    /// summing their vehicle-space x / z. `travel` (cubes this tick) widens
    /// the terrain rules like the wheels' climb.
    fn scan_hull(&self, spec: &DriveSpec, world: &impl SolidWorld, travel: f32) -> HullScan {
        let (hx, z0, z1) = hull_extents(spec);
        let y0 = spec.max_step + 1.0;
        let y1 = spec.height.max(y0);
        let rows = ((y1 - y0) / HULL_ROW_STEP).ceil().max(1.0) as usize;
        let nx = ((2.0 * hx) / HULL_SPACING).ceil().max(1.0) as usize;
        let nz = ((z1 - z0) / HULL_SPACING).ceil().max(1.0) as usize;
        let frame = self.contact_frame(spec);
        let b = frame.basis();
        let o = frame.pos;
        let [fx, fz] = self.forward_xz();
        let (fwd, right) = ([fx, fz], [fz, -fx]);
        let neg = |v: [f32; 2]| [-v[0], -v[1]];
        let climb = spec.max_step + travel * MAX_GRADE;
        let reach = INNER_D + travel;
        let mut scan = HullScan::default();
        let mut test = |x: f32, y: f32, z: f32, inward: [f32; 2]| {
            let at = |y: f32| {
                [
                    o[0] + b[0][0] * x + b[1][0] * y + b[2][0] * z,
                    o[1] + b[0][1] * x + b[1][1] * y + b[2][1] * z,
                    o[2] + b[0][2] * x + b[1][2] * y + b[2][2] * z,
                ]
            };
            let w = at(y);
            // Cheap reject first: almost every sample is in air.
            if !world.is_solid_at(VoxelPos::new(
                w[0].floor() as i32,
                w[1].floor() as i32,
                w[2].floor() as i32,
            )) {
                return;
            }
            // The bank window is anchored to the ground the wheels stand
            // on (`follow_ground`'s reference), not to the contact frame's
            // own plane: pitching the hull nose-up dips its rear corner
            // into the ground behind, and that ground is terrain, not a
            // wall. Before the first contact, fall back to the frame plane.
            let mut plane_y = self
                .wheel_y
                .iter()
                .copied()
                .filter(|y| *y != UNKNOWN_Y)
                .fold(f32::MAX, f32::min);
            if plane_y == f32::MAX {
                plane_y = at(0.0)[1];
            }
            let t = TerrainTest {
                plane_y,
                climb,
                reach,
            };
            match classify_sample(world, w, inward, &t) {
                SampleHit::Free | SampleHit::Terrain => {}
                hit => {
                    scan.hits += 1;
                    scan.edge += usize::from(hit == SampleHit::Edge);
                    scan.sum_x += x;
                    scan.sum_z += z;
                }
            }
        };
        for r in 0..=rows {
            let y = y0 + (y1 - y0) * r as f32 / rows as f32;
            for i in 0..=nx {
                let x = -hx + 2.0 * hx * i as f32 / nx as f32;
                test(x, y, z0, fwd);
                test(x, y, z1, neg(fwd));
            }
            for j in 1..nz {
                let z = z0 + (z1 - z0) * j as f32 / nz as f32;
                test(-hx, y, z, right);
                test(hx, y, z, neg(right));
            }
        }
        scan
    }

    /// Pushes an overlapping vehicle gently away from the solids its hull
    /// sits in: towards the hull centre from the average hit point, at most
    /// [`DEPEN_MAX`] cubes per tick, and only if that lowers the hit count.
    fn depenetrate(&mut self, spec: &DriveSpec, world: &impl SolidWorld, scan: &HullScan, dt: f32) {
        let (_, z0, z1) = hull_extents(spec);
        let n = scan.hits as f32;
        let dx = -scan.sum_x / n;
        let dz = (z0 + z1) * 0.5 - scan.sum_z / n;
        let len = (dx * dx + dz * dz).sqrt();
        if len < 1e-3 {
            return;
        }
        let push = DEPEN_MAX.min(len);
        let (lx, lz) = (dx / len * push, dz / len * push);
        let (sy, cy) = self.yaw.sin_cos();
        let mut next = self.clone();
        next.pos[0] += lx * cy + lz * sy;
        next.pos[2] += -lx * sy + lz * cy;
        if next.follow_ground(spec, world, dt, push) != Contact::Ok {
            return;
        }
        let after = next.scan_hull(spec, world, 0.0);
        if after.hits < scan.hits {
            next.hull_hits = after.hits as u32;
            *self = next;
        }
    }

    /// Padded-hull samples in obstacles or past the world edge.
    pub fn body_hits(&self, spec: &DriveSpec, world: &impl SolidWorld) -> usize {
        self.scan_hull(spec, world, 0.0).hits
    }

    /// `(blocking samples, of which past the world edge)` of the padded hull.
    pub fn body_scan(&self, spec: &DriveSpec, world: &impl SolidWorld) -> (usize, usize) {
        let s = self.scan_hull(spec, world, 0.0);
        (s.hits, s.edge)
    }

    /// Bounces off an obstacle hit at `impact` m/s (signed, along the
    /// heading): a reversed share of the speed with a short recoil during
    /// which the pedals don't fight it. Light taps just stop.
    pub fn bounce(&mut self, impact: f32) {
        self.bumped = true;
        if impact.abs() < BOUNCE_MIN_MS {
            self.speed = 0.0;
            self.recoil_s = 0.0;
            return;
        }
        let mut back = impact.abs() * RESTITUTION;
        if impact.abs() > BOUNCE_HARD_MS {
            back = back.max(RECOIL_MIN_MS);
        }
        self.speed = -impact.signum() * back.min(RECOIL_MAX_MS);
        self.recoil_s = RECOIL_SECS;
        self.last_impact_ms = impact.abs();
    }

    /// Driver eye in world space.
    pub fn eye(&self, spec: &DriveSpec) -> [f32; 3] {
        self.to_world(spec.seat_eye)
    }

    /// Ray (world) → distance to the vehicle's body box, if hit within
    /// `max_t`.
    pub fn ray_hit(
        &self,
        spec: &DriveSpec,
        origin: [f32; 3],
        dir: [f32; 3],
        max_t: f32,
    ) -> Option<f32> {
        let o = self.to_local(origin);
        let b = self.basis();
        let dot = |a: [f32; 3]| a[0] * dir[0] + a[1] * dir[1] + a[2] * dir[2];
        let d = [dot(b[0]), dot(b[1]), dot(b[2])];
        let lo = [-spec.half_width - 12.0, 0.0, -spec.rear_overhang];
        let hi = [spec.half_width + 12.0, spec.height, spec.front_overhang];
        let (mut t0, mut t1) = (0.0f32, max_t);
        for k in 0..3 {
            if d[k].abs() < 1e-6 {
                if o[k] < lo[k] || o[k] > hi[k] {
                    return None;
                }
                continue;
            }
            let (a, c) = ((lo[k] - o[k]) / d[k], (hi[k] - o[k]) / d[k]);
            t0 = t0.max(a.min(c));
            t1 = t1.min(a.max(c));
            if t0 > t1 {
                return None;
            }
        }
        Some(t0)
    }
}

/// Highest solid cube top at `(x, z)` between `reference - 80` and
/// `reference + max_step` (cubes). `None` when the column is solid all the
/// way above that window (a wall). See [`probe_ground`] for the full result.
pub fn ground_under(
    world: &impl SolidWorld,
    x: f32,
    z: f32,
    reference: f32,
    max_step: f32,
) -> Option<f32> {
    match probe_ground(world, x, z, reference, max_step, 80.0) {
        Probe::Ground(g) => Some(g),
        Probe::Wall => None,
        Probe::Void => Some((reference - 80.0).floor()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tractor::tractor_spec;
    use voxel_bricks::{Aabb, BrickMap, VoxelBox};

    struct Flat(BrickMap);
    impl SolidWorld for Flat {
        fn box_hits_solid(&self, aabb: Aabb) -> bool {
            self.0.box_hits_solid(aabb)
        }
        fn is_solid_at(&self, pos: VoxelPos) -> bool {
            self.0.is_solid_at(pos)
        }
    }

    fn ground() -> Flat {
        let mut m = BrickMap::new();
        m.fill(
            VoxelBox::new(VoxelPos::new(-600, -8, -600), VoxelPos::new(600, 0, 3000)),
            1,
        )
        .unwrap();
        Flat(m)
    }

    fn run(state: &mut VehicleState, input: DriveInput, secs: f32, world: &Flat) {
        let spec = tractor_spec();
        let n = (secs * 60.0) as usize;
        for _ in 0..n {
            state.step(&spec, &input, 1.0 / 60.0, world);
        }
    }

    #[test]
    fn analog_accelerator_moves_without_keyboard_and_brake_is_proportional() {
        let world = ground();
        let spec = tractor_spec();
        let mut idle = VehicleState::parked(&spec, [0.0, 0.0, 0.0], 0.0);
        idle.engine_on = true;
        run(
            &mut idle,
            DriveInput {
                pedal: Some(0.5),
                ..Default::default()
            },
            1.0,
            &world,
        );
        assert!(idle.speed > 0.0);
        let mut half = idle.clone();
        let mut full = idle.clone();
        run(
            &mut half,
            DriveInput {
                analog_brake: 0.5,
                ..Default::default()
            },
            0.2,
            &world,
        );
        run(
            &mut full,
            DriveInput {
                analog_brake: 1.0,
                ..Default::default()
            },
            0.2,
            &world,
        );
        assert!(
            full.speed < half.speed,
            "full {} half {}",
            full.speed,
            half.speed
        );
        assert!(half.speed < idle.speed);
    }

    #[test]
    fn engine_off_does_not_move_and_e_starts_it() {
        let world = ground();
        let spec = tractor_spec();
        let mut s = VehicleState::parked(&spec, [0.0, 0.0, 0.0], 0.0);
        run(
            &mut s,
            DriveInput {
                forward: true,
                ..Default::default()
            },
            1.0,
            &world,
        );
        assert_eq!(s.speed, 0.0);
        s.step(
            &spec,
            &DriveInput {
                toggle_engine: true,
                ..Default::default()
            },
            1.0 / 60.0,
            &world,
        );
        assert!(s.engine_on);
        run(
            &mut s,
            DriveInput {
                forward: true,
                ..Default::default()
            },
            4.0,
            &world,
        );
        assert!(s.speed > 4.0, "speed {}", s.speed);
        assert!(s.pos[2] > 300.0, "moved north: {:?}", s.pos);
        assert!(s.pos[1].abs() < 0.5, "stays on the ground: {:?}", s.pos);
    }

    #[test]
    fn s_brakes_gently_then_reverses_and_space_stops_fast() {
        let world = ground();
        let spec = tractor_spec();
        let mut s = VehicleState::parked(&spec, [0.0, 0.0, 0.0], 0.0);
        s.engine_on = true;
        run(
            &mut s,
            DriveInput {
                forward: true,
                ..Default::default()
            },
            5.0,
            &world,
        );
        let v0 = s.speed;
        run(
            &mut s,
            DriveInput {
                back: true,
                ..Default::default()
            },
            0.5,
            &world,
        );
        assert!(
            s.speed > 0.0 && s.speed < v0,
            "gentle brake {} → {}",
            v0,
            s.speed
        );
        run(
            &mut s,
            DriveInput {
                back: true,
                ..Default::default()
            },
            8.0,
            &world,
        );
        assert!(s.speed < -1.0, "now reversing: {}", s.speed);
        assert_eq!(s.gear, Gear::Reverse);
        run(
            &mut s,
            DriveInput {
                brake: true,
                ..Default::default()
            },
            1.0,
            &world,
        );
        assert_eq!(s.speed, 0.0);
    }

    #[test]
    fn steering_turns_right_with_d() {
        let world = ground();
        let spec = tractor_spec();
        let mut s = VehicleState::parked(&spec, [0.0, 0.0, 0.0], 0.0);
        s.engine_on = true;
        run(
            &mut s,
            DriveInput {
                forward: true,
                right: true,
                ..Default::default()
            },
            3.0,
            &world,
        );
        assert!(s.yaw > 0.3, "yaw {}", s.yaw);
        assert!(s.pos[0] > 10.0, "drifted east: {:?}", s.pos);
    }

    #[test]
    fn walls_stop_the_tractor() {
        let mut world = ground();
        world
            .0
            .fill(
                VoxelBox::new(VoxelPos::new(-400, 0, 600), VoxelPos::new(400, 300, 640)),
                6,
            )
            .unwrap();
        let spec = tractor_spec();
        let mut s = VehicleState::parked(&spec, [0.0, 0.0, 0.0], 0.0);
        s.engine_on = true;
        run(
            &mut s,
            DriveInput {
                forward: true,
                ..Default::default()
            },
            8.0,
            &world,
        );
        assert!(
            s.pos[2] + spec.front_overhang < 604.0,
            "went through: {:?}",
            s.pos
        );
        assert!(s.pos[2] > 300.0);
    }

    #[test]
    fn climbs_small_steps_and_tilts() {
        let mut world = ground();
        // A 10-cube ramp step on the left side only.
        world
            .0
            .fill(
                VoxelBox::new(VoxelPos::new(-200, 0, 300), VoxelPos::new(-10, 10, 1200)),
                1,
            )
            .unwrap();
        let spec = tractor_spec();
        let mut s = VehicleState::parked(&spec, [0.0, 0.0, 0.0], 0.0);
        s.engine_on = true;
        run(
            &mut s,
            DriveInput {
                forward: true,
                ..Default::default()
            },
            6.0,
            &world,
        );
        assert!(s.pos[2] > 500.0, "kept going: {:?}", s.pos);
        assert!(s.roll > 0.03, "left side up ⇒ rolls right-down: {}", s.roll);
    }

    /// Flat ground, then a ramp rising `grade` per cube from z = 600 for
    /// `len` cubes, then a plateau.
    fn hill(grade: f32, len: i32) -> Flat {
        let mut m = BrickMap::new();
        m.fill(
            VoxelBox::new(VoxelPos::new(-600, -8, -600), VoxelPos::new(600, 0, 4000)),
            1,
        )
        .unwrap();
        for dz in 0..len {
            let top = ((dz + 1) as f32 * grade).ceil() as i32;
            m.fill(
                VoxelBox::new(
                    VoxelPos::new(-600, 0, 600 + dz),
                    VoxelPos::new(600, top, 601 + dz),
                ),
                1,
            )
            .unwrap();
        }
        let top = (len as f32 * grade).ceil() as i32;
        m.fill(
            VoxelBox::new(
                VoxelPos::new(-600, 0, 600 + len),
                VoxelPos::new(600, top, 4000),
            ),
            1,
        )
        .unwrap();
        Flat(m)
    }

    fn forward_for(s: &mut VehicleState, secs: f32, world: &Flat) {
        run(
            s,
            DriveInput {
                forward: true,
                ..Default::default()
            },
            secs,
            world,
        );
    }

    #[test]
    fn drives_up_a_hill_instead_of_hitting_it() {
        // ~22° slope, 300 cubes long (rises 120 cubes ≈ 3 m).
        let world = hill(0.4, 300);
        let spec = tractor_spec();
        let mut s = VehicleState::parked(&spec, [0.0, 0.0, 0.0], 0.0);
        s.engine_on = true;
        let mut bumps = 0;
        for _ in 0..(14 * 60) {
            s.step(
                &spec,
                &DriveInput {
                    forward: true,
                    ..Default::default()
                },
                1.0 / 60.0,
                &world,
            );
            bumps += usize::from(s.bumped);
        }
        assert_eq!(bumps, 0, "the hill was treated as a wall: {:?}", s.pos);
        assert!(s.pos[2] > 1100.0, "made it over: {:?}", s.pos);
        assert!(
            (s.pos[1] - 120.0).abs() < 3.0,
            "on the plateau: {:?}",
            s.pos
        );
        assert!(!s.rescued);
    }

    #[test]
    fn pitches_on_the_slope_and_stays_on_the_surface() {
        let world = hill(0.5, 400);
        let spec = tractor_spec();
        let mut s = VehicleState::parked(&spec, [0.0, 0.0, 0.0], 0.0);
        s.engine_on = true;
        let mut worst_sink = 0.0f32;
        for _ in 0..(10 * 60) {
            s.step(
                &spec,
                &DriveInput {
                    forward: true,
                    ..Default::default()
                },
                1.0 / 60.0,
                &world,
            );
            if !s.airborne
                && let Probe::Ground(g) =
                    probe_ground(&world, s.pos[0], s.pos[2], s.pos[1] + 40.0, 0.0, 200.0)
            {
                worst_sink = worst_sink.max(g - s.pos[1]);
            }
            if s.pos[2] > 750.0 && s.pos[2] < 850.0 {
                assert!(s.pitch > 0.3, "nose up on the slope: {}", s.pitch);
            }
        }
        assert!(
            worst_sink < 2.0,
            "rear axle sank {worst_sink} cubes into the hill"
        );
    }

    #[test]
    fn a_wall_on_a_hillside_still_stops_the_tractor() {
        let mut world = hill(0.3, 1000);
        // A 2 m wall across the slope.
        world
            .0
            .fill(
                VoxelBox::new(VoxelPos::new(-400, 0, 1000), VoxelPos::new(400, 400, 1040)),
                6,
            )
            .unwrap();
        let spec = tractor_spec();
        let mut s = VehicleState::parked(&spec, [0.0, 0.0, 0.0], 0.0);
        s.engine_on = true;
        forward_for(&mut s, 12.0, &world);
        assert!(
            s.pos[2] + spec.front_overhang < 1004.0,
            "went through: {:?}",
            s.pos
        );
    }

    #[test]
    fn drives_off_a_ledge_falls_and_lands() {
        let mut m = BrickMap::new();
        // High shelf up to z = 400, then ground 60 cubes lower.
        m.fill(
            VoxelBox::new(VoxelPos::new(-600, -8, -600), VoxelPos::new(600, 60, 400)),
            1,
        )
        .unwrap();
        m.fill(
            VoxelBox::new(VoxelPos::new(-600, -8, 400), VoxelPos::new(600, 0, 3000)),
            1,
        )
        .unwrap();
        let world = Flat(m);
        let spec = tractor_spec();
        let mut s = VehicleState::parked(&spec, [0.0, 60.0, 0.0], 0.0);
        s.engine_on = true;
        let mut flew = false;
        for _ in 0..(8 * 60) {
            s.step(
                &spec,
                &DriveInput {
                    forward: true,
                    ..Default::default()
                },
                1.0 / 60.0,
                &world,
            );
            flew |= s.airborne;
        }
        assert!(flew, "never left the ground");
        assert!(!s.airborne && s.pos[1].abs() < 1.0, "landed: {:?}", s.pos);
        assert!(s.pos[2] > 700.0);
    }

    #[test]
    fn a_buried_tractor_is_put_back_on_top() {
        let mut world = ground();
        // Land built round a parked tractor: 40 cubes of soil over it.
        world
            .0
            .fill(
                VoxelBox::new(VoxelPos::new(-300, 0, -300), VoxelPos::new(300, 40, 500)),
                1,
            )
            .unwrap();
        let spec = tractor_spec();
        let mut s = VehicleState::parked(&spec, [0.0, 0.0, 0.0], 0.0);
        s.wheel_y = [0.0; 4];
        s.engine_on = true;
        s.step(&spec, &DriveInput::default(), 1.0 / 60.0, &world);
        assert!(s.rescued, "not rescued: {:?}", s.pos);
        assert!(
            (s.pos[1] - (40.0 + RESCUE_LIFT)).abs() < 1.0,
            "lifted: {:?}",
            s.pos
        );
        assert!(s.airborne);
        // It falls the short way, lands on top and drives on.
        forward_for(&mut s, 3.0, &world);
        assert!(
            !s.airborne && (s.pos[1] - 40.0).abs() < 1.0,
            "on top: {:?}",
            s.pos
        );
        assert!(s.pos[2] > 50.0, "drives again: {:?}", s.pos);
    }

    #[test]
    fn missing_land_holds_the_vehicle_instead_of_dropping_it() {
        let mut m = BrickMap::new();
        // Land ends at z = 500 (the next chunk is not built yet).
        m.fill(
            VoxelBox::new(VoxelPos::new(-600, -8, -600), VoxelPos::new(600, 0, 500)),
            1,
        )
        .unwrap();
        let world = Flat(m);
        let spec = tractor_spec();
        let mut s = VehicleState::parked(&spec, [0.0, 0.0, 0.0], 0.0);
        s.engine_on = true;
        forward_for(&mut s, 10.0, &world);
        assert!(s.pos[1] > -1.0, "fell into the unbuilt land: {:?}", s.pos);
    }

    #[test]
    fn a_tractor_below_the_world_comes_back() {
        let world = ground();
        let spec = tractor_spec();
        let mut s = VehicleState::parked(&spec, [0.0, -2000.0, 0.0], 0.0);
        s.step(&spec, &DriveInput::default(), 1.0 / 60.0, &world);
        assert!(s.rescued && s.pos[1] > 0.0, "{:?}", s.pos);
    }

    /// World with an invisible edge wall past `z = edge_z` (like the game's
    /// `Walled`).
    struct Edged(BrickMap, i32);
    impl SolidWorld for Edged {
        fn box_hits_solid(&self, aabb: Aabb) -> bool {
            aabb.max[2] > self.1 as f32 || self.0.box_hits_solid(aabb)
        }
        fn is_solid_at(&self, pos: VoxelPos) -> bool {
            pos.z >= self.1 || self.0.is_solid_at(pos)
        }
        fn is_world_edge(&self, _x: i32, z: i32) -> bool {
            z >= self.1
        }
    }

    #[test]
    fn a_raised_track_at_full_speed_is_driven_over_not_crashed_into() {
        let mut world = ground();
        // A dirt track 12 cubes (30 cm) above the field, square edges.
        world
            .0
            .fill(
                VoxelBox::new(VoxelPos::new(-600, 0, 900), VoxelPos::new(600, 12, 1300)),
                1,
            )
            .unwrap();
        let spec = tractor_spec();
        let mut s = VehicleState::parked(&spec, [0.0, 0.0, 0.0], 0.0);
        s.engine_on = true;
        let mut worst = Impact::None;
        for _ in 0..(12 * 60) {
            s.step(
                &spec,
                &DriveInput {
                    forward: true,
                    ..Default::default()
                },
                1.0 / 60.0,
                &world,
            );
            if s.impact.damages() {
                worst = s.impact;
            }
        }
        assert_eq!(worst, Impact::None, "crashed on the track: {:?}", s.pos);
        assert!(s.pos[2] > 1500.0, "drove across: {:?}", s.pos);
    }

    #[test]
    fn the_world_edge_stops_without_damage() {
        let mut m = BrickMap::new();
        m.fill(
            VoxelBox::new(VoxelPos::new(-600, -8, -600), VoxelPos::new(600, 0, 3000)),
            1,
        )
        .unwrap();
        let world = Edged(m, 900);
        let spec = tractor_spec();
        let mut s = VehicleState::parked(&spec, [0.0, 0.0, 0.0], 0.0);
        s.engine_on = true;
        let mut kinds = Vec::new();
        for _ in 0..(8 * 60) {
            s.step(
                &spec,
                &DriveInput {
                    forward: true,
                    ..Default::default()
                },
                1.0 / 60.0,
                &world,
            );
            if s.impact != Impact::None {
                kinds.push(s.impact);
            }
        }
        assert!(!kinds.is_empty(), "never reached the edge: {:?}", s.pos);
        assert!(
            kinds.iter().all(|k| *k == Impact::WorldEdge),
            "edge hits counted as damage: {kinds:?}"
        );
        assert!(s.pos[2] < 900.0);
    }

    #[test]
    fn a_real_wall_still_counts_as_an_obstacle() {
        let mut world = ground();
        world
            .0
            .fill(
                VoxelBox::new(VoxelPos::new(-400, 0, 900), VoxelPos::new(400, 300, 940)),
                6,
            )
            .unwrap();
        let spec = tractor_spec();
        let mut s = VehicleState::parked(&spec, [0.0, 0.0, 0.0], 0.0);
        s.engine_on = true;
        let mut hit = false;
        for _ in 0..(8 * 60) {
            s.step(
                &spec,
                &DriveInput {
                    forward: true,
                    ..Default::default()
                },
                1.0 / 60.0,
                &world,
            );
            hit |= s.impact == Impact::Obstacle;
        }
        assert!(hit, "the wall did not register: {:?}", s.pos);
    }

    #[test]
    fn fuel_burns_and_empty_tank_stalls() {
        let world = ground();
        let spec = tractor_spec();
        let mut s = VehicleState::parked(&spec, [0.0, 0.0, 0.0], 0.0);
        s.engine_on = true;
        let before = s.fuel_l;
        run(&mut s, DriveInput::default(), 2.0, &world);
        assert!(s.fuel_l < before);
        s.fuel_l = 0.0001;
        run(&mut s, DriveInput::default(), 1.0, &world);
        assert!(!s.engine_on);
        s.step(
            &spec,
            &DriveInput {
                toggle_engine: true,
                ..Default::default()
            },
            1.0 / 60.0,
            &world,
        );
        assert!(!s.engine_on, "no restart on an empty tank");
    }

    #[test]
    fn local_world_round_trip_and_ray() {
        let spec = tractor_spec();
        let mut s = VehicleState::parked(&spec, [100.0, 20.0, -50.0], 0.7);
        s.pitch = 0.1;
        s.roll = -0.05;
        let p = [12.0, 34.0, 56.0];
        let back = s.to_local(s.to_world(p));
        for k in 0..3 {
            assert!((back[k] - p[k]).abs() < 1e-3);
        }
        // Looking at the cab from the side hits; looking away does not.
        let target = s.to_world([0.0, 80.0, 40.0]);
        let origin = s.to_world([-150.0, 80.0, 40.0]);
        let d = [
            target[0] - origin[0],
            target[1] - origin[1],
            target[2] - origin[2],
        ];
        let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        let dir = [d[0] / l, d[1] / l, d[2] / l];
        assert!(s.ray_hit(&spec, origin, dir, 200.0).is_some());
        assert!(
            s.ray_hit(&spec, origin, [-dir[0], -dir[1], -dir[2]], 200.0)
                .is_none()
        );
    }
}
