//! Gameplay "magic packets": compact binary bodies for the VXMP frame
//! (version check, player join/leave, skins, quantised poses).
//! OWNER: agent C. Byte layouts: `docs/multiplayer/PACKET_DESIGN.md`
//! ("Gameplay packets"). Little endian. Every decoder checks the exact
//! length and never panics.

use thiserror::Error;

/// `SessionEnd` reasons.
pub const END_SHUTDOWN: u8 = 0;
pub const END_KICKED: u8 = 1;

/// Longest `PlayerJoined` name.
pub const PLAYER_NAME_MAX: usize = 16;
/// `PoseBatch` entries per packet (max players is 4).
pub const POSE_BATCH_MAX: usize = 8;
/// `PoseUpdate` body length.
pub const POSE_LEN: usize = 15;
/// One `PoseBatch` entry: id + pose.
pub const POSE_ENTRY_LEN: usize = 1 + POSE_LEN;
/// Positions travel as i32 in 1/16 cube.
pub const POS_SCALE: f32 = 16.0;

const TAU: f32 = std::f32::consts::TAU;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum GameMsgError {
    #[error("bad body length {got} (expected {expected})")]
    BadLength { expected: usize, got: usize },
    #[error("invalid field: {0}")]
    BadValue(&'static str),
}

fn exact(body: &[u8], expected: usize) -> Result<(), GameMsgError> {
    if body.len() == expected {
        Ok(())
    } else {
        Err(GameMsgError::BadLength {
            expected,
            got: body.len(),
        })
    }
}

/// A pose as it travels: quantised.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WirePose {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub yaw: u16,
    /// bit0 = driving.
    pub flags: u8,
}

impl WirePose {
    pub const DRIVING: u8 = 1;

    pub fn from_parts(feet: [f32; 3], yaw: f32, driving: bool) -> Self {
        let q = |v: f32| (v * POS_SCALE).round() as i32; // `as` saturates, NaN -> 0
        let yaw = if yaw.is_finite() { yaw } else { 0.0 };
        let turns = (yaw.rem_euclid(TAU) / TAU * 65536.0).round() as u32;
        Self {
            x: q(feet[0]),
            y: q(feet[1]),
            z: q(feet[2]),
            yaw: (turns & 0xFFFF) as u16,
            flags: if driving { Self::DRIVING } else { 0 },
        }
    }

    pub fn to_parts(self) -> ([f32; 3], f32, bool) {
        (
            [
                self.x as f32 / POS_SCALE,
                self.y as f32 / POS_SCALE,
                self.z as f32 / POS_SCALE,
            ],
            self.yaw as f32 / 65536.0 * TAU,
            self.flags & Self::DRIVING != 0,
        )
    }

    fn write(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.x.to_le_bytes());
        out.extend_from_slice(&self.y.to_le_bytes());
        out.extend_from_slice(&self.z.to_le_bytes());
        out.extend_from_slice(&self.yaw.to_le_bytes());
        out.push(self.flags);
    }

    fn read(b: &[u8]) -> Self {
        // caller guarantees b.len() == POSE_LEN
        Self {
            x: i32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            y: i32::from_le_bytes([b[4], b[5], b[6], b[7]]),
            z: i32::from_le_bytes([b[8], b[9], b[10], b[11]]),
            yaw: u16::from_le_bytes([b[12], b[13]]),
            flags: b[14],
        }
    }
}

// --- ClientVersion (G→H) -------------------------------------------------

pub fn encode_client_version(build: u32) -> Vec<u8> {
    build.to_le_bytes().to_vec()
}

pub fn decode_client_version(body: &[u8]) -> Result<u32, GameMsgError> {
    exact(body, 4)?;
    Ok(u32::from_le_bytes([body[0], body[1], body[2], body[3]]))
}

// --- VersionVerdict (H→G) ------------------------------------------------

pub fn encode_version_verdict(host_build: u32, ok: bool) -> Vec<u8> {
    let mut v = host_build.to_le_bytes().to_vec();
    v.push(ok as u8);
    v
}

pub fn decode_version_verdict(body: &[u8]) -> Result<(u32, bool), GameMsgError> {
    exact(body, 5)?;
    let ok = match body[4] {
        0 => false,
        1 => true,
        _ => return Err(GameMsgError::BadValue("ok")),
    };
    Ok((u32::from_le_bytes([body[0], body[1], body[2], body[3]]), ok))
}

// --- PlayerJoined (H→G) --------------------------------------------------

pub fn encode_player_joined(id: u8, character: u8, name: &str) -> Vec<u8> {
    let name = &name.as_bytes()[..name.len().min(PLAYER_NAME_MAX)];
    let mut v = Vec::with_capacity(3 + name.len());
    v.push(id);
    v.push(character);
    v.push(name.len() as u8);
    v.extend_from_slice(name);
    v
}

