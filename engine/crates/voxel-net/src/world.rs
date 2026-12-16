//! Open-world sync messages: `WorldInfo`, `WorldReady`, map image and `WorldStatus` bodies.
//!
//! Byte-exact layouts: PACKET_DESIGN.md section "World sync (open world)". All integers and
//! floats are little endian. Decoders never panic on untrusted input and never allocate more
//! than the input can justify (`count * min_element_size <= remaining bytes`).

use thiserror::Error;

use crate::error::MalformedReply;
use crate::frame::{FLAG_CHUNK, HEADER_LEN, MAX_FRAME_LEN, PROTO_MAJOR, PROTO_MINOR, encode_frame};

/// `WorldInfo` body length (proto 1.0). Longer bodies from a newer minor are accepted.
pub const WORLD_INFO_LEN: usize = 64;
/// `WorldReady` body length.
pub const WORLD_READY_LEN: usize = 12;
/// Encoded size of one [`FieldStatus`].
pub const FIELD_STATUS_LEN: usize = 29;
/// Chunk payload header: `offset: u32`, `total: u32`.
pub const CHUNK_HEADER_LEN: usize = 8;
/// Largest data slice the sender puts in one chunk frame (well under `MAX_FRAME_LEN`).
pub const CHUNK_DATA_MAX: usize = 128 * 1024;
/// Max fields in a `WorldStatus`, and max entries in `layout_fields`.
pub const MAX_FIELDS: usize = 1_000_000;
/// Max `layout` blob.
pub const MAX_LAYOUT_BYTES: usize = 16 * 1024 * 1024;
/// Max reassembled map image.
pub const MAX_MAP_IMAGE_BYTES: usize = 16 * 1024 * 1024;
/// Max reassembled `WorldStatus` body.
pub const MAX_WORLD_STATUS_BYTES: usize = 48 * 1024 * 1024;

/// Failure decoding or reassembling a world-sync message.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum WorldMsgError {
    #[error("world message body truncated")]
    Truncated,
    #[error("count {0} exceeds the limit or the bytes available")]
    CountTooLarge(u64),
    #[error("blob of {0} bytes exceeds the limit")]
    BlobTooLarge(u64),
    #[error("invalid field value: {0}")]
    BadValue(&'static str),
    #[error("{0} trailing bytes after the body")]
    TrailingBytes(usize),
    #[error("chunk payload is malformed or inconsistent: {0}")]
    BadChunk(&'static str),
    #[error("chunk total {0} exceeds the cap")]
    TotalTooLarge(u64),
    #[error("could not frame the message: {0}")]
    Frame(#[from] MalformedReply),
}

/// Sent by the host (to the server) and relayed by the server to joiners after Hello.
#[derive(Debug, Clone, PartialEq)]
pub struct WorldInfo {
    pub seed: u64,
    pub generator_version: u32,
    /// `[x0, z0, x1, z1]` in cubes.
    pub world_bounds: [i32; 4],
    pub spawn: [f32; 3],
    pub pregen_radius_cubes: u32,
    pub map_image_len: u32,
    /// Opaque to the protocol (game picks the hash); 0 means "no map image".
    pub map_image_hash: u64,
    pub game_seconds: f64,
}

/// Client -> server once the joiner finished generating around spawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorldReady {
    pub generated_radius_cubes: u32,
    /// 0 = none.
    pub have_map_image_hash: u64,
}

/// Per-field state summary.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FieldStatus {
    /// Field ids start at 1.
    pub id: u32,
    /// 0 = none / bare.
    pub crop: u8,
    /// 0 unknown,1 growing,2 harvested,3 ploughed,4 harrowed,5 mud,6 sown,7 collected.
    pub cover: u8,
    pub stage: u8,
    pub stages_total: u8,
    pub sown_game_day: f64,
    /// NaN if unknown.
    pub ripe_game_day: f64,
    /// 0..=1000
    pub seeded_permille: u16,
    /// 0..=1000
    pub fertilised_permille: u16,
    /// 0 nobody/for sale, 1 host farm, 2+ player slot.
    pub owner: u8,
}

