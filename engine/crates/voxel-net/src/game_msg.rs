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

// --- Farm / vehicle sync (contract: AI/FARMS_MP_PLAN.md; OWNER W2) ----------
// Byte layouts: docs/multiplayer/PACKET_DESIGN.md ("Farm and vehicle sync").

/// Largest opaque body (host → guest snapshots), reassembled from chunks.
pub const BLOB_MAX: usize = 4 * 1024 * 1024;
/// Largest opaque body a guest may send (requests, events).
pub const GUEST_BLOB_MAX: usize = 256 * 1024;
/// Bodies above this go out as `FLAG_CHUNK` frames.
pub const BLOB_INLINE_MAX: usize = 100 * 1024;
/// Parts per `Train`.
pub const TRAIN_PARTS_MAX: usize = 8;
/// Ops per `FieldOps` frame (senders split bigger batches).
pub const FIELD_OPS_MAX: usize = 512;
/// Seats per `Occupancy`.
pub const OCCUPANCY_MAX: usize = 64;
/// Longest string in a sync message.
pub const TEXT_MAX: usize = 255;
/// `Train` header length (before the parts).
pub const TRAIN_HEAD_LEN: usize = 27;
/// One `TrainPart`.
pub const TRAIN_PART_LEN: usize = 25;
/// One `FieldOp`.
pub const FIELD_OP_LEN: usize = 40;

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
    /// bit0 engine on, bit1 lights, bit2 beacon, bit3 working, bit4 auger
    /// out, bit5 dumping, bit6 header down, bit7 header on (combine).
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

/// `FieldOp::kind`: `FieldMap::work_bar(prev, cur, kind = arg & 15, yaw)`,
/// seed crop `arg >> 4` (0 none) around it.
pub const OP_WORK_BAR: u8 = 1;
/// `FieldMap::collect_bar(prev, cur, yaw, room_l = extra)`.
pub const OP_COLLECT_BAR: u8 = 2;
/// `FieldMap::harvest_bar(prev, cur, yaw, room_l = extra, crops = bitmask arg)`
/// (bit n = crop id n + 1).
pub const OP_HARVEST_BAR: u8 = 3;

/// One call of field work, replayed by every other client through the same
/// `voxel_field` call the driver made (`kind` selects which). Values are
/// grid-snapped by the sender before it makes the call itself, so both
/// sides see the same numbers ([`snap_pos`], [`snap_yaw`]).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FieldOp {
    pub kind: u8,
    pub arg: u8,
    /// Bar ends before: `[x0, z0, x1, z1]`.
    pub prev: [f32; 4],
    /// Bar ends now.
    pub cur: [f32; 4],
    pub yaw: f32,
    /// Litre room for collect / harvest.
    pub extra: f32,
}

/// Snaps a world coordinate to the wire grid (1/16 cube).
pub fn snap_pos(v: f32) -> f32 {
    if v.is_finite() {
        ((v * POS_SCALE).round() as i32) as f32 / POS_SCALE
    } else {
        0.0
    }
}

/// Snaps an angle to the wire grid (2π/65536), range (-π, π].
pub fn snap_yaw(a: f32) -> f32 {
    ang_dq(ang_q(a))
}

fn ang_q(a: f32) -> u16 {
    let a = if a.is_finite() { a } else { 0.0 };
    ((a.rem_euclid(TAU) / TAU * 65536.0).round() as u32 & 0xFFFF) as u16
}

fn ang_dq(q: u16) -> f32 {
    let a = q as f32 / 65536.0 * TAU;
    if a > std::f32::consts::PI { a - TAU } else { a }
}

fn q_pos(v: f32) -> i32 {
    (if v.is_finite() { v } else { 0.0 } * POS_SCALE).round() as i32
}

fn unit_q(v: f32) -> u8 {
    (if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    } * 255.0)
        .round() as u8
}