pub fn decode_player_joined(body: &[u8]) -> Result<(u8, u8, String), GameMsgError> {
    if body.len() < 3 {
        return Err(GameMsgError::BadLength {
            expected: 3,
            got: body.len(),
        });
    }
    let len = body[2] as usize;
    if len == 0 || len > PLAYER_NAME_MAX {
        return Err(GameMsgError::BadValue("name_len"));
    }
    exact(body, 3 + len)?;
    let name = std::str::from_utf8(&body[3..])
        .map_err(|_| GameMsgError::BadValue("name"))?
        .to_owned();
    Ok((body[0], body[1], name))
}

// --- PlayerLeft (H→G) ----------------------------------------------------

pub fn encode_player_left(id: u8) -> Vec<u8> {
    vec![id]
}

pub fn decode_player_left(body: &[u8]) -> Result<u8, GameMsgError> {
    exact(body, 1)?;
    Ok(body[0])
}

// --- SkinChange ----------------------------------------------------------

/// Guest → host: `character u8`.
pub fn encode_skin_change(character: u8) -> Vec<u8> {
    vec![character]
}

pub fn decode_skin_change(body: &[u8]) -> Result<u8, GameMsgError> {
    exact(body, 1)?;
    Ok(body[0])
}

/// Host → guest: `id u8, character u8`.
pub fn encode_skin_changed(id: u8, character: u8) -> Vec<u8> {
    vec![id, character]
}

pub fn decode_skin_changed(body: &[u8]) -> Result<(u8, u8), GameMsgError> {
    exact(body, 2)?;
    Ok((body[0], body[1]))
}

// --- PoseUpdate (G→H) ----------------------------------------------------

pub fn encode_pose_update(pose: &WirePose) -> Vec<u8> {
    let mut v = Vec::with_capacity(POSE_LEN);
    pose.write(&mut v);
    v
}

pub fn decode_pose_update(body: &[u8]) -> Result<WirePose, GameMsgError> {
    exact(body, POSE_LEN)?;
    Ok(WirePose::read(body))
}

// --- PoseBatch (H→G) -----------------------------------------------------

/// At most [`POSE_BATCH_MAX`] entries are encoded; extras are dropped.
pub fn encode_pose_batch(entries: &[(u8, WirePose)]) -> Vec<u8> {
    let n = entries.len().min(POSE_BATCH_MAX);
    let mut v = Vec::with_capacity(1 + n * POSE_ENTRY_LEN);
    v.push(n as u8);
    for (id, pose) in &entries[..n] {
        v.push(*id);
        pose.write(&mut v);
    }
    v
}

pub fn decode_pose_batch(body: &[u8]) -> Result<Vec<(u8, WirePose)>, GameMsgError> {
    let Some(&count) = body.first() else {
        return Err(GameMsgError::BadLength {
            expected: 1,
            got: 0,
        });
    };
    let count = count as usize;
    if count > POSE_BATCH_MAX {
        return Err(GameMsgError::BadValue("count"));
    }
    exact(body, 1 + count * POSE_ENTRY_LEN)?;
    Ok(body[1..]
        .chunks_exact(POSE_ENTRY_LEN)
        .map(|c| (c[0], WirePose::read(&c[1..])))
        .collect())
}

// --- SessionEnd (H→G) ----------------------------------------------------

pub fn encode_session_end(reason: u8) -> Vec<u8> {
    vec![reason]
}

