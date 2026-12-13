//! Field-work particle pool. Cubes are drawn by the marcher's instanced pass.

use crate::residue::WorkEvent;
use crate::work::AttachmentKind;

/// Live particle cap.
pub const LIVE_CAP: usize = 2048;
/// Spawns allowed in one frame.
pub const SPAWN_CAP: usize = 128;
/// No spawn beyond this distance (cubes). 64 m at 1 inch cubes.
pub const SPAWN_RANGE: f32 = 64.0 / 0.0254;

/// One row of the particle table. Speeds are cubes per second.
#[derive(Debug, Clone, Copy)]
pub struct ParticleSpec {
    pub color: [f32; 3],
    /// Second colour; spawn lerps with a hash.
    pub color_b: [f32; 3],
    pub speed: f32,
    /// Cone half-angle, radians, around the launch axis.
    pub cone: f32,
    /// Side bias: +1 throws to the right of the heading.
    pub side: f32,
    /// Particles per converted column, before the frame cap.
    pub rate: u32,
    pub life_min: f32,
    pub life_max: f32,
    /// Cube edge, cubes (1/16 .. 1/8).
    pub size: f32,
    pub up: f32,
}

/// Plough clods, darker when the soil is wet.
pub fn plough_spec(wet: f32) -> ParticleSpec {
    let dark = 1.0 - 0.35 * wet.clamp(0.0, 1.0);
    ParticleSpec {
        color: [0.23 * dark, 0.14 * dark, 0.09 * dark],
        color_b: [0.32 * dark, 0.20 * dark, 0.12 * dark],
        speed: 18.0,
        cone: 0.55,
        side: 1.0,
        rate: 2,
        life_min: 0.45,
        life_max: 1.1,
        size: 0.10,
        up: 14.0,
    }
}

pub fn mower_spec() -> ParticleSpec {
    ParticleSpec {
        color: [0.28, 0.48, 0.16],
        color_b: [0.55, 0.62, 0.22],
        speed: 22.0,
        cone: 0.35,
        side: -1.0,
        rate: 3,
        life_min: 0.40,
        life_max: 0.9,
        size: 0.07,
        up: 4.0,
    }
}

pub fn harrow_spec() -> ParticleSpec {
    ParticleSpec {
        color: [0.36, 0.24, 0.14],
        color_b: [0.28, 0.18, 0.11],
        speed: 10.0,
        cone: 0.7,
        side: 0.0,
        rate: 2,
        life_min: 0.40,
        life_max: 0.8,
        size: 0.07,
        up: 6.0,
    }
}

pub fn straw_spec() -> ParticleSpec {
    ParticleSpec {
        color: [0.82, 0.74, 0.42],
        color_b: [0.72, 0.66, 0.36],
        speed: 8.0,
        cone: 0.8,
        side: 0.0,
        rate: 1,
        life_min: 0.5,
        life_max: 1.2,
        size: 0.08,
        up: 5.0,
    }
}

/// Future combine: pale gold straw / chaff from the rear.
#[allow(dead_code)]
pub fn combine_spec() -> ParticleSpec {
    ParticleSpec {
        color: [0.84, 0.72, 0.32],
        color_b: [0.76, 0.66, 0.28],
        speed: 12.0,
        cone: 0.45,
        side: 0.0,
        rate: 3,
        life_min: 0.5,
        life_max: 1.2,
        size: 0.08,
        up: 3.0,
    }
}

/// SoA pool.
#[derive(Debug, Default)]
pub struct ParticlePool {
    pub x: Vec<f32>,
    pub y: Vec<f32>,
    pub z: Vec<f32>,
    pub vx: Vec<f32>,
    pub vy: Vec<f32>,
    pub vz: Vec<f32>,
    pub life: Vec<f32>,
    pub size: Vec<f32>,
    pub color: Vec<[f32; 3]>,
    /// Ground Y of the column, cubes. Killed when the particle falls through it.
    pub ground: Vec<f32>,
    pub spawned_frame: u32,
    enabled: bool,
}

/// Draw record for the instanced pass.
#[derive(Debug, Clone, Copy)]
pub struct ParticleDraw {
    pub pos: [f32; 3],
    pub size: f32,
    pub color: [f32; 3],
}

impl ParticlePool {
    pub fn new() -> Self {
        Self {
            enabled: true,
            ..Self::default()
        }
    }

