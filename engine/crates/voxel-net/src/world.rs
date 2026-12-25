//! Open-world sync messages: `WorldInfo`, `WorldReady`, map image, `WorldStatus`
//! and the seed-keyed chunk-sync bodies (`ChunkTable`, `ChunkRequest`,
//! `ChunkData`, `SyncStatus`).
//!
//! Byte-exact layouts: PACKET_DESIGN.md section "World sync (open world)". All integers and
//! floats are little endian. Decoders never panic on untrusted input and never allocate more
//! than the input can justify (`count * min_element_size <= remaining bytes`).

use thiserror::Error;

use crate::error::MalformedReply;
use crate::frame::{FLAG_CHUNK, HEADER_LEN, MAX_FRAME_LEN, PROTO_MAJOR, PROTO_MINOR, encode_frame};

/// `WorldInfo` body length (proto 2.0). Longer bodies from a newer minor are accepted.
pub const WORLD_INFO_LEN: usize = 64;
/// `WorldReady` body length: `generated_radius_cubes: u32` + `root_hash: [u8; 32]`.
pub const WORLD_READY_LEN: usize = 36;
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
/// Max entries in a `ChunkTable` (the `mp_cache::MAX_TABLE_ENTRIES` cap).
pub const MAX_CHUNK_TABLE_ENTRIES: usize = 1_000_000;
/// The only `ChunkTable` wire format version (mirrors `mp_cache::TABLE_FORMAT_VERSION`).
pub const CHUNK_TABLE_FORMAT_VERSION: u16 = 1;
/// Max `map_level` string length (mirrors `mp_cache::MAX_MAP_LEVEL_LEN`).
pub const MAX_MAP_LEVEL_LEN: usize = 64;
/// Max sync phase in a `SyncStatus` (0..=5).
pub const SYNC_STATUS_MAX_PHASE: u8 = 5;
/// Wire size of one `ChunkTable` entry: `x i32 + z i32 + hash[32] + flags u8`
/// (same as `mp_cache::TABLE_ENTRY_LEN`).
pub const CHUNK_TABLE_ENTRY_LEN: usize = 41;
/// Largest possible `ChunkTable` header: `format_version u16 + seed u64 +
/// map_level (1..=64) + generator_version u32 + fields_overlay_hash[32] +
/// map_image_hash u64 + entry_count u32`.
pub const CHUNK_TABLE_HEADER_MAX: usize = 2 + 8 + 1 + 64 + 4 + 32 + 8 + 4;
/// Hard cap on the reassembled `ChunkTable` body (the `ChunkAssembler` cap).
pub const MAX_CHUNK_TABLE_BYTES: usize =
    CHUNK_TABLE_HEADER_MAX + MAX_CHUNK_TABLE_ENTRIES * CHUNK_TABLE_ENTRY_LEN;
/// Hard cap on one `ChunkData` blob: mirrors `mp_cache::MAX_BLOB_COMPRESSED_BYTES`.
pub const MAX_CHUNK_BLOB_BYTES: usize = 64 * 1024 * 1024;
/// Header of a `ChunkData` body: one `ChunkTableEntry` (`41` bytes).
pub const CHUNK_DATA_HEADER_LEN: usize = CHUNK_TABLE_ENTRY_LEN;
/// Hard cap on the reassembled `ChunkData` body (the `ChunkAssembler` cap).
pub const MAX_CHUNK_DATA_BYTES: usize = CHUNK_DATA_HEADER_LEN + MAX_CHUNK_BLOB_BYTES;
/// Max keys in one `ChunkRequest`.
pub const MAX_CHUNK_REQUEST_KEYS: usize = 4_096;
/// `SyncStatus` body length: `phase u8 + chunks_done u32 + chunks_total u32 +
/// last_key (i32, i32)`.
pub const SYNC_STATUS_LEN: usize = 17;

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
    /// BLAKE3 world root hash of the local `table.v1` index (`game::mp_cache`).
    /// All zeros = no cache index yet; the host must send a full `ChunkTable`.
    pub root_hash: [u8; 32],
}