pub fn decode_session_end(body: &[u8]) -> Result<u8, GameMsgError> {
    exact(body, 1)?;
    Ok(body[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simple_roundtrips() {
        assert_eq!(decode_client_version(&encode_client_version(132)), Ok(132));
        assert_eq!(
            decode_version_verdict(&encode_version_verdict(7, true)),
            Ok((7, true))
        );
        assert_eq!(
            decode_version_verdict(&encode_version_verdict(7, false)),
            Ok((7, false))
        );
        assert_eq!(
            decode_player_joined(&encode_player_joined(2, 3, "Farmer01")),
            Ok((2, 3, "Farmer01".to_string()))
        );
        assert_eq!(decode_player_left(&encode_player_left(3)), Ok(3));
        assert_eq!(decode_skin_change(&encode_skin_change(4)), Ok(4));
        assert_eq!(decode_skin_changed(&encode_skin_changed(1, 4)), Ok((1, 4)));
        assert_eq!(decode_session_end(&encode_session_end(END_KICKED)), Ok(1));
    }

    #[test]
    fn layouts_are_exact() {
        assert_eq!(encode_client_version(0x0102_0304), vec![4, 3, 2, 1]);
        assert_eq!(
            encode_player_joined(1, 2, "Abcd"),
            vec![1, 2, 4, b'A', b'b', b'c', b'd']
        );
        let p = WirePose::from_parts([1.0, 2.0, 3.0], 0.0, true);
        let b = encode_pose_update(&p);
        assert_eq!(b.len(), 15);
        assert_eq!(&b[0..4], &16i32.to_le_bytes());
        assert_eq!(b[14], 1);
    }

    #[test]
    fn pose_quantisation_roundtrip_within_tolerance() {
        let feet = [123.456, -7.25, 9000.01];
        let yaw = 2.5f32;
        let p = WirePose::from_parts(feet, yaw, false);
        let (f, y, d) = p.to_parts();
        for i in 0..3 {
            assert!((f[i] - feet[i]).abs() <= 1.0 / 32.0 + 1e-3, "{i}");
        }
        assert!((y - yaw).abs() < 2.0 * TAU / 65536.0);
        assert!(!d);
        // wrap negative yaw, NaN safe
        let q = WirePose::from_parts([f32::NAN, f32::INFINITY, 0.0], -0.5, true);
        assert_eq!(q.x, 0);
        assert_eq!(q.y, i32::MAX);
        assert!(q.to_parts().1 > 5.0);
        assert!(WirePose::from_parts([0.0; 3], f32::NAN, false).yaw == 0);
    }

    #[test]
    fn pose_batch_roundtrip_and_limits() {
        let p = |n: i32| WirePose {
            x: n,
            y: -n,
            z: n * 2,
            yaw: n as u16,
            flags: 1,
        };
        let e = vec![(0u8, p(1)), (2, p(2)), (3, p(300))];
        let b = encode_pose_batch(&e);
        assert_eq!(b.len(), 1 + 3 * 16);
        assert_eq!(decode_pose_batch(&b).unwrap(), e);
        assert_eq!(decode_pose_batch(&encode_pose_batch(&[])).unwrap(), vec![]);
        let many: Vec<_> = (0..12).map(|i| (i as u8, p(i))).collect();
        assert_eq!(
            decode_pose_batch(&encode_pose_batch(&many)).unwrap().len(),
            8
        );
        let mut bad = vec![9u8];
        bad.extend(vec![0; 9 * 16]);
        assert!(decode_pose_batch(&bad).is_err());
    }

    #[test]
    fn malformed_bodies_are_rejected_not_panicking() {
        assert!(decode_client_version(&[]).is_err());
        assert!(decode_client_version(&[0; 5]).is_err());
        assert!(decode_version_verdict(&[0; 4]).is_err());
        assert!(decode_version_verdict(&[0, 0, 0, 0, 2]).is_err());
        assert!(decode_player_joined(&[]).is_err());
        assert!(decode_player_joined(&[1, 1]).is_err());
        assert!(decode_player_joined(&[1, 1, 0]).is_err());
        assert!(decode_player_joined(&[1, 1, 5, b'a']).is_err());
        assert!(decode_player_joined(&[1, 1, 2, b'a', b'b', b'c']).is_err());
        assert!(decode_player_joined(&[1, 1, 2, 0xFF, 0xFE]).is_err());
        assert!(
            decode_player_joined(&[1, 1, 17, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])
                .is_err()
        );
        assert!(decode_player_left(&[]).is_err());
        assert!(decode_player_left(&[1, 2]).is_err());
        assert!(decode_skin_change(&[]).is_err());
        assert!(decode_skin_changed(&[1]).is_err());
        assert!(decode_pose_update(&[0; 14]).is_err());
        assert!(decode_pose_update(&[0; 16]).is_err());
        assert!(decode_pose_batch(&[]).is_err());
        assert!(decode_pose_batch(&[1]).is_err());
        assert!(decode_pose_batch(&[0, 0]).is_err());
        assert!(decode_session_end(&[]).is_err());
    }
}

// --- Vehicle sync (contract: AI/FARMS_MP_PLAN.md; OWNER W2) -----------------
// Field shapes are the contract; W2 may add fields and owns the quantised
// wire layout (documented in docs/multiplayer/PACKET_DESIGN.md).

/// One driven train: the vehicle the driver sits in and what it tows/carries.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TrainState {
    pub vehicle: u32,
    /// Feet/body position in cubes.
    pub pos: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    /// m/s, signed.
    pub speed: f32,
    /// -1..1.
    pub steer: f32,
    /// bit0 engine on, bit1 lights, bit2 beacon, bit3 working.
    pub flags: u8,
    pub parts: Vec<TrainPart>,
}

/// An implement / header / trailer moving with a train.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TrainPart {
    pub vehicle: u32,
    pub pos: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    /// bit0 lowered, bit1 powered, bit2 unloading.
    pub flags: u8,
    /// 0..1 fold / lift.
    pub fold: f32,
    /// Fill 0..1 (hopper, tank, trailer).
    pub fill: f32,
}

/// One tick of field work, replayed by every other client through the same
/// `voxel_field` call the driver made (`kind` selects which).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FieldOp {
    pub kind: u8,
    pub arg: u8,
    pub prev: [f32; 4],
    pub cur: [f32; 4],
    pub yaw: f32,
}