fn put_i32(out: &mut Vec<u8>, v: i32) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn rd_u16(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn rd_u32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn rd_i32(b: &[u8], at: usize) -> i32 {
    rd_u32(b, at) as i32
}

fn rd_f32(b: &[u8], at: usize) -> f32 {
    f32::from_bits(rd_u32(b, at))
}

fn rd_pos(b: &[u8], at: usize) -> f32 {
    rd_i32(b, at) as f32 / POS_SCALE
}

// --- opaque bodies --------------------------------------------------------

/// `len u32` + bytes. Callers chunk bodies above [`BLOB_INLINE_MAX`].
pub fn encode_blob(body: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(4 + body.len());
    v.extend_from_slice(&(body.len() as u32).to_le_bytes());
    v.extend_from_slice(body);
    v
}

/// Exact-length check; `max` caps the declared length.
pub fn decode_blob(body: &[u8], max: usize) -> Result<&[u8], GameMsgError> {
    if body.len() < 4 {
        return Err(GameMsgError::BadLength {
            expected: 4,
            got: body.len(),
        });
    }
    let len = rd_u32(body, 0) as usize;
    if len > max {
        return Err(GameMsgError::BadValue("blob too large"));
    }
    exact(body, 4 + len)?;
    Ok(&body[4..])
}

/// `id u16` + blob.
pub fn encode_id_blob(id: u16, body: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(6 + body.len());
    v.extend_from_slice(&id.to_le_bytes());
    v.extend_from_slice(&encode_blob(body));
    v
}

pub fn decode_id_blob(body: &[u8], max: usize) -> Result<(u16, &[u8]), GameMsgError> {
    if body.len() < 2 {
        return Err(GameMsgError::BadLength {
            expected: 2,
            got: body.len(),
        });
    }
    Ok((rd_u16(body, 0), decode_blob(&body[2..], max)?))
}

// --- strings ----------------------------------------------------------------

fn put_text(out: &mut Vec<u8>, text: &str) {
    let mut end = text.len().min(TEXT_MAX);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    out.push(end as u8);
    out.extend_from_slice(&text.as_bytes()[..end]);
}

/// `len u8` + UTF-8 (cut at a character boundary past 255 bytes).
pub fn encode_text(text: &str) -> Vec<u8> {
    let mut v = Vec::new();
    put_text(&mut v, text);
    v
}

/// Reads one text at `at`; returns it and the end offset.
fn read_text(b: &[u8], at: usize) -> Result<(String, usize), GameMsgError> {
    let Some(&len) = b.get(at) else {
        return Err(GameMsgError::BadLength {
            expected: at + 1,
            got: b.len(),
        });
    };
    let end = at + 1 + len as usize;
    let Some(raw) = b.get(at + 1..end) else {
        return Err(GameMsgError::BadLength {
            expected: end,
            got: b.len(),
        });
    };
    let s = std::str::from_utf8(raw).map_err(|_| GameMsgError::BadValue("text"))?;
    Ok((s.to_owned(), end))
}

pub fn decode_text(body: &[u8]) -> Result<String, GameMsgError> {
    let (s, end) = read_text(body, 0)?;
    exact(body, end)?;
    Ok(s)
}

/// `ok u8` + text (`DevReply`).
pub fn encode_flag_text(ok: bool, text: &str) -> Vec<u8> {
    let mut v = vec![ok as u8];
    put_text(&mut v, text);
    v
}

pub fn decode_flag_text(body: &[u8]) -> Result<(bool, String), GameMsgError> {
    let ok = match body.first() {
        Some(0) => false,
        Some(1) => true,
        Some(_) => return Err(GameMsgError::BadValue("ok")),
        None => {
            return Err(GameMsgError::BadLength {
                expected: 1,
                got: 0,
            });
        }
    };
    let (s, end) = read_text(body, 1)?;
    exact(body, end)?;
    Ok((ok, s))
}

/// `id u16`, `ok u8`, text (`EconReply`).
pub fn encode_econ_reply(id: u16, ok: bool, text: &str) -> Vec<u8> {
    let mut v = id.to_le_bytes().to_vec();
    v.extend_from_slice(&encode_flag_text(ok, text));
    v
}

pub fn decode_econ_reply(body: &[u8]) -> Result<(u16, bool, String), GameMsgError> {
    if body.len() < 2 {
        return Err(GameMsgError::BadLength {
            expected: 2,
            got: body.len(),
        });
    }
    let (ok, text) = decode_flag_text(&body[2..])?;
    Ok((rd_u16(body, 0), ok, text))
}

// --- Occupy / Vacate / Occupancy ----------------------------------------------

pub fn encode_vehicle_id(vehicle: u32) -> Vec<u8> {
    vehicle.to_le_bytes().to_vec()
}

pub fn decode_vehicle_id(body: &[u8]) -> Result<u32, GameMsgError> {
    exact(body, 4)?;
    Ok(rd_u32(body, 0))
}

/// `count u8` (≤ 64), `(vehicle u32, peer u8)` each; extras are dropped.
pub fn encode_occupancy(seats: &[(u32, u8)]) -> Vec<u8> {
    let n = seats.len().min(OCCUPANCY_MAX);
    let mut v = Vec::with_capacity(1 + n * 5);
    v.push(n as u8);
    for (vehicle, peer) in &seats[..n] {
        v.extend_from_slice(&vehicle.to_le_bytes());
        v.push(*peer);
    }
    v
}

pub fn decode_occupancy(body: &[u8]) -> Result<Vec<(u32, u8)>, GameMsgError> {
    let Some(&count) = body.first() else {
        return Err(GameMsgError::BadLength {
            expected: 1,
            got: 0,
        });
    };
    let count = count as usize;
    if count > OCCUPANCY_MAX {
        return Err(GameMsgError::BadValue("count"));
    }
    exact(body, 1 + count * 5)?;
    Ok(body[1..]
        .chunks_exact(5)
        .map(|c| (rd_u32(c, 0), c[4]))
        .collect())
}

// --- Train --------------------------------------------------------------------

/// Quantised: pos i32 1/16 cube, angles u16, speed i16 (1/128 m/s), steer
/// i8, fold / fill u8. At most [`TRAIN_PARTS_MAX`] parts are encoded.
pub fn encode_train(t: &TrainState) -> Vec<u8> {
    let n = t.parts.len().min(TRAIN_PARTS_MAX);
    let mut v = Vec::with_capacity(TRAIN_HEAD_LEN + n * TRAIN_PART_LEN);
    v.extend_from_slice(&t.vehicle.to_le_bytes());
    for c in t.pos {
        put_i32(&mut v, q_pos(c));
    }
    for a in [t.yaw, t.pitch, t.roll] {
        v.extend_from_slice(&ang_q(a).to_le_bytes());
    }
    let speed = if t.speed.is_finite() { t.speed } else { 0.0 };
    v.extend_from_slice(&((speed * 128.0).round().clamp(-32767.0, 32767.0) as i16).to_le_bytes());
    let steer = if t.steer.is_finite() { t.steer } else { 0.0 };
    v.push(((steer * 127.0).round().clamp(-127.0, 127.0) as i8) as u8);
    v.push(t.flags);
    v.push(n as u8);
    for p in &t.parts[..n] {
        v.extend_from_slice(&p.vehicle.to_le_bytes());
        for c in p.pos {
            put_i32(&mut v, q_pos(c));
        }
        for a in [p.yaw, p.pitch, p.roll] {
            v.extend_from_slice(&ang_q(a).to_le_bytes());
        }
        v.push(p.flags);
        v.push(unit_q(p.fold));
        v.push(unit_q(p.fill));
    }
    v
}

pub fn decode_train(b: &[u8]) -> Result<TrainState, GameMsgError> {
    if b.len() < TRAIN_HEAD_LEN {
        return Err(GameMsgError::BadLength {
            expected: TRAIN_HEAD_LEN,
            got: b.len(),
        });
    }
    let n = b[TRAIN_HEAD_LEN - 1] as usize;
    if n > TRAIN_PARTS_MAX {
        return Err(GameMsgError::BadValue("parts"));
    }
    exact(b, TRAIN_HEAD_LEN + n * TRAIN_PART_LEN)?;
    let parts = b[TRAIN_HEAD_LEN..]
        .chunks_exact(TRAIN_PART_LEN)
        .map(|c| TrainPart {
            vehicle: rd_u32(c, 0),
            pos: [rd_pos(c, 4), rd_pos(c, 8), rd_pos(c, 12)],
            yaw: ang_dq(rd_u16(c, 16)),
            pitch: ang_dq(rd_u16(c, 18)),
            roll: ang_dq(rd_u16(c, 20)),
            flags: c[22],
            fold: c[23] as f32 / 255.0,
            fill: c[24] as f32 / 255.0,
        })
        .collect();
    Ok(TrainState {
        vehicle: rd_u32(b, 0),
        pos: [rd_pos(b, 4), rd_pos(b, 8), rd_pos(b, 12)],
        yaw: ang_dq(rd_u16(b, 16)),
        pitch: ang_dq(rd_u16(b, 18)),
        roll: ang_dq(rd_u16(b, 20)),
        speed: (rd_u16(b, 22) as i16) as f32 / 128.0,
        steer: (b[24] as i8) as f32 / 127.0,
        flags: b[25],
        parts,
    })
}

// --- FieldOps -------------------------------------------------------------------

/// `count u16`, then per op `kind u8, arg u8, prev 4×i32, cur 4×i32, yaw u16,
/// extra f32` (40 B). At most [`FIELD_OPS_MAX`] ops are encoded; callers
/// split bigger batches.
pub fn encode_field_ops(ops: &[FieldOp]) -> Vec<u8> {
    let n = ops.len().min(FIELD_OPS_MAX);
    let mut v = Vec::with_capacity(2 + n * FIELD_OP_LEN);
    v.extend_from_slice(&(n as u16).to_le_bytes());
    for op in &ops[..n] {
        v.push(op.kind);
        v.push(op.arg);
        for c in op.prev.iter().chain(&op.cur) {
            put_i32(&mut v, q_pos(*c));
        }
        v.extend_from_slice(&ang_q(op.yaw).to_le_bytes());
        let extra = if op.extra.is_finite() { op.extra } else { 0.0 };
        v.extend_from_slice(&extra.to_bits().to_le_bytes());
    }
    v
}

pub fn decode_field_ops(b: &[u8]) -> Result<Vec<FieldOp>, GameMsgError> {
    if b.len() < 2 {
        return Err(GameMsgError::BadLength {
            expected: 2,
            got: b.len(),
        });
    }
    let n = rd_u16(b, 0) as usize;
    if n > FIELD_OPS_MAX {
        return Err(GameMsgError::BadValue("count"));
    }
    exact(b, 2 + n * FIELD_OP_LEN)?;
    Ok(b[2..]
        .chunks_exact(FIELD_OP_LEN)
        .map(|c| {
            let g = |i: usize| rd_pos(c, 2 + i * 4);
            FieldOp {
                kind: c[0],
                arg: c[1],
                prev: [g(0), g(1), g(2), g(3)],
                cur: [g(4), g(5), g(6), g(7)],
                yaw: ang_dq(rd_u16(c, 34)),
                extra: rd_f32(c, 36),
            }
        })
        .collect())
}

#[cfg(test)]
mod sync_tests {
    use super::*;

    fn train() -> TrainState {
        TrainState {
            vehicle: 7,
            pos: [-3080.25, 26.0, 1234.5],
            yaw: -2.5,
            pitch: 0.05,
            roll: -0.04,
            speed: -3.25,
            steer: 0.5,
            flags: 0b1010_0101,
            parts: vec![
                TrainPart {
                    vehicle: 11,
                    pos: [1.0, 2.0, 3.0],
                    yaw: 3.0,
                    pitch: 0.0,
                    roll: 0.1,
                    flags: 5,
                    fold: 1.0,
                    fill: 0.5,
                };
                3
            ],
        }
    }

    #[test]
    fn train_roundtrips_within_quantisation() {
        let t = train();
        let b = encode_train(&t);
        assert_eq!(b.len(), TRAIN_HEAD_LEN + 3 * TRAIN_PART_LEN);
        let d = decode_train(&b).unwrap();
        assert_eq!(d.vehicle, 7);
        assert_eq!(d.flags, t.flags);
        assert_eq!(d.parts.len(), 3);
        for i in 0..3 {
            assert!((d.pos[i] - t.pos[i]).abs() <= 1.0 / 32.0 + 1e-3);
        }
        assert!((d.yaw - t.yaw).abs() < 1e-3 && (d.roll - t.roll).abs() < 1e-3);
        assert!((d.speed - t.speed).abs() < 0.01 && (d.steer - t.steer).abs() < 0.01);
        assert!((d.parts[0].fold - 1.0).abs() < 0.01 && (d.parts[0].fill - 0.5).abs() < 0.01);
        assert_eq!(d.parts[0].vehicle, 11);
        // Re-encoding the decoded value is byte-stable.
        assert_eq!(encode_train(&d), b);
    }

    #[test]
    fn train_limits_and_garbage() {
        let mut t = train();
        t.parts = vec![TrainPart::default(); 12];
        assert_eq!(decode_train(&encode_train(&t)).unwrap().parts.len(), 8);
        let mut b = encode_train(&train());
        assert!(decode_train(&b[..b.len() - 1]).is_err());
        b[TRAIN_HEAD_LEN - 1] = 9;
        assert!(decode_train(&b).is_err());
        assert!(decode_train(&[]).is_err());
        let nan = TrainState {
            pos: [f32::NAN, f32::INFINITY, 0.0],
            speed: f32::NAN,
            ..Default::default()
        };
        assert!(decode_train(&encode_train(&nan)).is_ok());
    }

    #[test]
    fn field_ops_roundtrip_exactly_on_the_grid() {
        let op = FieldOp {
            kind: OP_WORK_BAR,
            arg: 0x41,
            prev: [snap_pos(1.3), snap_pos(2.7), snap_pos(-9.1), 4.0],
            cur: [snap_pos(5.55), 6.0, 7.25, snap_pos(8.9)],
            yaw: snap_yaw(1.234),
            extra: 12.5,
        };
        let b = encode_field_ops(&[op.clone(), op.clone()]);
        assert_eq!(b.len(), 2 + 2 * FIELD_OP_LEN);
        let d = decode_field_ops(&b).unwrap();
        assert_eq!(d, vec![op.clone(), op]);
        assert!(decode_field_ops(&b[..b.len() - 1]).is_err());
        assert!(decode_field_ops(&[0xFF, 0xFF]).is_err());
        assert_eq!(decode_field_ops(&encode_field_ops(&[])).unwrap(), vec![]);
    }

    #[test]
    fn snap_is_idempotent() {
        for v in [0.0, 1.0 / 3.0, -77.77, 123456.7] {
            assert_eq!(snap_pos(snap_pos(v)), snap_pos(v));
        }
        for a in [0.0, 1.0, -1.0, 3.1, 6.0, -6.0] {
            assert_eq!(snap_yaw(snap_yaw(a)), snap_yaw(a));
        }
    }

    #[test]
    fn blobs_text_and_seats() {
        let b = encode_blob(&[1, 2, 3]);
        assert_eq!(decode_blob(&b, 10).unwrap(), &[1, 2, 3]);
        assert!(decode_blob(&b, 2).is_err());
        assert!(decode_blob(&b[..5], 10).is_err());
        assert!(decode_blob(&[0xFF; 4], BLOB_MAX).is_err());
        let enc = encode_id_blob(9, &[4, 5]);
        let (id, body) = decode_id_blob(&enc, 10).unwrap();
        assert_eq!((id, body), (9, &[4u8, 5][..]));
        assert_eq!(decode_text(&encode_text("héllo")).unwrap(), "héllo");
        let long = "é".repeat(200);
        let t = decode_text(&encode_text(&long)).unwrap();
        assert!(t.len() <= 255 && long.starts_with(&t));
        assert!(decode_text(&[3, b'a']).is_err());
        assert!(decode_text(&[2, 0xFF, 0xFE]).is_err());
        assert!(decode_text(&[]).is_err());
        assert_eq!(
            decode_flag_text(&encode_flag_text(true, "ok")).unwrap(),
            (true, "ok".into())
        );
        assert!(decode_flag_text(&[2, 0]).is_err());
        assert_eq!(
            decode_econ_reply(&encode_econ_reply(513, false, "no")).unwrap(),
            (513, false, "no".into())
        );
        assert_eq!(decode_vehicle_id(&encode_vehicle_id(1005)).unwrap(), 1005);
        assert!(decode_vehicle_id(&[1, 2]).is_err());
        let seats = vec![(1u32, 0u8), (1000, 2)];
        assert_eq!(decode_occupancy(&encode_occupancy(&seats)).unwrap(), seats);
        assert!(decode_occupancy(&[2, 0, 0, 0, 0, 0]).is_err());
        assert!(decode_occupancy(&[65]).is_err());
    }
}