/// One row of a [`ChunkTable`]: same fields as `game::mp_cache::TableEntry`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkTableEntry {
    pub x: i32,
    pub z: i32,
    pub hash: [u8; 32],
    /// Reserved; currently always 0 (future: stock/edited bit).
    pub flags: u8,
}

/// `ChunkTable` body (0x0066): the host's current index for the joiner's
/// seed. Mirrors `game::mp_cache::Table::encode` (minus the on-disk magic);
/// entries travel in canonical key order (strictly ascending, no duplicates).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkTable {
    /// Wire format version; only 1 exists (mirrors `mp_cache::TABLE_FORMAT_VERSION`).
    pub format_version: u16,
    pub seed: u64,
    pub map_level: String,
    pub generator_version: u32,
    /// BLAKE3-32 of the canonical fields overlay bytes; 32 zero bytes while
    /// no overlay has been received.
    pub fields_overlay_hash: [u8; 32],
    /// FNV-1a u64 of the map image; 0 while no image has been received.
    pub map_image_hash: u64,
    pub entries: Vec<ChunkTableEntry>,
}

/// `ChunkRequest` body (0x0067): the chunk keys the joiner is missing.
/// Duplicate keys are allowed and harmless; the host answers each unique key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkRequest {
    pub keys: Vec<(i32, i32)>,
}

/// `ChunkData` body (0x0068): one `ChunkTableEntry` header followed by the
/// compressed canonical blob. Split into chunk frames exactly like
/// `MapImageChunk` (`split_into_chunk_frames` + `ChunkAssembler`), one
/// transfer per chunk; the joiner verifies `hash` against the blob before
/// writing it to its cache.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkData {
    pub x: i32,
    pub z: i32,
    pub hash: [u8; 32],
    /// Reserved; see [`ChunkTableEntry::flags`].
    pub flags: u8,
    pub blob: Vec<u8>,
}

/// `SyncStatus` body (0x0069): chunk-sync handshake progress, reported by
/// whichever side is driving the transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyncStatus {
    /// 0 = idle, 1 = table, 2 = request, 3 = transfer, 4 = complete, 5 = failed.
    pub phase: u8,
    pub chunks_done: u32,
    pub chunks_total: u32,
    /// Key of the chunk most recently sent/received, for progress display.
    pub last_key: (i32, i32),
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

/// Body of `WorldReady` (0x0061). 36 bytes.
pub fn encode_world_ready(ready: &WorldReady) -> Vec<u8> {
    let mut out = Vec::with_capacity(WORLD_READY_LEN);
    out.extend_from_slice(&ready.generated_radius_cubes.to_le_bytes());
    out.extend_from_slice(&ready.root_hash);
    out
}

