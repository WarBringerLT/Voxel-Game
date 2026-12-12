//! Tyre sink and leave-world dirt while driving mud or fresh plough.

use voxel_bricks::BrickMap;
use voxel_debris::DebrisStore;

use crate::map::{Cover, FieldMap, hash01};

/// How a tyre sits on the current cover.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TyreResponse {
    /// Cubes the tyre sinks below the solid top.
    pub sink_cubes: f32,
    /// Dirt cubes to try to spawn this tick while moving.
    pub dirt_per_tick: u32,
    /// Horizontal speed scale (mud / plough drag).
    pub speed_scale: f32,
}

/// One kicked dirt cube (debug / tests).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DirtKick {
    pub pos: [f32; 3],
}

const MAX_DIRT_LIVE: usize = 192;

pub fn tyre_response_for(cover: Option<Cover>) -> TyreResponse {
    match cover {
        Some(Cover::Mud) => TyreResponse {
            sink_cubes: 4.0,
            dirt_per_tick: 6,
            speed_scale: 0.72,
        },
        Some(Cover::Ploughed) => TyreResponse {
            sink_cubes: 3.0,
            dirt_per_tick: 5,
            speed_scale: 0.78,
        },
        Some(Cover::Harrowed) => TyreResponse {
            sink_cubes: 1.0,
            dirt_per_tick: 1,
            speed_scale: 0.92,
        },
        Some(Cover::Harvested) => TyreResponse {
            sink_cubes: 0.5,
            dirt_per_tick: 0,
            speed_scale: 1.0,
        },
        _ => TyreResponse {
            sink_cubes: 0.0,
            dirt_per_tick: 0,
            speed_scale: 1.0,
        },
    }
}

impl FieldMap {
    pub fn tyre_response(&self, x: i32, z: i32) -> TyreResponse {
        tyre_response_for(self.cover(x, z))
    }

    /// Average sink under a pair of rear tyres.
    pub fn axle_sink(&self, x: f32, z: f32, yaw: f32, half_track: f32) -> f32 {
        let rx = yaw.cos();
        let rz = -yaw.sin();
        let left = self.tyre_response(
            (x - rx * half_track).floor() as i32,
            (z - rz * half_track).floor() as i32,
        );
        let right = self.tyre_response(
            (x + rx * half_track).floor() as i32,
            (z + rz * half_track).floor() as i32,
        );
        0.5 * (left.sink_cubes + right.sink_cubes)
    }
}

/// Pose used to kick leave-world dirt while a vehicle is moving.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DriveDirt {
    pub x: f32,
    pub z: f32,
    pub yaw: f32,
    pub speed: f32,
    pub tick: u64,
}

/// Spawn cheap leave-world dirt behind a moving vehicle. Caps live cubes.
pub fn kick_drive_dirt(
    fields: &FieldMap,
    world: &BrickMap,
    debris: &mut DebrisStore,
    drive: DriveDirt,
) -> usize {
    if drive.speed.abs() < 2.0 {
        return 0;
    }
    let x = drive.x;
    let z = drive.z;
    let yaw = drive.yaw;
    let resp = fields.tyre_response(x.floor() as i32, z.floor() as i32);
    if resp.dirt_per_tick == 0 {
        return 0;
    }
    if debris.len() >= MAX_DIRT_LIVE {
        debris.retain(|c| c.state != voxel_debris::DebrisState::Settling);
        if debris.len() >= MAX_DIRT_LIVE {
            return 0;
        }
    }
    let Some(top) = world.max_solid_y(x.floor() as i32, z.floor() as i32) else {
        return 0;
    };
    let block = match fields.cover(x.floor() as i32, z.floor() as i32) {
        Some(Cover::Mud) => fields.palette().soil_mud,
        Some(Cover::Ploughed) => fields.palette().soil_ploughed,
        Some(Cover::Harrowed) => fields.palette().soil_harrowed,
        _ => fields.palette().dirt,
    };
    let back_x = -yaw.sin();
    let back_z = -yaw.cos();
    let mut spawned = 0;
    for i in 0..resp.dirt_per_tick {
        if debris.len() >= MAX_DIRT_LIVE {
            break;
        }
        let j = hash01(x as i32, z as i32, drive.tick as u32 + i);
        let side = (j - 0.5) * 10.0;
        let px = x + back_x * (4.0 + j * 6.0) + yaw.cos() * side;
        let pz = z + back_z * (4.0 + j * 6.0) - yaw.sin() * side;
        let py = top as f32 + 1.5 + j * 3.0;
        let vx = back_x * (18.0 + drive.speed * 0.15) + (j - 0.5) * 12.0;
        let vy = 22.0 + j * 18.0;
        let vz = back_z * (18.0 + drive.speed * 0.15) + (0.5 - j) * 12.0;
        debris.spawn(block.max(1), [px, py, pz], [vx, vy, vz]);
        spawned += 1;
    }
    spawned
}