    pub fn set_enabled(&mut self, on: bool) {
        self.enabled = on;
        if !on {
            self.clear();
        }
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn live(&self) -> usize {
        self.x.len()
    }

    pub fn clear(&mut self) {
        self.x.clear();
        self.y.clear();
        self.z.clear();
        self.vx.clear();
        self.vy.clear();
        self.vz.clear();
        self.life.clear();
        self.size.clear();
        self.color.clear();
        self.ground.clear();
    }

    /// Spawn from this frame's column conversions. `heading` is yaw.
    /// `eye` culls beyond [`SPAWN_RANGE`]. `ground` looks up solid Y.
    pub fn emit(
        &mut self,
        events: &[WorkEvent],
        eye: [f32; 3],
        forward: [f32; 3],
        heading: f32,
        wet: f32,
        mut ground_y: impl FnMut(i32, i32) -> Option<i32>,
    ) {
        self.spawned_frame = 0;
        if !self.enabled {
            return;
        }
        for ev in events {
            if self.spawned_frame as usize >= SPAWN_CAP || self.live() >= LIVE_CAP {
                break;
            }
            let px = ev.x as f32 + 0.5;
            let pz = ev.z as f32 + 0.5;
            let dx = px - eye[0];
            let dz = pz - eye[2];
            if dx * dx + dz * dz > SPAWN_RANGE * SPAWN_RANGE {
                continue;
            }
            // Behind the camera or well outside the view: skip.
            let ahead = dx * forward[0] + dz * forward[2];
            if ahead < -8.0 {
                continue;
            }
            let Some(gy) = ground_y(ev.x, ev.z) else {
                continue;
            };
            match ev.kind {
                AttachmentKind::Plough => {
                    self.burst(
                        px,
                        gy as f32 + 1.0,
                        pz,
                        heading,
                        plough_spec(wet),
                        ev.x,
                        ev.z,
                    );
                }
                AttachmentKind::Mower => {
                    self.burst(px, gy as f32 + 1.2, pz, heading, mower_spec(), ev.x, ev.z);
                }
                AttachmentKind::Harrow | AttachmentKind::Cultivator => {
                    self.burst(px, gy as f32 + 1.0, pz, heading, harrow_spec(), ev.x, ev.z);
                    if ev.had_residue {
                        self.burst(px, gy as f32 + 1.1, pz, heading, straw_spec(), ev.x, ev.z);
                    }
                }
                _ => {}
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn burst(
        &mut self,
        x: f32,
        y: f32,
        z: f32,
        heading: f32,
        spec: ParticleSpec,
        ix: i32,
        iz: i32,
    ) {
        for k in 0..spec.rate {
            if self.spawned_frame as usize >= SPAWN_CAP || self.live() >= LIVE_CAP {
                return;
            }
            let h = hash(ix, iz, k);
            let side = heading + std::f32::consts::FRAC_PI_2 * spec.side;
            let yaw = side + (h - 0.5) * spec.cone * 2.0;
            let spd = spec.speed * (0.65 + 0.7 * hash(ix, iz, k + 9));
            let life = spec.life_min + (spec.life_max - spec.life_min) * hash(iz, ix, k + 3);
            let t = hash(ix + 3, iz, k);
            let color = [
                spec.color[0] + (spec.color_b[0] - spec.color[0]) * t,
                spec.color[1] + (spec.color_b[1] - spec.color[1]) * t,
                spec.color[2] + (spec.color_b[2] - spec.color[2]) * t,
            ];
            self.x.push(x);
            self.y.push(y);
            self.z.push(z);
            self.vx.push(yaw.sin() * spd);
            self.vy.push(spec.up * (0.6 + 0.8 * hash(ix, iz + 2, k)));
            self.vz.push(yaw.cos() * spd);
            self.life.push(life);
            self.size.push(spec.size);
            self.color.push(color);
            self.ground.push(y - 1.0);
            self.spawned_frame += 1;
        }
    }

    /// Ballistic step with drag. Drops particles that expire or fall to the ground.
    pub fn step(&mut self, dt: f32) {
        let dt = dt.clamp(0.0, 0.05);
        let drag = (1.0 - 2.4 * dt).max(0.0);
        let mut i = 0;
        while i < self.x.len() {
            self.life[i] -= dt;
            self.vy[i] -= 90.0 * dt;
            self.vx[i] *= drag;
            self.vy[i] *= drag;
            self.vz[i] *= drag;
            self.x[i] += self.vx[i] * dt;
            self.y[i] += self.vy[i] * dt;
            self.z[i] += self.vz[i] * dt;
            if self.life[i] <= 0.0 || self.y[i] <= self.ground[i] {
                self.swap_remove(i);
            } else {
                i += 1;
            }
        }
    }

    fn swap_remove(&mut self, i: usize) {
        self.x.swap_remove(i);
        self.y.swap_remove(i);
        self.z.swap_remove(i);
        self.vx.swap_remove(i);
        self.vy.swap_remove(i);
        self.vz.swap_remove(i);
        self.life.swap_remove(i);
        self.size.swap_remove(i);
        self.color.swap_remove(i);
        self.ground.swap_remove(i);
    }

    pub fn draws(&self) -> Vec<ParticleDraw> {
        (0..self.x.len())
            .map(|i| ParticleDraw {
                pos: [self.x[i], self.y[i], self.z[i]],
                size: self.size[i],
                color: self.color[i],
            })
            .collect()
    }
}

fn hash(x: i32, z: i32, salt: u32) -> f32 {
    crate::map::hash01(x, z, salt ^ 0xA5A5)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spawn_cap_and_ground_kill() {
        let mut pool = ParticlePool::new();
        let events: Vec<WorkEvent> = (0..200)
            .map(|i| WorkEvent {
                x: i,
                z: 0,
                kind: AttachmentKind::Mower,
                had_residue: false,
            })
            .collect();
        pool.emit(
            &events,
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            0.0,
            0.0,
            |_, _| Some(4),
        );
        assert!(pool.spawned_frame as usize <= SPAWN_CAP);
        assert!(pool.live() <= LIVE_CAP);
        for _ in 0..80 {
            pool.step(0.05);
        }
        assert_eq!(pool.live(), 0);
    }

    #[test]
    fn far_columns_do_not_spawn() {
        let mut pool = ParticlePool::new();
        let events = [WorkEvent {
            x: 10_000,
            z: 0,
            kind: AttachmentKind::Plough,
            had_residue: false,
        }];
        pool.emit(
            &events,
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            0.0,
            0.0,
            |_, _| Some(2),
        );
        assert_eq!(pool.live(), 0);
    }
}