pub fn decode_world_ready(body: &[u8]) -> Result<WorldReady, WorldMsgError> {
    let mut r = Reader { data: body, pos: 0 };
    Ok(WorldReady {
        generated_radius_cubes: r.u32()?,
        root_hash: r.take(32)?.try_into().expect("len"),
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

/// Body of `ChunkTable` (0x0066), before chunking. Entries must be in
/// canonical key order (strictly ascending by `(x, z)`, no duplicates — the
/// order the root hash is computed over). Validates like the decoder.
/// The caller splits the result into chunk frames with
/// `split_into_chunk_frames(Opcode::ChunkTable as u16, ...)` and caps the
/// reassembly with [`MAX_CHUNK_TABLE_BYTES`].
pub fn encode_chunk_table(table: &ChunkTable) -> Result<Vec<u8>, WorldMsgError> {
    if table.format_version != CHUNK_TABLE_FORMAT_VERSION {
        return Err(WorldMsgError::BadValue(
            "unsupported chunk table format version",
        ));
    }
    let map_level = table.map_level.as_bytes();
    if map_level.is_empty() || map_level.len() > MAX_MAP_LEVEL_LEN {
        return Err(WorldMsgError::BadValue("map_level length out of range"));
    }
    if table.entries.len() > MAX_CHUNK_TABLE_ENTRIES || table.entries.len() > u32::MAX as usize {
        return Err(WorldMsgError::CountTooLarge(table.entries.len() as u64));
    }
    for pair in table.entries.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        if (a.x, a.z) >= (b.x, b.z) {
            return Err(WorldMsgError::BadValue(
                "chunk table entries not in canonical key order",
            ));
        }
    }
    let mut out = Vec::with_capacity(
        CHUNK_TABLE_HEADER_MAX - 64
            + table.map_level.len()
            + table.entries.len() * CHUNK_TABLE_ENTRY_LEN,
    );
    out.extend_from_slice(&table.format_version.to_le_bytes());
    out.extend_from_slice(&table.seed.to_le_bytes());
    out.push(map_level.len() as u8);
    out.extend_from_slice(map_level);
    out.extend_from_slice(&table.generator_version.to_le_bytes());
    out.extend_from_slice(&table.fields_overlay_hash);
    out.extend_from_slice(&table.map_image_hash.to_le_bytes());
    out.extend_from_slice(&(table.entries.len() as u32).to_le_bytes());
    for e in &table.entries {
        out.extend_from_slice(&e.x.to_le_bytes());
        out.extend_from_slice(&e.z.to_le_bytes());
        out.extend_from_slice(&e.hash);
        out.push(e.flags);
    }
    Ok(out)
}

/// Decode a reassembled `ChunkTable` body. Panic-free and allocation-safe:
/// the entry count is checked against the hard cap and against the bytes
/// available (`count * CHUNK_TABLE_ENTRY_LEN <= remaining`) before anything
/// is allocated. Trailing bytes are an error.
pub fn decode_chunk_table(body: &[u8]) -> Result<ChunkTable, WorldMsgError> {
    let mut r = Reader { data: body, pos: 0 };
    let format_version = r.u16()?;
    if format_version != CHUNK_TABLE_FORMAT_VERSION {
        return Err(WorldMsgError::BadValue(
            "unsupported chunk table format version",
        ));
    }
    let seed = r.u64()?;
    let map_len = r.u8()? as usize;
    if map_len == 0 || map_len > MAX_MAP_LEVEL_LEN {
        return Err(WorldMsgError::BadValue("map_level length out of range"));
    }
    let map_level = std::str::from_utf8(r.take(map_len)?)
        .map_err(|_| WorldMsgError::BadValue("map_level not utf8"))?
        .to_owned();
    let generator_version = r.u32()?;
    let mut fields_overlay_hash = [0u8; 32];
    fields_overlay_hash.copy_from_slice(r.take(32)?);
    let map_image_hash = r.u64()?;
    let count = r.u32()?;
    if u64::from(count) > MAX_CHUNK_TABLE_ENTRIES as u64 {
        return Err(WorldMsgError::CountTooLarge(u64::from(count)));
    }
    if u64::from(count) * CHUNK_TABLE_ENTRY_LEN as u64 > r.remaining() as u64 {
        return Err(WorldMsgError::CountTooLarge(u64::from(count)));
    }
    let mut entries = Vec::with_capacity(count as usize);
    let mut prev: Option<(i32, i32)> = None;
    for _ in 0..count {
        let x = r.i32()?;
        let z = r.i32()?;
        let mut hash = [0u8; 32];
        hash.copy_from_slice(r.take(32)?);
        let flags = r.u8()?;
        if let Some(p) = prev {
            if p >= (x, z) {
                return Err(WorldMsgError::BadValue(
                    "chunk table entries not in canonical key order",
                ));
            }
        }
        prev = Some((x, z));
        entries.push(ChunkTableEntry { x, z, hash, flags });
    }
    if r.remaining() != 0 {
        return Err(WorldMsgError::TrailingBytes(r.remaining()));
    }
    Ok(ChunkTable {
        format_version,
        seed,
        map_level,
        generator_version,
        fields_overlay_hash,
        map_image_hash,
        entries,
    })
}

/// Body of `ChunkRequest` (0x0067), unchunked: key count, then `x i32,
/// z i32` per key. Duplicate keys are allowed (the host answers each unique
/// key once).
pub fn encode_chunk_request(req: &ChunkRequest) -> Result<Vec<u8>, WorldMsgError> {
    if req.keys.len() > MAX_CHUNK_REQUEST_KEYS {
        return Err(WorldMsgError::CountTooLarge(req.keys.len() as u64));
    }
    let mut out = Vec::with_capacity(4 + req.keys.len() * 8);
    out.extend_from_slice(&(req.keys.len() as u32).to_le_bytes());
    for &(x, z) in &req.keys {
        out.extend_from_slice(&x.to_le_bytes());
        out.extend_from_slice(&z.to_le_bytes());
    }
    Ok(out)
}

pub fn decode_chunk_request(body: &[u8]) -> Result<ChunkRequest, WorldMsgError> {
    let mut r = Reader { data: body, pos: 0 };
    let count = r.u32()?;
    if u64::from(count) > MAX_CHUNK_REQUEST_KEYS as u64 {
        return Err(WorldMsgError::CountTooLarge(u64::from(count)));
    }
    if u64::from(count) * 8 > r.remaining() as u64 {
        return Err(WorldMsgError::CountTooLarge(u64::from(count)));
    }
    let mut keys = Vec::with_capacity(count as usize);
    for _ in 0..count {
        keys.push((r.i32()?, r.i32()?));
    }
    if r.remaining() != 0 {
        return Err(WorldMsgError::TrailingBytes(r.remaining()));
    }
    Ok(ChunkRequest { keys })
}

/// Body of `ChunkData` (0x0068), before chunking: one entry header
/// (`x i32, z i32, hash[32], flags u8`) followed by the compressed canonical
/// blob. The caller splits the result into chunk frames with
/// `split_into_chunk_frames(Opcode::ChunkData as u16, ...)` and caps the
/// reassembly with [`MAX_CHUNK_DATA_BYTES`].
pub fn encode_chunk_data(data: &ChunkData) -> Result<Vec<u8>, WorldMsgError> {
    if data.blob.len() > MAX_CHUNK_BLOB_BYTES {
        return Err(WorldMsgError::BlobTooLarge(data.blob.len() as u64));
    }
    let mut out = Vec::with_capacity(CHUNK_DATA_HEADER_LEN + data.blob.len());
    out.extend_from_slice(&data.x.to_le_bytes());
    out.extend_from_slice(&data.z.to_le_bytes());
    out.extend_from_slice(&data.hash);
    out.push(data.flags);
    out.extend_from_slice(&data.blob);
    Ok(out)
}

pub fn decode_chunk_data(body: &[u8]) -> Result<ChunkData, WorldMsgError> {
    if body.len() < CHUNK_DATA_HEADER_LEN {
        return Err(WorldMsgError::Truncated);
    }
    if body.len() > MAX_CHUNK_DATA_BYTES {
        return Err(WorldMsgError::BlobTooLarge(
            (body.len() - CHUNK_DATA_HEADER_LEN) as u64,
        ));
    }
    let mut r = Reader { data: body, pos: 0 };
    let x = r.i32()?;
    let z = r.i32()?;
    let mut hash = [0u8; 32];
    hash.copy_from_slice(r.take(32)?);
    let flags = r.u8()?;
    let blob = r.take(r.remaining())?.to_vec();
    Ok(ChunkData {
        x,
        z,
        hash,
        flags,
        blob,
    })
}

/// Body of `SyncStatus` (0x0069). 17 bytes; the decoder validates `phase`.
pub fn encode_sync_status(s: &SyncStatus) -> Vec<u8> {
    let mut out = Vec::with_capacity(SYNC_STATUS_LEN);
    out.push(s.phase);
    out.extend_from_slice(&s.chunks_done.to_le_bytes());
    out.extend_from_slice(&s.chunks_total.to_le_bytes());
    out.extend_from_slice(&s.last_key.0.to_le_bytes());
    out.extend_from_slice(&s.last_key.1.to_le_bytes());
    out
}

pub fn decode_sync_status(body: &[u8]) -> Result<SyncStatus, WorldMsgError> {
    if body.len() != SYNC_STATUS_LEN {
        return Err(WorldMsgError::Truncated);
    }
    let mut r = Reader { data: body, pos: 0 };
    let phase = r.u8()?;
    if phase > SYNC_STATUS_MAX_PHASE {
        return Err(WorldMsgError::BadValue("sync status phase"));
    }
    Ok(SyncStatus {
        phase,
        chunks_done: r.u32()?,
        chunks_total: r.u32()?,
        last_key: (r.i32()?, r.i32()?),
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
            root_hash: [7u8; 32],
        };
        let b = encode_world_ready(&r);
        assert_eq!(b.len(), WORLD_READY_LEN);
        assert_eq!(decode_world_ready(&b).unwrap(), r);
        assert_eq!(decode_world_ready(&b[..35]), Err(WorldMsgError::Truncated));
        let zeros = WorldReady {
            generated_radius_cubes: 0,
            root_hash: [0u8; 32],
        };
        assert_eq!(
            decode_world_ready(&encode_world_ready(&zeros)).unwrap(),
            zeros
        );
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
            Opcode::ChunkTable,
            Opcode::ChunkRequest,
            Opcode::ChunkData,
            Opcode::SyncStatus,
        ] {
            assert_eq!(Opcode::from_u16(op as u16), Some(op));
        }
    }

    fn chunk_table() -> ChunkTable {
        ChunkTable {
            format_version: CHUNK_TABLE_FORMAT_VERSION,
            seed: 0x0123_4567_89AB_CDEF,
            map_level: "demo_level".to_owned(),
            generator_version: 3,
            fields_overlay_hash: [9u8; 32],
            map_image_hash: 77,
            entries: vec![
                ChunkTableEntry {
                    x: -2,
                    z: 5,
                    hash: [1u8; 32],
                    flags: 0,
                },
                ChunkTableEntry {
                    x: 0,
                    z: 0,
                    hash: [2u8; 32],
                    flags: 0,
                },
                ChunkTableEntry {
                    x: 3,
                    z: -7,
                    hash: [3u8; 32],
                    flags: 0,
                },
            ],
        }
    }

    #[test]
    fn chunk_table_round_trip() {
        let t = chunk_table();
        let b = encode_chunk_table(&t).unwrap();
        // header: 2 + 8 + (1 + 10) + 4 + 32 + 8 + 4, then 3 entries of 41
        assert_eq!(
            b.len(),
            2 + 8 + 11 + 4 + 32 + 8 + 4 + 3 * CHUNK_TABLE_ENTRY_LEN
        );
        assert_eq!(decode_chunk_table(&b).unwrap(), t);
        // every truncation is rejected, never panics
        for n in 0..b.len() {
            assert!(decode_chunk_table(&b[..n]).is_err());
        }
    }

    #[test]
    fn chunk_table_rejects_malformed() {
        let b = encode_chunk_table(&chunk_table()).unwrap();
        // trailing bytes
        let mut t = b.clone();
        t.push(0);
        assert_eq!(decode_chunk_table(&t), Err(WorldMsgError::TrailingBytes(1)));
        // bad format version
        let mut t = b.clone();
        t[0] = 2;
        assert!(matches!(
            decode_chunk_table(&t),
            Err(WorldMsgError::BadValue(_))
        ));
        // empty map_level
        let mut t = b.clone();
        t[10] = 0; // map_level length byte
        assert!(matches!(
            decode_chunk_table(&t),
            Err(WorldMsgError::BadValue(_))
        ));
        // huge entry count with no entries behind it
        let mut t = b.clone();
        let count_at = 2 + 8 + 1 + 10 + 4 + 32 + 8;
        t[count_at..count_at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(matches!(
            decode_chunk_table(&t),
            Err(WorldMsgError::CountTooLarge(_))
        ));
        // entries out of canonical order (swap two z values -> (0,5) before (-2,5)?
        // simplest: rewrite the second entry key to (-2, 5), a duplicate)
        let mut t = b.clone();
        let e1 = count_at + 4 + CHUNK_TABLE_ENTRY_LEN;
        t[e1..e1 + 4].copy_from_slice(&(-2i32).to_le_bytes()); // x of entry 1
        t[e1 + 4..e1 + 8].copy_from_slice(&5i32.to_le_bytes()); // z of entry 1
        assert!(matches!(
            decode_chunk_table(&t),
            Err(WorldMsgError::BadValue(_))
        ));
        // encoder rejects unsorted input too
        let mut unsorted = chunk_table();
        unsorted.entries.swap(0, 2);
        assert!(encode_chunk_table(&unsorted).is_err());
        let mut dup = chunk_table();
        dup.entries[1] = dup.entries[0];
        assert!(encode_chunk_table(&dup).is_err());
    }

    #[test]
    fn chunk_request_round_trip_and_limits() {
        let req = ChunkRequest {
            keys: vec![(-2, 5), (0, 0), (i32::MIN, i32::MAX)],
        };
        let b = encode_chunk_request(&req).unwrap();
        assert_eq!(b.len(), 4 + 3 * 8);
        assert_eq!(decode_chunk_request(&b).unwrap(), req);
        for n in 0..b.len() {
            assert!(decode_chunk_request(&b[..n]).is_err());
        }
        let mut t = b.clone();
        t.push(0);
        assert_eq!(
            decode_chunk_request(&t),
            Err(WorldMsgError::TrailingBytes(1))
        );
        // lying count
        let mut t = b.clone();
        t[..4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(matches!(
            decode_chunk_request(&t),
            Err(WorldMsgError::CountTooLarge(_))
        ));
        // too many keys to encode
        let big = ChunkRequest {
            keys: vec![(0, 0); MAX_CHUNK_REQUEST_KEYS + 1],
        };
        assert!(encode_chunk_request(&big).is_err());
    }

    #[test]
    fn chunk_data_round_trip_and_limits() {
        let d = ChunkData {
            x: -2,
            z: 5,
            hash: [8u8; 32],
            flags: 0,
            blob: vec![0xAB; 1000],
        };
        let b = encode_chunk_data(&d).unwrap();
        assert_eq!(b.len(), CHUNK_DATA_HEADER_LEN + 1000);
        assert_eq!(decode_chunk_data(&b).unwrap(), d);
        for n in 0..CHUNK_DATA_HEADER_LEN {
            assert!(decode_chunk_data(&b[..n]).is_err());
        }
        // empty blob is legal
        let empty = ChunkData {
            blob: vec![],
            ..d.clone()
        };
        let b = encode_chunk_data(&empty).unwrap();
        assert_eq!(decode_chunk_data(&b).unwrap(), empty);
        // oversized blob
        let big = ChunkData {
            blob: vec![0; MAX_CHUNK_BLOB_BYTES + 1],
            ..d
        };
        assert!(matches!(
            encode_chunk_data(&big),
            Err(WorldMsgError::BlobTooLarge(_))
        ));
        // chunked transfer round trip through the existing machinery
        let frames = split_into_chunk_frames(
            Opcode::ChunkData as u16,
            &encode_chunk_data(&d).unwrap(),
            3,
            1,
        )
        .unwrap();
        let mut asm = ChunkAssembler::new(MAX_CHUNK_DATA_BYTES);
        let mut done = None;
        for f in &frames {
            let prefix = decode_prefix(f).unwrap();
            let frame = decode_frame(prefix, &f[12..]).unwrap();
            assert_eq!(frame.flags, FLAG_CHUNK);
            done = asm.push(&frame.payload).unwrap();
        }
        assert_eq!(decode_chunk_data(&done.unwrap()).unwrap(), d);
    }

    #[test]
    fn sync_status_round_trip_and_phase_validation() {
        let s = SyncStatus {
            phase: 3,
            chunks_done: 17,
            chunks_total: 42,
            last_key: (-2, 5),
        };
        let b = encode_sync_status(&s);
        assert_eq!(b.len(), SYNC_STATUS_LEN);
        assert_eq!(decode_sync_status(&b).unwrap(), s);
        for n in 0..SYNC_STATUS_LEN {
            assert!(decode_sync_status(&b[..n]).is_err());
        }
        assert!(decode_sync_status(&[0u8; SYNC_STATUS_LEN + 1]).is_err());
        let mut bad = b.clone();
        bad[0] = SYNC_STATUS_MAX_PHASE + 1;
        assert!(matches!(
            decode_sync_status(&bad),
            Err(WorldMsgError::BadValue(_))
        ));
        let max = SyncStatus {
            phase: SYNC_STATUS_MAX_PHASE,
            ..s
        };
        assert_eq!(decode_sync_status(&encode_sync_status(&max)).unwrap(), max);
    }
}
