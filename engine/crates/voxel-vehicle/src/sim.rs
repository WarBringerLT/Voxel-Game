//! Drive simulation on the brick world.
//!
//! A kinematic bicycle model (rear-axle reference, steered front axle) is
//! accurate for a tractor at farm speeds and never tunnels or jitters the
//! way a rigid-body solver on inch cubes would. Every tick:
//!
//! 1. engine / pedals / steering update the forward speed and steer angle;
//! 2. the vehicle moves along its heading and turns `v / L · tan(steer)`;
//! 3. each wheel finds the ground under it (the highest solid cube within a
//!    step of the current height, so a barn roof above never counts);
//! 4. body sample points are tested against solid cubes — walls, trunks,
//!    fences stop the vehicle; flora (crops, grass, leaves) is driven
//!    through;
//! 5. pitch and roll follow the four contacts; fuel burns with load.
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

/// Result of one hull scan.
#[derive(Debug, Default, Clone, Copy)]
struct HullScan {
    hits: usize,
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
            gear: Gear::Neutral,
            bumped: false,
            odometer_m: 0.0,
            rolled: 0.0,
            last_impact_ms: 0.0,
            recoil_s: 0.0,
            hull_hits: 0,
            condition: 1.0,
        }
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
            speed -= 9.81 * self.pitch.sin() * 0.6 * dt;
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
        let before = self.clone();
        let impact = self.speed;
        if self.speed != 0.0 {
            self.yaw += v_cubes / spec.wheelbase * self.steer.tan() * dt;
            let [fx, fz] = self.forward_xz();
            self.pos[0] += fx * v_cubes * dt;
            self.pos[2] += fz * v_cubes * dt;
        }
        let grounded = self.follow_ground(spec, world, dt);
        let scan = if grounded && (self.speed != 0.0 || before.hull_hits > 0) {
            self.scan_hull(spec, world)
        } else {
            HullScan::default()
        };
        let moved = self.speed != 0.0;
        let blocked = if !moved || (scan.hits == 0 && grounded) {
            false
        } else {
            let was = before.scan_hull(spec, world).hits as u32;
            if grounded {
                scan.hits as u32 > was
            } else {
                // A wheel faces too tall a step: only backing out of an
                // existing overlap is allowed, so nothing wedges.
                !(was > 0 && self.speed < 0.0)
            }
        };
        if blocked {
            let fuel = self.fuel_l;
            *self = before;
            self.fuel_l = fuel;
            self.bumped = true;
            if recoiling {
                self.speed = 0.0;
                self.recoil_s = 0.0;
            } else {
                self.bounce(impact);
            }
        } else if grounded {
            self.hull_hits = scan.hits as u32;
            if scan.hits > 0 {
                self.depenetrate(spec, world, &scan, dt);
            }
        }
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
            self.fuel_l = (self.fuel_l - lph * FUEL_GAME_SCALE * dt / 3600.0).max(0.0);
            if self.fuel_l <= 0.0 {
                // Out of fuel: the engine dies.
                self.engine_on = false;
            }
        } else {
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

    /// Places the wheels on the ground. False when a wheel faces a step
    /// higher than [`DriveSpec::max_step`] (a wall or a kerb too tall).
    fn follow_ground(&mut self, spec: &DriveSpec, world: &impl SolidWorld, dt: f32) -> bool {
        let flat = VehicleState {
            pitch: 0.0,
            roll: 0.0,
            ..self.clone()
        };
        let mut h = [0.0f32; 4];
        for (k, c) in Self::contacts(spec).iter().enumerate() {
            let p = flat.to_world(*c);
            let reference = self.pos[1] + (self.pitch.sin() * c[2]);
            match ground_under(world, p[0], p[2], reference, spec.max_step) {
                Some(g) => h[k] = g,
                None => return false,
            }
        }
        let rear = (h[0] + h[1]) * 0.5;
        let front = (h[2] + h[3]) * 0.5;
        let left = (h[0] + h[2]) * 0.5;
        let right = (h[1] + h[3]) * 0.5;
        let pitch = ((front - rear) / spec.wheelbase).atan();
        let track = (spec.rear_track + spec.front_track) * 0.5;
        let roll = ((left - right) / track).atan();
        // Settle smoothly (suspension feel) but never sink into the ground.
        let k = (dt * 14.0).min(1.0);
        self.pitch += (pitch - self.pitch) * k;
        self.roll += (roll - self.roll) * k;
        let target = rear;
        if target > self.pos[1] {
            self.pos[1] = target;
        } else {
            self.pos[1] += (target - self.pos[1]) * (dt * 10.0).min(1.0);
        }
        true
    }

    /// Walks the padded hull perimeter (see [`HULL_PAD`]) and counts the
    /// samples inside solid cubes, summing their vehicle-space x / z.
    fn scan_hull(&self, spec: &DriveSpec, world: &impl SolidWorld) -> HullScan {
        let (hx, z0, z1) = hull_extents(spec);
        let y0 = spec.max_step + 1.0;
        let y1 = spec.height.max(y0);
        let rows = ((y1 - y0) / HULL_ROW_STEP).ceil().max(1.0) as usize;
        let nx = ((2.0 * hx) / HULL_SPACING).ceil().max(1.0) as usize;
        let nz = ((z1 - z0) / HULL_SPACING).ceil().max(1.0) as usize;
        let b = self.basis();
        let mut scan = HullScan::default();
        let mut test = |x: f32, y: f32, z: f32| {
            let w = [
                self.pos[0] + b[0][0] * x + b[1][0] * y + b[2][0] * z,
                self.pos[1] + b[0][1] * x + b[1][1] * y + b[2][1] * z,
                self.pos[2] + b[0][2] * x + b[1][2] * y + b[2][2] * z,
            ];
            if world.is_solid_at(VoxelPos::new(
                w[0].floor() as i32,
                w[1].floor() as i32,
                w[2].floor() as i32,
            )) {
                scan.hits += 1;
                scan.sum_x += x;
                scan.sum_z += z;
            }
        };
        for r in 0..=rows {
            let y = y0 + (y1 - y0) * r as f32 / rows as f32;
            for i in 0..=nx {
                let x = -hx + 2.0 * hx * i as f32 / nx as f32;
                test(x, y, z0);
                test(x, y, z1);
            }
            for j in 1..nz {
                let z = z0 + (z1 - z0) * j as f32 / nz as f32;
                test(-hx, y, z);
                test(hx, y, z);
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
        if !next.follow_ground(spec, world, dt) {
            return;
        }
        let after = next.scan_hull(spec, world);
        if after.hits < scan.hits {
            next.hull_hits = after.hits as u32;
            *self = next;
        }
    }

    /// Number of padded-hull sample points inside solid cubes.
    pub fn body_hits(&self, spec: &DriveSpec, world: &impl SolidWorld) -> usize {
        self.scan_hull(spec, world).hits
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
/// way above that window (a wall).
pub fn ground_under(
    world: &impl SolidWorld,
    x: f32,
    z: f32,
    reference: f32,
    max_step: f32,
) -> Option<f32> {
    let (xi, zi) = (x.floor() as i32, z.floor() as i32);
    let top = (reference + max_step).floor() as i32;
    if world.is_solid_at(VoxelPos::new(xi, top + 1, zi))
        && world.is_solid_at(VoxelPos::new(xi, top, zi))
    {
        return None;
    }
    let mut y = top;
    let bottom = (reference - 80.0).floor() as i32;
    while y >= bottom {
        if world.is_solid_at(VoxelPos::new(xi, y, zi)) {
            return Some(y as f32 + 1.0);
        }
        y -= 1;
    }
    Some(bottom as f32)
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