impl PartialEq for WorldStatus {
    fn eq(&self, other: &Self) -> bool {
        self.game_seconds.to_bits() == other.game_seconds.to_bits()
            && self.layout_fields == other.layout_fields
            && self.layout == other.layout
            && self.fields.len() == other.fields.len()
            && self.fields.iter().zip(&other.fields).all(|(a, b)| {
                a.id == b.id
                    && a.crop == b.crop
                    && a.cover == b.cover
                    && a.stage == b.stage
                    && a.stages_total == b.stages_total
                    && a.sown_game_day.to_bits() == b.sown_game_day.to_bits()
                    && a.ripe_game_day.to_bits() == b.ripe_game_day.to_bits()
                    && a.seeded_permille == b.seeded_permille
                    && a.fertilised_permille == b.fertilised_permille
                    && a.owner == b.owner
            })
    }
}

/// Live world state. `layout` is the game's opaque RLE field-save blob covering `layout_fields`.
#[derive(Debug, Clone)]
pub struct WorldStatus {
    pub game_seconds: f64,
    pub fields: Vec<FieldStatus>,
    pub layout_fields: Vec<u32>,
    pub layout: Vec<u8>,
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], WorldMsgError> {
        let end = self.pos.checked_add(n).ok_or(WorldMsgError::Truncated)?;
        let s = self
            .data
            .get(self.pos..end)
            .ok_or(WorldMsgError::Truncated)?;
        self.pos = end;
        Ok(s)
    }
    fn remaining(&self) -> usize {
        self.data.len() - self.pos
    }
    fn u8(&mut self) -> Result<u8, WorldMsgError> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, WorldMsgError> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().expect("len")))
    }
    fn u32(&mut self) -> Result<u32, WorldMsgError> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().expect("len")))
    }
    fn i32(&mut self) -> Result<i32, WorldMsgError> {
        Ok(i32::from_le_bytes(self.take(4)?.try_into().expect("len")))
    }
    fn u64(&mut self) -> Result<u64, WorldMsgError> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().expect("len")))
    }
    fn f32(&mut self) -> Result<f32, WorldMsgError> {
        Ok(f32::from_le_bytes(self.take(4)?.try_into().expect("len")))
    }
    fn f64(&mut self) -> Result<f64, WorldMsgError> {
        Ok(f64::from_le_bytes(self.take(8)?.try_into().expect("len")))
    }
}

/// Body of `WorldInfo` (0x0060). 64 bytes.
pub fn encode_world_info(info: &WorldInfo) -> Vec<u8> {
    let mut out = Vec::with_capacity(WORLD_INFO_LEN);
    out.extend_from_slice(&info.seed.to_le_bytes());
    out.extend_from_slice(&info.generator_version.to_le_bytes());
    for v in info.world_bounds {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for v in info.spawn {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&info.pregen_radius_cubes.to_le_bytes());
    out.extend_from_slice(&info.map_image_len.to_le_bytes());
    out.extend_from_slice(&info.map_image_hash.to_le_bytes());
    out.extend_from_slice(&info.game_seconds.to_le_bytes());
    out
}

/// Decode a `WorldInfo` body. Extra trailing bytes (newer proto minor) are ignored.
pub fn decode_world_info(body: &[u8]) -> Result<WorldInfo, WorldMsgError> {
    let mut r = Reader { data: body, pos: 0 };
    let seed = r.u64()?;
    let generator_version = r.u32()?;
    let world_bounds = [r.i32()?, r.i32()?, r.i32()?, r.i32()?];
    let spawn = [r.f32()?, r.f32()?, r.f32()?];
    let pregen_radius_cubes = r.u32()?;
    let map_image_len = r.u32()?;
    let map_image_hash = r.u64()?;
    let game_seconds = r.f64()?;
    if map_image_len as usize > MAX_MAP_IMAGE_BYTES {
        return Err(WorldMsgError::BlobTooLarge(map_image_len as u64));
    }
    if spawn.iter().any(|v| !v.is_finite()) {
        return Err(WorldMsgError::BadValue("spawn is not finite"));
    }
    Ok(WorldInfo {
        seed,
        generator_version,
        world_bounds,
        spawn,
        pregen_radius_cubes,
        map_image_len,
        map_image_hash,
        game_seconds,
    })
}

/// Body of `WorldReady` (0x0061). 12 bytes.
pub fn encode_world_ready(ready: &WorldReady) -> Vec<u8> {
    let mut out = Vec::with_capacity(WORLD_READY_LEN);
    out.extend_from_slice(&ready.generated_radius_cubes.to_le_bytes());
    out.extend_from_slice(&ready.have_map_image_hash.to_le_bytes());
    out
}

pub fn decode_world_ready(body: &[u8]) -> Result<WorldReady, WorldMsgError> {
    let mut r = Reader { data: body, pos: 0 };
    Ok(WorldReady {
        generated_radius_cubes: r.u32()?,
        have_map_image_hash: r.u64()?,
    })
}

fn check_field(f: &FieldStatus) -> Result<(), WorldMsgError> {
    if f.id == 0 {
        return Err(WorldMsgError::BadValue("field id 0"));
    }
    if f.cover > 7 {
        return Err(WorldMsgError::BadValue("cover > 7"));
    }
    if f.seeded_permille > 1000 || f.fertilised_permille > 1000 {
        return Err(WorldMsgError::BadValue("permille > 1000"));
    }
    Ok(())
}

/// Body of `WorldStatus` (0x0065), before chunking. Validates like the decoder.
pub fn encode_world_status(status: &WorldStatus) -> Result<Vec<u8>, WorldMsgError> {
    if status.fields.len() > MAX_FIELDS {
        return Err(WorldMsgError::CountTooLarge(status.fields.len() as u64));
    }
    if status.layout_fields.len() > MAX_FIELDS {
        return Err(WorldMsgError::CountTooLarge(
            status.layout_fields.len() as u64
        ));
    }
    if status.layout.len() > MAX_LAYOUT_BYTES {
        return Err(WorldMsgError::BlobTooLarge(status.layout.len() as u64));
    }
    let mut out = Vec::with_capacity(
        8 + 4
            + status.fields.len() * FIELD_STATUS_LEN
            + 4
            + status.layout_fields.len() * 4
            + 4
            + status.layout.len(),
    );
    out.extend_from_slice(&status.game_seconds.to_le_bytes());
    out.extend_from_slice(&(status.fields.len() as u32).to_le_bytes());
    for f in &status.fields {
        check_field(f)?;
        out.extend_from_slice(&f.id.to_le_bytes());
        out.extend_from_slice(&[f.crop, f.cover, f.stage, f.stages_total]);
        out.extend_from_slice(&f.sown_game_day.to_le_bytes());
        out.extend_from_slice(&f.ripe_game_day.to_le_bytes());
        out.extend_from_slice(&f.seeded_permille.to_le_bytes());
        out.extend_from_slice(&f.fertilised_permille.to_le_bytes());
        out.push(f.owner);
    }
    out.extend_from_slice(&(status.layout_fields.len() as u32).to_le_bytes());
    for id in &status.layout_fields {
        out.extend_from_slice(&id.to_le_bytes());
    }
    out.extend_from_slice(&(status.layout.len() as u32).to_le_bytes());
    out.extend_from_slice(&status.layout);
    Ok(out)
}

/// Decode a reassembled `WorldStatus` body. Trailing bytes are an error.
pub fn decode_world_status(body: &[u8]) -> Result<WorldStatus, WorldMsgError> {
    let mut r = Reader { data: body, pos: 0 };
    let game_seconds = r.f64()?;

    let n = r.u32()? as usize;
    if n > MAX_FIELDS || n.saturating_mul(FIELD_STATUS_LEN) > r.remaining() {
        return Err(WorldMsgError::CountTooLarge(n as u64));
    }
    let mut fields = Vec::with_capacity(n);
    for _ in 0..n {
        let f = FieldStatus {
            id: r.u32()?,
            crop: r.u8()?,
            cover: r.u8()?,
            stage: r.u8()?,
            stages_total: r.u8()?,
            sown_game_day: r.f64()?,
            ripe_game_day: r.f64()?,
            seeded_permille: r.u16()?,
            fertilised_permille: r.u16()?,
            owner: r.u8()?,
        };
        check_field(&f)?;
        fields.push(f);
    }

    let m = r.u32()? as usize;
    if m > MAX_FIELDS || m.saturating_mul(4) > r.remaining() {
        return Err(WorldMsgError::CountTooLarge(m as u64));
    }
    let mut layout_fields = Vec::with_capacity(m);
    for _ in 0..m {
        layout_fields.push(r.u32()?);
    }

    let len = r.u32()? as usize;
    if len > MAX_LAYOUT_BYTES {
        return Err(WorldMsgError::BlobTooLarge(len as u64));
    }
    let layout = r.take(len)?.to_vec();
    if r.remaining() != 0 {
        return Err(WorldMsgError::TrailingBytes(r.remaining()));
    }
    Ok(WorldStatus {
        game_seconds,
        fields,
        layout_fields,
        layout,
    })
}

/// Parse a chunk frame payload into `(offset, total, data)`.
pub fn decode_chunk_payload(payload: &[u8]) -> Result<(u32, u32, &[u8]), WorldMsgError> {
    if payload.len() < CHUNK_HEADER_LEN {
        return Err(WorldMsgError::Truncated);
    }
    let offset = u32::from_le_bytes(payload[0..4].try_into().expect("len"));
    let total = u32::from_le_bytes(payload[4..8].try_into().expect("len"));
    Ok((offset, total, &payload[CHUNK_HEADER_LEN..]))
}

/// Split `body` into complete, ready-to-send frames (`FLAG_CHUNK` set, in order, seq counting up
/// from `first_seq`). An empty body still yields one frame (offset 0, total 0). Use for
/// `MapImageChunk` and `WorldStatus`; the caller enforces its own size cap on `body`.
pub fn split_into_chunk_frames(
    opcode: u16,
    body: &[u8],
    session_id: u64,
    first_seq: u32,
) -> Result<Vec<Vec<u8>>, WorldMsgError> {
    const _: () = assert!(HEADER_LEN + CHUNK_HEADER_LEN + CHUNK_DATA_MAX <= MAX_FRAME_LEN as usize);
    let total =
        u32::try_from(body.len()).map_err(|_| WorldMsgError::TotalTooLarge(body.len() as u64))?;
    let mut frames = Vec::with_capacity(body.len() / CHUNK_DATA_MAX + 1);
    let mut seq = first_seq;
    let mut offset = 0usize;
    loop {
        let end = (offset + CHUNK_DATA_MAX).min(body.len());
        let mut payload = Vec::with_capacity(CHUNK_HEADER_LEN + (end - offset));
        payload.extend_from_slice(&(offset as u32).to_le_bytes());
        payload.extend_from_slice(&total.to_le_bytes());
        payload.extend_from_slice(&body[offset..end]);
        frames.push(encode_frame(
            opcode,
            &payload,
            FLAG_CHUNK,
            session_id,
            seq,
            PROTO_MAJOR,
            PROTO_MINOR,
        )?);
        seq = seq.wrapping_add(1);
        offset = end;
        if offset >= body.len() {
            break;
        }
    }
    Ok(frames)
}

/// Collects in-order chunks of one transfer. Memory is bounded by `max_total`; the buffer grows
/// only as data actually arrives (a lying `total` cannot pre-allocate).
#[derive(Debug, Clone)]
pub struct ChunkAssembler {
    max_total: usize,
    total: Option<u32>,
    buf: Vec<u8>,
}

impl ChunkAssembler {
    pub fn new(max_total: usize) -> Self {
        Self {
            max_total,
            total: None,
            buf: Vec::new(),
        }
    }

    pub fn reset(&mut self) {
        self.total = None;
        self.buf = Vec::new();
    }

    /// Bytes received so far in the current transfer.
    pub fn received(&self) -> usize {
        self.buf.len()
    }

    /// Feed one chunk frame payload (offset, total, data). Returns `Some(body)` when the final
    /// chunk completes the transfer. A chunk with offset 0 starts a new transfer (discarding a
    /// partial one); any other offset must equal the bytes received so far. On error the
    /// assembler resets.
    pub fn push(&mut self, payload: &[u8]) -> Result<Option<Vec<u8>>, WorldMsgError> {
        let r = self.push_inner(payload);
        if r.is_err() {
            self.reset();
        }
        r
    }

    fn push_inner(&mut self, payload: &[u8]) -> Result<Option<Vec<u8>>, WorldMsgError> {
        let (offset, total, data) = decode_chunk_payload(payload)?;
        if total as usize > self.max_total {
            return Err(WorldMsgError::TotalTooLarge(total as u64));
        }
        if offset == 0 {
            self.reset();
            self.total = Some(total);
        } else if self.total != Some(total) {
            return Err(WorldMsgError::BadChunk(
                "total changed or no transfer started",
            ));
        } else if offset as usize != self.buf.len() {
            return Err(WorldMsgError::BadChunk("chunk out of order"));
        }
        if data.len() > CHUNK_DATA_MAX {
            return Err(WorldMsgError::BadChunk("chunk data too large"));
        }
        if self.buf.len() + data.len() > total as usize {
            return Err(WorldMsgError::BadChunk("data exceeds total"));
        }
        if data.is_empty() && total != 0 {
            return Err(WorldMsgError::BadChunk("empty chunk"));
        }
        self.buf.extend_from_slice(data);
        if self.buf.len() == total as usize {
            self.total = None;
            return Ok(Some(std::mem::take(&mut self.buf)));
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::{Opcode, decode_frame, decode_prefix};

    fn info() -> WorldInfo {
        WorldInfo {
            seed: 0x0123_4567_89AB_CDEF,
            generator_version: 3,
            world_bounds: [-100, -200, 300, 400],
            spawn: [1.5, 2.0, -3.25],
            pregen_radius_cubes: 8,
            map_image_len: 12345,
            map_image_hash: 99,
            game_seconds: 1234.5,
        }
    }

    fn field(id: u32) -> FieldStatus {
        FieldStatus {
            id,
            crop: 2,
            cover: 1,
            stage: 3,
            stages_total: 5,
            sown_game_day: 10.0,
            ripe_game_day: f64::NAN,
            seeded_permille: 1000,
            fertilised_permille: 250,
            owner: 1,
        }
    }

    fn status() -> WorldStatus {
        WorldStatus {
            game_seconds: 99.0,
            fields: vec![field(1), field(2)],
            layout_fields: vec![2],
            layout: vec![1, 2, 3, 4],
        }
    }

    #[test]
    fn world_info_round_trip_and_len() {
        let b = encode_world_info(&info());
        assert_eq!(b.len(), WORLD_INFO_LEN);
        assert_eq!(decode_world_info(&b).unwrap(), info());
        let mut longer = b.clone();
        longer.push(7);
        assert_eq!(decode_world_info(&longer).unwrap(), info());
    }

    #[test]
    fn world_info_rejects_truncated_and_bad_values() {
        let b = encode_world_info(&info());
        for n in 0..b.len() {
            assert_eq!(decode_world_info(&b[..n]), Err(WorldMsgError::Truncated));
        }
        let mut bad = info();
        bad.spawn[1] = f32::NAN;
        assert!(matches!(
            decode_world_info(&encode_world_info(&bad)),
            Err(WorldMsgError::BadValue(_))
        ));
        let mut big = info();
        big.map_image_len = u32::MAX;
        assert!(matches!(
            decode_world_info(&encode_world_info(&big)),
            Err(WorldMsgError::BlobTooLarge(_))
        ));
    }

    #[test]
    fn world_ready_round_trip() {
        let r = WorldReady {
            generated_radius_cubes: 12,
            have_map_image_hash: 5,
        };
        let b = encode_world_ready(&r);
        assert_eq!(b.len(), WORLD_READY_LEN);
        assert_eq!(decode_world_ready(&b).unwrap(), r);
        assert_eq!(decode_world_ready(&b[..11]), Err(WorldMsgError::Truncated));
    }

    #[test]
    fn world_status_round_trip_keeps_nan() {
        let s = status();
        let b = encode_world_status(&s).unwrap();
        assert_eq!(b.len(), 8 + 4 + 2 * FIELD_STATUS_LEN + 4 + 4 + 4 + 4);
        let d = decode_world_status(&b).unwrap();
        assert_eq!(d, s);
        assert!(d.fields[0].ripe_game_day.is_nan());
    }

    #[test]
    fn world_status_rejects_malformed() {
        let b = encode_world_status(&status()).unwrap();
        for n in 0..b.len() {
            assert!(decode_world_status(&b[..n]).is_err());
        }
        let mut t = b.clone();
        t.push(0);
        assert_eq!(
            decode_world_status(&t),
            Err(WorldMsgError::TrailingBytes(1))
        );
        // huge field count with no data behind it
        let mut huge = Vec::new();
        huge.extend_from_slice(&0f64.to_le_bytes());
        huge.extend_from_slice(&u32::MAX.to_le_bytes());
        assert!(matches!(
            decode_world_status(&huge),
            Err(WorldMsgError::CountTooLarge(_))
        ));
        // huge layout length
        let mut h2 = Vec::new();
        h2.extend_from_slice(&0f64.to_le_bytes());
        h2.extend_from_slice(&0u32.to_le_bytes());
        h2.extend_from_slice(&0u32.to_le_bytes());
        h2.extend_from_slice(&u32::MAX.to_le_bytes());
        assert!(matches!(
            decode_world_status(&h2),
            Err(WorldMsgError::BlobTooLarge(_))
        ));
        let mut bad = status();
        bad.fields[0].id = 0;
        assert!(encode_world_status(&bad).is_err());
        let mut bad = status();
        bad.fields[1].seeded_permille = 1001;
        assert!(encode_world_status(&bad).is_err());
        let mut raw = b.clone();
        raw[12 + 4 + 1] = 9; // field 0 cover
        assert!(matches!(
            decode_world_status(&raw),
            Err(WorldMsgError::BadValue(_))
        ));
    }

    #[test]
    fn chunk_split_and_reassemble() {
        let body: Vec<u8> = (0..(CHUNK_DATA_MAX * 2 + 17)).map(|i| i as u8).collect();
        let frames = split_into_chunk_frames(Opcode::MapImageChunk as u16, &body, 7, 5).unwrap();
        assert_eq!(frames.len(), 3);
        let mut asm = ChunkAssembler::new(body.len());
        let mut done = None;
        for (i, raw) in frames.iter().enumerate() {
            let prefix = decode_prefix(raw).unwrap();
            let f = decode_frame(prefix, &raw[12..]).unwrap();
            assert_eq!(f.flags, FLAG_CHUNK);
            assert_eq!(f.seq, 5 + i as u32);
            assert_eq!(f.session_id, 7);
            done = asm.push(&f.payload).unwrap();
        }
        assert_eq!(done.unwrap(), body);
    }

    #[test]
    fn empty_body_is_one_chunk() {
        let frames = split_into_chunk_frames(Opcode::WorldStatus as u16, &[], 1, 1).unwrap();
        assert_eq!(frames.len(), 1);
        let mut asm = ChunkAssembler::new(10);
        assert_eq!(
            asm.push(&frames[0][12 + HEADER_LEN..]).unwrap(),
            Some(vec![])
        );
    }

    fn chunk(offset: u32, total: u32, data: &[u8]) -> Vec<u8> {
        let mut p = offset.to_le_bytes().to_vec();
        p.extend_from_slice(&total.to_le_bytes());
        p.extend_from_slice(data);
        p
    }

    #[test]
    fn assembler_rejects_bad_chunks() {
        let mut a = ChunkAssembler::new(100);
        assert!(matches!(a.push(&[1, 2]), Err(WorldMsgError::Truncated)));
        assert!(matches!(
            a.push(&chunk(0, 101, b"x")),
            Err(WorldMsgError::TotalTooLarge(101))
        ));
        // not started
        assert!(matches!(
            a.push(&chunk(5, 10, b"x")),
            Err(WorldMsgError::BadChunk(_))
        ));
        // out of order
        assert_eq!(a.push(&chunk(0, 10, b"abc")).unwrap(), None);
        assert!(matches!(
            a.push(&chunk(4, 10, b"x")),
            Err(WorldMsgError::BadChunk(_))
        ));
        // resets after error: needs a fresh start
        assert!(matches!(
            a.push(&chunk(3, 10, b"x")),
            Err(WorldMsgError::BadChunk(_))
        ));
        // overflow total
        assert_eq!(a.push(&chunk(0, 4, b"abc")).unwrap(), None);
        assert!(matches!(
            a.push(&chunk(3, 4, b"xy")),
            Err(WorldMsgError::BadChunk(_))
        ));
        // total changed
        assert_eq!(a.push(&chunk(0, 6, b"abc")).unwrap(), None);
        assert!(matches!(
            a.push(&chunk(3, 7, b"d")),
            Err(WorldMsgError::BadChunk(_))
        ));
        // empty chunk for non-empty total
        assert!(matches!(
            a.push(&chunk(0, 5, b"")),
            Err(WorldMsgError::BadChunk(_))
        ));
    }

    #[test]
    fn opcodes_round_trip() {
        for op in [
            Opcode::WorldInfo,
            Opcode::WorldReady,
            Opcode::MapImageRequest,
            Opcode::MapImageChunk,
            Opcode::WorldStatusRequest,
            Opcode::WorldStatus,
        ] {
            assert_eq!(Opcode::from_u16(op as u16), Some(op));
        }
    }
}
