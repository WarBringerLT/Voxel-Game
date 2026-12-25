//! Seed-keyed multiplayer chunk cache (production plan D5–D7, R2.1–R2.10).
//!
//! `multiplayer_cache/{seed:016x}/` under the portable [`crate::game_data`]
//! root holds everything a same-seed world needs to come back without
//! regenerating or re-downloading:
//!
//! ```text
//! multiplayer_cache/{seed:016x}/
//!   table.v1               latest-sync index (atomic .part + rename)
//!   blobs/{hash_hex}.zst   content-addressed chunk blobs (dedup across
//!                          same-seed worlds; they coexist safely)
//!   fields.v1zst           received fields overlay (hash-checked on read)
//!   map.vxmap              map image once hash-verified/received
//!   journal/*.part         transient download parts (renamed on complete)
//! ```
//!
//! Two data layers (D5): **stock terrain** is a pure function of the seed
//! and is never transferred; **edits** (field overlay + edited chunks) are
//! diff-transferred. A chunk's identity is `BLAKE3-32` over its *canonical
//! uncompressed* bytes (D6) — the field overlay already applied, i.e.
//! "what every player sees" — and the on-disk blob is `zstd(canonical
//! bytes)`. Reads decompress, re-hash and compare; a mismatch or a missing
//! file means *needs download* (self-healing), never silent divergence.
//! The table's `root_hash` is
//! `BLAKE3(ROOT_DOMAIN_PREFIX ‖ chunk hashes in canonical key order ‖
//! fields_overlay_hash)` — the "cycle hash" the connect flow compares.
//!
//! Robustness contract (R2.8): every write is `*.part` → write → rename;
//! downloads go through `journal/*.part` and are renamed into `blobs/`
//! only after hash verification; `table.v1` is rewritten (new + rename)
//! only after every blob it references has landed. The table and chunk
//! decoders are panic-free on untrusted input (`count * min_element_size
//! <= remaining` guards, caps everywhere — the voxel-net `world.rs`
//! pattern). Crash leftovers (`journal/*.part`, `*.part` write staging)
//! are removed on open and otherwise ignored.
//!
//! Canonical chunk bytes are this module's own order-independent codec:
//! bricks sorted by position, then delta-varint positions plus a constant
//! id or the full cell list per brick. The frontier RAM cache's encoder
//! (`frontier::cache`) is input-order dependent, so the disk cache pins
//! its own canonical form — the golden vector test in
//! `docs/multiplayer/mp_cache_vectors.json` pins it against real
//! generation output.
//!
//! Not wired into the game loop yet (WP-6 host / WP-7 guest), hence the
//! module-level dead-code allowance; every item is exercised by the tests.
#![allow(dead_code)]

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use voxel_bricks::{AIR, BRICK_VOXELS, BlockId, Brick, BrickPos};

/// Default cap for the `blobs/` directory (bytes): 2 GB, evicting stale
/// (table-unreferenced) blobs least recently used first (owner decision
/// Q2; a settings entry may override later via [`MpCache::open_with_cap`]).
pub const DEFAULT_CAP_BYTES: u64 = 2 << 30;

/// Hard cap on table entries (the voxel-net `MAX_FIELDS` pattern).
pub const MAX_TABLE_ENTRIES: u64 = 1_000_000;
/// Hard cap on the `map_level` string length in `table.v1`.
pub const MAX_MAP_LEVEL_LEN: u64 = 64;
/// Hard cap on one compressed blob on disk / in flight.
pub const MAX_BLOB_COMPRESSED_BYTES: u64 = 64 << 20;
/// Hard cap on one decompressed (canonical) blob; the frontier chunk
/// encoder output is far below this — it only stops a corrupt stream from
/// ballooning memory.
pub const MAX_BLOB_RAW_BYTES: u64 = 256 << 20;

/// Magic and format version of `table.v1` (little endian throughout).
pub const TABLE_MAGIC: [u8; 4] = *b"VXMT";
/// The only `table.v1` format version this build reads.
pub const TABLE_FORMAT_VERSION: u16 = 1;
/// Encoded size of one table entry: `x i32 + z i32 + hash[32] + flags u8`.
pub const TABLE_ENTRY_LEN: u64 = 41;

/// Fixed domain prefix of the root hash (D6). Bumping it changes every
/// root — it exists so a future root scheme can never collide with this
/// one by accident.
pub const ROOT_DOMAIN_PREFIX: &[u8] = b"voxel-game/mp-cache/root/v1";

/// zstd compression level for blobs (3: fast, good ratio; the hash covers
/// the uncompressed bytes, so output drift across zstd versions cannot
/// break identity).
const ZSTD_LEVEL: i32 = 3;

/// Canonical chunk key: frontier chunk column `(cx, cz)`.
pub type ChunkKey = (i32, i32);

/// Everything that can go wrong in the cache.
#[derive(Debug)]
pub enum MpCacheError {
    /// Filesystem trouble.
    Io(std::io::Error),
    /// A zstd stream could not be (de)compressed (the bulk API reports
    /// through `io::Error`; this variant keeps codec trouble distinguishable
    /// from filesystem trouble).
    Zstd(std::io::Error),
    /// `table.v1` is malformed, truncated or inconsistent.
    BadTable(&'static str),
    /// A blob on disk is malformed or inconsistent.
    BadBlob(&'static str),
    /// The map image on disk does not hash to its table reference.
    BadMap(&'static str),
    /// Decompressed content did not hash to its blob reference.
    HashMismatch { expected: [u8; 32], got: [u8; 32] },
}

impl fmt::Display for MpCacheError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "mp cache io: {e}"),
            Self::Zstd(e) => write!(f, "mp cache zstd: {e}"),
            Self::BadTable(what) => write!(f, "mp cache table: {what}"),
            Self::BadBlob(what) => write!(f, "mp cache blob: {what}"),
            Self::BadMap(what) => write!(f, "mp cache map: {what}"),
            Self::HashMismatch { expected, got } => write!(
                f,
                "mp cache hash mismatch (expected {}, got {})",
                hex(expected),
                hex(got)
            ),
        }
    }
}

impl std::error::Error for MpCacheError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            Self::Zstd(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for MpCacheError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

/// BLAKE3-32 of canonical chunk bytes (D6): the chunk identity everywhere
/// (table entry, blob file name, wire transfer).
pub fn chunk_hash(canonical: &[u8]) -> [u8; 32] {
    *blake3::hash(canonical).as_bytes()
}

/// Root hash: `BLAKE3(ROOT_DOMAIN_PREFIX ‖ chunk hashes in canonical key
/// order ‖ fields_overlay_hash)`. `hashes` must be in canonical sorted key
/// order (callers get it from [`Table::sorted_hashes`]); the fields overlay
/// hash is 32 zero bytes when there is no overlay.
pub fn compute_root(hashes: &[[u8; 32]], fields_overlay_hash: &[u8; 32]) -> [u8; 32] {
    let mut h = blake3::Hasher::new();
    h.update(ROOT_DOMAIN_PREFIX);
    for hash in hashes {
        h.update(hash);
    }
    h.update(fields_overlay_hash);
    *h.finalize().as_bytes()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
fn unhex(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

fn blob_file_name(hash: &[u8; 32]) -> String {
    format!("{}.zst", hex(hash))
}

// --- Canonical chunk codec ------------------------------------------------
//
// Per chunk: varint brick count, then each brick as its position in
// zigzag-varint deltas from the previous brick (first delta from the world
// origin, matching the frontier codec's scheme), then the brick itself:
//   0 constant: id (u16)
//   1 cells: 512 ids (u16)
// Bricks are sorted by (x, y, z) first, so the encoding is independent of
// input order — the byte-stability requirement of R2.10. Generation output
// never carries two bricks at one position, the invariant the sorted-delta
// encoding relies on.

const TAG_CONSTANT: u8 = 0;
const TAG_CELLS: u8 = 1;

/// Smallest possible encoded size of one brick: 3 one-byte delta varints +
/// tag + 2 payload bytes. Used for the decoder's allocation guard.
const MIN_BRICK_BYTES: u64 = 6;

fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v as u8) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn put_signed(out: &mut Vec<u8>, v: i64) {
    put_varint(out, ((v << 1) ^ (v >> 63)) as u64);
}

fn cells_of(brick: &Brick) -> [BlockId; BRICK_VOXELS] {
    let mut cells = [AIR; BRICK_VOXELS];
    for (i, c) in cells.iter_mut().enumerate() {
        *c = brick.get(i);
    }
    cells
}

fn constant_id(cells: &[BlockId; BRICK_VOXELS]) -> Option<BlockId> {
    let first = cells[0];
    cells.iter().all(|&c| c == first).then_some(first)
}

/// Canonical bytes of a chunk's bricks (D6): deterministic for the same
/// chunk content whatever order the bricks arrive in.
pub fn canonical_chunk_bytes(bricks: &[(BrickPos, Brick)]) -> Vec<u8> {
    let mut sorted: Vec<&(BrickPos, Brick)> = bricks.iter().collect();
    sorted.sort_unstable_by_key(|(p, _)| (p.x, p.y, p.z));
    let mut out = Vec::with_capacity(bricks.len() * 24 + 16);
    put_varint(&mut out, sorted.len() as u64);
    let (mut x, mut y, mut z) = (0i64, 0i64, 0i64);
    for &(pos, brick) in &sorted {
        put_signed(&mut out, i64::from(pos.x) - x);
        put_signed(&mut out, i64::from(pos.y) - y);
        put_signed(&mut out, i64::from(pos.z) - z);
        (x, y, z) = (i64::from(pos.x), i64::from(pos.y), i64::from(pos.z));
        let cells = cells_of(brick);
        match constant_id(&cells) {
            Some(id) => {
                out.push(TAG_CONSTANT);
                out.extend_from_slice(&id.to_le_bytes());
            }
            None => {
                out.push(TAG_CELLS);
                for id in &cells {
                    out.extend_from_slice(&id.to_le_bytes());
                }
            }
        }
    }
    out.shrink_to_fit();
    out
}

/// Decoder input for untrusted bytes: every read is bounds-checked and
/// returns `Err` instead of panicking. `ctx` picks the error family (the
/// chunk codec reports `BadBlob`, the table codec `BadTable`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum DecodeCtx {
    Blob,
    Table,
}

struct Reader<'a> {
    data: &'a [u8],
    at: usize,
    ctx: DecodeCtx,
}

impl<'a> Reader<'a> {
    fn blob(data: &'a [u8]) -> Self {
        Self {
            data,
            at: 0,
            ctx: DecodeCtx::Blob,
        }
    }

    fn table(data: &'a [u8]) -> Self {
        Self {
            data,
            at: 0,
            ctx: DecodeCtx::Table,
        }
    }

    fn err(&self, msg: &'static str) -> MpCacheError {
        match self.ctx {
            DecodeCtx::Blob => MpCacheError::BadBlob(msg),
            DecodeCtx::Table => MpCacheError::BadTable(msg),
        }
    }

    fn remaining(&self) -> u64 {
        (self.data.len() - self.at) as u64
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], MpCacheError> {
        let end = self
            .at
            .checked_add(n)
            .ok_or_else(|| self.err("length overflow"))?;
        let s = self
            .data
            .get(self.at..end)
            .ok_or_else(|| self.err("truncated"))?;
        self.at = end;
        Ok(s)
    }

    fn u8(&mut self) -> Result<u8, MpCacheError> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, MpCacheError> {
        Ok(u16::from_le_bytes(
            self.take(2)?.try_into().expect("take(2)"),
        ))
    }

    fn i32(&mut self) -> Result<i32, MpCacheError> {
        Ok(i32::from_le_bytes(
            self.take(4)?.try_into().expect("take(4)"),
        ))
    }

    fn u32(&mut self) -> Result<u32, MpCacheError> {
        Ok(u32::from_le_bytes(
            self.take(4)?.try_into().expect("take(4)"),
        ))
    }

    fn u64(&mut self) -> Result<u64, MpCacheError> {
        Ok(u64::from_le_bytes(
            self.take(8)?.try_into().expect("take(8)"),
        ))
    }

    fn varint(&mut self) -> Result<u64, MpCacheError> {
        let mut v = 0u64;
        for shift in (0..70).step_by(7) {
            let b = self.u8()?;
            v |= u64::from(b & 0x7f) << shift;
            if b & 0x80 == 0 {
                return Ok(v);
            }
        }
        Err(self.err("varint too long"))
    }

    fn signed(&mut self) -> Result<i64, MpCacheError> {
        let v = self.varint()?;
        Ok(((v >> 1) as i64) ^ -((v & 1) as i64))
    }
}

/// The bricks of [`canonical_chunk_bytes`] bytes. `Err` on malformed
/// input — never a panic, never an allocation the input cannot justify.
pub fn decode_canonical_chunk(data: &[u8]) -> Result<Vec<(BrickPos, Brick)>, MpCacheError> {
    let mut r = Reader::blob(data);
    let n = r.varint()?;
    if n > r.remaining() / MIN_BRICK_BYTES {
        return Err(r.err("brick count exceeds the bytes"));
    }
    let mut out = Vec::with_capacity(usize::try_from(n).unwrap_or(0).min(data.len() / 4));
    let (mut x, mut y, mut z) = (0i64, 0i64, 0i64);
    for _ in 0..n {
        // Checked: corrupt deltas must Err, never overflow-panic.
        x = x
            .checked_add(r.signed()?)
            .ok_or_else(|| r.err("brick position out of range"))?;
        y = y
            .checked_add(r.signed()?)
            .ok_or_else(|| r.err("brick position out of range"))?;
        z = z
            .checked_add(r.signed()?)
            .ok_or_else(|| r.err("brick position out of range"))?;
        let pos = BrickPos::new(
            i32::try_from(x).map_err(|_| r.err("brick x out of range"))?,
            i32::try_from(y).map_err(|_| r.err("brick y out of range"))?,
            i32::try_from(z).map_err(|_| r.err("brick z out of range"))?,
        );
        let brick = match r.u8()? {
            TAG_CONSTANT => {
                let id = r.u16()?;
                if id == AIR {
                    // `Brick::constant` debug-asserts on air; untrusted
                    // input must error out, never panic.
                    return Err(r.err("air constant brick"));
                }
                Brick::constant(id)
            }
            TAG_CELLS => {
                let src = r.take(BRICK_VOXELS * 2)?;
                let mut cells = [AIR; BRICK_VOXELS];
                for (i, c) in cells.iter_mut().enumerate() {
                    *c = u16::from_le_bytes([src[i * 2], src[i * 2 + 1]]);
                }
                Brick::from_cells(&cells).ok_or_else(|| r.err("empty brick in cells form"))?
            }
            _tag => return Err(r.err("unknown brick tag")),
        };
        out.push((pos, brick));
    }
    if r.remaining() != 0 {
        return Err(r.err("trailing bytes"));
    }
    Ok(out)
}

// --- Filesystem helpers ----------------------------------------------------

/// `<path>.part` — the staging name of an atomic write (R2.8).
fn part_path(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|n| n.to_owned())
        .unwrap_or_else(|| std::ffi::OsStr::new("cache-file").to_owned());
    name.push(".part");
    path.with_file_name(name)
}

/// R2.8 atomic write: stage `<path>.part`, write, rename over `path`.
/// The rename replaces any existing destination (std handles the Windows
/// overwrite case), so a crash mid-write can never expose a half file at
/// the final name — only at the `.part` name, which open cleans up.
fn write_atomic(path: &Path, data: &[u8]) -> Result<(), MpCacheError> {
    let part = part_path(path);
    fs::write(&part, data)?;
    match fs::rename(&part, path) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = fs::remove_file(&part);
            Err(e.into())
        }
    }
}

/// Removes crash leftovers (R2.8): the staged `table.v1.part` /
/// `fields.v1zst.part` / `map.vxmap.part` and any `*.part` inside `blobs/`
/// or `journal/` (interrupted downloads). Best effort — a leftover that
/// cannot be removed is logged and otherwise ignored.
fn clean_leftovers(dir: &Path) {
    for name in ["table.v1.part", "fields.v1zst.part", "map.vxmap.part"] {
        let _ = fs::remove_file(dir.join(name));
    }
    for sub in ["blobs", "journal"] {
        let Ok(entries) = fs::read_dir(dir.join(sub)) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "part")
                && let Err(e) = fs::remove_file(&path)
            {
                log::warn!("could not remove cache leftover {}: {e}", path.display());
            }
        }
    }
}

fn zstd_compress(data: &[u8]) -> Result<Vec<u8>, MpCacheError> {
    zstd::bulk::compress(data, ZSTD_LEVEL).map_err(MpCacheError::Zstd)
}

/// Decompresses with the R2.8 memory cap: output larger than
/// [`MAX_BLOB_RAW_BYTES`] (or a malformed stream) is an error, never an
/// allocation spike.
fn zstd_decompress(data: &[u8]) -> Result<Vec<u8>, MpCacheError> {
    let cap = usize::try_from(MAX_BLOB_RAW_BYTES).unwrap_or(usize::MAX);
    zstd::bulk::decompress(data, cap).map_err(MpCacheError::Zstd)
}

// --- table.v1 --------------------------------------------------------------

/// One chunk row of the index: where the chunk is, what its canonical bytes
/// hash to, and reserved flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableEntry {
    pub key: ChunkKey,
    pub hash: [u8; 32],
    pub flags: u8,
}

/// The latest-sync index of one seed directory (D7). Entries live in a
/// `BTreeMap`, so iteration — and therefore `sorted_hashes` and the encoded
/// byte order — is canonical key order by construction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    pub seed: u64,
    pub map_level: String,
    pub generator_version: u32,
    /// BLAKE3-32 of the canonical fields overlay bytes; 32 zero bytes while
    /// no overlay has been received.
    pub fields_overlay_hash: [u8; 32],
    /// FNV-1a u64 of the map image ([`crate::world_sync::map_image_hash`]);
    /// 0 while no image has been received.
    pub map_image_hash: u64,
    pub entries: BTreeMap<ChunkKey, TableEntry>,
}

impl Table {
    /// Empty table for a new seed directory.
    pub fn new(seed: u64, map_level: &str, generator_version: u32) -> Self {
        Self {
            seed,
            map_level: map_level.to_owned(),
            generator_version,
            fields_overlay_hash: [0u8; 32],
            map_image_hash: 0,
            entries: BTreeMap::new(),
        }
    }

    /// Chunk hashes in canonical sorted key order — the exact input of
    /// [`compute_root`].
    pub fn sorted_hashes(&self) -> Vec<[u8; 32]> {
        self.entries.values().map(|e| e.hash).collect()
    }

    /// The "cycle hash" the connect flow compares (D6).
    pub fn root_hash(&self) -> [u8; 32] {
        compute_root(&self.sorted_hashes(), &self.fields_overlay_hash)
    }

    /// Encodes to `table.v1` bytes: magic, version, seed, map_level,
    /// generator_version, fields overlay hash, map image hash, entry count,
    /// then entries in canonical key order (`x i32, z i32, hash[32],
    /// flags u8`). `Err` if the table could never round-trip (too many
    /// entries, oversized map_level).
    pub fn encode(&self) -> Result<Vec<u8>, MpCacheError> {
        let map_level = self.map_level.as_bytes();
        if map_level.is_empty() || map_level.len() > MAX_MAP_LEVEL_LEN as usize {
            return Err(MpCacheError::BadTable("map_level length out of range"));
        }
        if self.entries.len() as u64 > MAX_TABLE_ENTRIES || self.entries.len() > u32::MAX as usize {
            return Err(MpCacheError::BadTable("too many entries"));
        }
        let mut out = Vec::with_capacity(64 + self.entries.len() * TABLE_ENTRY_LEN as usize);
        out.extend_from_slice(&TABLE_MAGIC);
        out.extend_from_slice(&TABLE_FORMAT_VERSION.to_le_bytes());
        out.extend_from_slice(&self.seed.to_le_bytes());
        out.push(map_level.len() as u8);
        out.extend_from_slice(map_level);
        out.extend_from_slice(&self.generator_version.to_le_bytes());
        out.extend_from_slice(&self.fields_overlay_hash);
        out.extend_from_slice(&self.map_image_hash.to_le_bytes());
        out.extend_from_slice(&(self.entries.len() as u32).to_le_bytes());
        for entry in self.entries.values() {
            out.extend_from_slice(&entry.key.0.to_le_bytes());
            out.extend_from_slice(&entry.key.1.to_le_bytes());
            out.extend_from_slice(&entry.hash);
            out.push(entry.flags);
        }
        Ok(out)
    }

    /// Decodes untrusted `table.v1` bytes. Panic-free and allocation-safe:
    /// every count is checked against the remaining bytes
    /// (`count * min_element_size <= remaining`) and against the hard caps
    /// before anything is allocated.
    pub fn decode(bytes: &[u8]) -> Result<Self, MpCacheError> {
        let mut r = Reader::table(bytes);
        if r.take(TABLE_MAGIC.len())? != TABLE_MAGIC {
            return Err(r.err("bad magic"));
        }
        let version = r.u16()?;
        if version != TABLE_FORMAT_VERSION {
            return Err(r.err("unsupported format version"));
        }
        let seed = r.u64()?;
        let map_len = r.u8()? as usize;
        if map_len == 0 || map_len > MAX_MAP_LEVEL_LEN as usize {
            return Err(r.err("map_level length out of range"));
        }
        let map_level = std::str::from_utf8(r.take(map_len)?)
            .map_err(|_| r.err("map_level not utf8"))?
            .to_owned();
        let generator_version = r.u32()?;
        let mut fields_overlay_hash = [0u8; 32];
        fields_overlay_hash.copy_from_slice(r.take(32)?);
        let map_image_hash = r.u64()?;
        let count = r.u32()?;
        if u64::from(count) > MAX_TABLE_ENTRIES {
            return Err(r.err("entry count over the hard cap"));
        }
        if u64::from(count) * TABLE_ENTRY_LEN > r.remaining() {
            return Err(r.err("entry count exceeds the bytes"));
        }
        let mut entries = BTreeMap::new();
        for _ in 0..count {
            let x = r.i32()?;
            let z = r.i32()?;
            let mut hash = [0u8; 32];
            hash.copy_from_slice(r.take(32)?);
            let flags = r.u8()?;
            let key = (x, z);
            if entries.contains_key(&key) {
                return Err(r.err("duplicate chunk entry"));
            }
            entries.insert(key, TableEntry { key, hash, flags });
        }
        if r.remaining() != 0 {
            return Err(r.err("trailing bytes"));
        }
        Ok(Self {
            seed,
            map_level,
            generator_version,
            fields_overlay_hash,
            map_image_hash,
            entries,
        })
    }
}

// --- MpCache ----------------------------------------------------------------

/// The open cache of one seed directory. All writes go through this type so
/// the R2.8 ordering (blob lands before the table references it; downloads
/// pass through `journal/*.part`) holds everywhere.
///
/// `get` semantics: `Ok(None)` = the table has never seen the chunk (never
/// downloaded, never edited); `Err(..)` = the chunk is referenced but the
/// blob is missing, unreadable or fails its hash — in both cases the caller
/// *needs a download*, and wrong data is never returned silently.
pub struct MpCache {
    seed: u64,
    dir: PathBuf,
    cap_bytes: u64,
    table: Table,
    /// Last-access tick per blob hash (LRU). Blobs never touched in this
    /// session (e.g. orphans found at open) read as tick 0 — oldest.
    touched: HashMap<[u8; 32], u64>,
    tick: u64,
}

impl MpCache {
    /// Opens (creating if needed) `<game_data>/multiplayer_cache/{seed:016x}/`
    /// with the default 2 GB blob cap. A corrupt or seed-mismatched
    /// `table.v1` is a clean `Err(BadTable)` — never a panic, never a
    /// silently rebuilt table.
    pub fn open(seed: u64) -> Result<Self, MpCacheError> {
        Self::open_with_cap(seed, DEFAULT_CAP_BYTES)
    }

    /// Like [`MpCache::open`] with an injectable blob cap (tests; later a
    /// settings entry).
    pub fn open_with_cap(seed: u64, cap_bytes: u64) -> Result<Self, MpCacheError> {
        let dir = crate::game_data::root()
            .join("multiplayer_cache")
            .join(format!("{seed:016x}"));
        fs::create_dir_all(dir.join("blobs"))?;
        fs::create_dir_all(dir.join("journal"))?;
        clean_leftovers(&dir);
        let table_path = dir.join("table.v1");
        let table = if table_path.exists() {
            let bytes = fs::read(&table_path)?;
            let table = Table::decode(&bytes)?;
            if table.seed != seed {
                return Err(MpCacheError::BadTable("table seed mismatch"));
            }
            table
        } else {
            Table::new(
                seed,
                voxel_walkable_map::STOCK_MAP_ID,
                voxel_walkable_map::GENERATOR_VERSION,
            )
        };
        Ok(Self {
            seed,
            dir,
            cap_bytes,
            table,
            touched: HashMap::new(),
            tick: 0,
        })
    }

    pub fn seed(&self) -> u64 {
        self.seed
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn cap_bytes(&self) -> u64 {
        self.cap_bytes
    }

    pub fn table(&self) -> &Table {
        &self.table
    }

    pub fn root_hash(&self) -> [u8; 32] {
        self.table.root_hash()
    }

    pub fn entry(&self, key: ChunkKey) -> Option<&TableEntry> {
        self.table.entries.get(&key)
    }

    fn blob_path(&self, hash: &[u8; 32]) -> PathBuf {
        self.dir.join("blobs").join(blob_file_name(hash))
    }

    fn touch(&mut self, hash: &[u8; 32]) {
        self.tick += 1;
        self.touched.insert(*hash, self.tick);
    }

    /// The cached bricks of `key`, hash-verified on read. See the type docs
    /// for the `Ok(None)` / `Err` split.
    pub fn get(&mut self, key: ChunkKey) -> Result<Option<Vec<(BrickPos, Brick)>>, MpCacheError> {
        let Some(entry) = self.table.entries.get(&key).copied() else {
            return Ok(None);
        };
        let path = self.blob_path(&entry.hash);
        let blob = fs::read(&path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                MpCacheError::BadBlob("blob file missing")
            } else {
                MpCacheError::Io(e)
            }
        })?;
        if blob.len() as u64 > MAX_BLOB_COMPRESSED_BYTES {
            return Err(MpCacheError::BadBlob("compressed blob over the hard cap"));
        }
        let canonical = zstd_decompress(&blob)?;
        let got = chunk_hash(&canonical);
        if got != entry.hash {
            return Err(MpCacheError::HashMismatch {
                expected: entry.hash,
                got,
            });
        }
        let bricks = decode_canonical_chunk(&canonical)?;
        self.touch(&entry.hash);
        Ok(Some(bricks))
    }

    /// The stored blob bytes of `key` **as-is**: the compressed bytes the
    /// cache holds on disk, never re-canonicalised or re-compressed
    /// (R2.10 — chunk-sync serving must send exactly what the cache
    /// stored). `Ok(None)` = the table has never seen the chunk; `Err` =
    /// the chunk is referenced but the blob is missing or unreadable.
    pub fn raw_blob(&mut self, key: ChunkKey) -> Result<Option<Vec<u8>>, MpCacheError> {
        let Some(entry) = self.table.entries.get(&key).copied() else {
            return Ok(None);
        };
        let blob = fs::read(self.blob_path(&entry.hash)).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                MpCacheError::BadBlob("blob file missing")
            } else {
                MpCacheError::Io(e)
            }
        })?;
        if blob.len() as u64 > MAX_BLOB_COMPRESSED_BYTES {
            return Err(MpCacheError::BadBlob("compressed blob over the hard cap"));
        }
        self.touch(&entry.hash);
        Ok(Some(blob))
    }

    /// Local write path (edits made while playing): canonicalise, hash,
    /// zstd, land the blob atomically, *then* point the table at it and
    /// save. Returns the new chunk hash.
    pub fn put_chunk(
        &mut self,
        key: ChunkKey,
        bricks: &[(BrickPos, Brick)],
    ) -> Result<[u8; 32], MpCacheError> {
        let canonical = canonical_chunk_bytes(bricks);
        let hash = chunk_hash(&canonical);
        let blob = zstd_compress(&canonical)?;
        write_atomic(&self.blob_path(&hash), &blob)?;
        self.insert_entry(key, hash);
        self.save_table()?;
        Ok(hash)
    }

    /// Network receive path (R2.8 journal flow): verify the received blob
    /// against `expected_hash` *before* it is staged, stage it as
    /// `journal/dl-<hash>.part`, rename into `blobs/`, then update and save
    /// the table. Any failure leaves no blob and no table change behind.
    pub fn store_downloaded(
        &mut self,
        key: ChunkKey,
        blob: &[u8],
        expected_hash: [u8; 32],
    ) -> Result<(), MpCacheError> {
        if blob.len() as u64 > MAX_BLOB_COMPRESSED_BYTES {
            return Err(MpCacheError::BadBlob("compressed blob over the hard cap"));
        }
        let canonical = zstd_decompress(blob)?;
        let got = chunk_hash(&canonical);
        if got != expected_hash {
            return Err(MpCacheError::HashMismatch {
                expected: expected_hash,
                got,
            });
        }
        // Structural check too: the bytes must decode, not merely hash.
        decode_canonical_chunk(&canonical)?;
        let part = self
            .dir
            .join("journal")
            .join(format!("dl-{}.part", hex(&expected_hash)));
        fs::write(&part, blob)?;
        if let Err(e) = fs::rename(&part, self.blob_path(&expected_hash)) {
            let _ = fs::remove_file(&part);
            return Err(e.into());
        }
        self.insert_entry(key, expected_hash);
        self.save_table()?;
        Ok(())
    }

    /// Stores the received fields overlay (canonical bytes, WP-6/7 define
    /// the wire form): hash it, land `fields.v1zst` atomically, point the
    /// table at the new overlay hash and save. Returns the overlay hash.
    pub fn put_fields(&mut self, canonical: &[u8]) -> Result<[u8; 32], MpCacheError> {
        let hash = chunk_hash(canonical);
        let blob = zstd_compress(canonical)?;
        write_atomic(&self.dir.join("fields.v1zst"), &blob)?;
        self.table.fields_overlay_hash = hash;
        self.save_table()?;
        Ok(hash)
    }

    /// `Ok(None)` while no overlay hash is recorded; hash-verified bytes
    /// otherwise. A file that contradicts the table is an `Err`.
    pub fn get_fields(&self) -> Result<Option<Vec<u8>>, MpCacheError> {
        if self.table.fields_overlay_hash == [0u8; 32] {
            return Ok(None);
        }
        let blob = fs::read(self.dir.join("fields.v1zst")).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                MpCacheError::BadBlob("fields file missing")
            } else {
                MpCacheError::Io(e)
            }
        })?;
        let canonical = zstd_decompress(&blob)?;
        let got = chunk_hash(&canonical);
        if got != self.table.fields_overlay_hash {
            return Err(MpCacheError::HashMismatch {
                expected: self.table.fields_overlay_hash,
                got,
            });
        }
        Ok(Some(canonical))
    }

    /// Stores the received map image after verifying it against
    /// [`crate::world_sync::map_image_hash`]; returns the recorded hash.
    pub fn put_map_image(&mut self, bytes: &[u8]) -> Result<u64, MpCacheError> {
        let hash = crate::world_sync::map_image_hash(bytes);
        write_atomic(&self.dir.join("map.vxmap"), bytes)?;
        self.table.map_image_hash = hash;
        self.save_table()?;
        Ok(hash)
    }

    /// `Ok(None)` while no map image hash is recorded; hash-verified bytes
    /// otherwise.
    pub fn get_map_image(&self) -> Result<Option<Vec<u8>>, MpCacheError> {
        if self.table.map_image_hash == 0 {
            return Ok(None);
        }
        let bytes = fs::read(self.dir.join("map.vxmap")).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                MpCacheError::BadMap("map image file missing")
            } else {
                MpCacheError::Io(e)
            }
        })?;
        let hash = crate::world_sync::map_image_hash(&bytes);
        if hash != self.table.map_image_hash {
            return Err(MpCacheError::BadMap("map image hash mismatch"));
        }
        Ok(Some(bytes))
    }

    /// Rewrites `table.v1` atomically. Callers must have landed every blob
    /// the new table references first — [`Self::put_chunk`],
    /// [`Self::store_downloaded`], [`Self::put_fields`] and
    /// [`Self::put_map_image`] all keep that order internally.
    pub fn save_table(&self) -> Result<(), MpCacheError> {
        let bytes = self.table.encode()?;
        write_atomic(&self.dir.join("table.v1"), &bytes)
    }

    fn insert_entry(&mut self, key: ChunkKey, hash: [u8; 32]) {
        self.table.entries.insert(
            key,
            TableEntry {
                key,
                hash,
                flags: 0,
            },
        );
        self.touch(&hash);
    }

    /// Table entries whose blob file is not on disk (the cheap half of
    /// "needs download"; corrupt-but-present blobs surface as `Err` from
    /// [`Self::get`]).
    pub fn missing_keys(&self) -> Vec<ChunkKey> {
        self.table
            .entries
            .keys()
            .filter(|key| !self.blob_path(&self.table.entries[*key].hash).is_file())
            .copied()
            .collect()
    }

    /// Chunks a peer table (foreign root / connect flow) references that we
    /// do not have byte-identical: absent entries, hash drift and missing
    /// blobs all land in the result, in the peer's canonical key order.
    pub fn needs_download(&self, peer: &Table) -> Vec<ChunkKey> {
        peer.entries
            .keys()
            .filter(|key| match self.table.entries.get(*key) {
                // Never seen this chunk.
                None => true,
                Some(entry) => {
                    // Hash drift, or the blob did not land (yet).
                    entry.hash != peer.entries[*key].hash || !self.blob_path(&entry.hash).is_file()
                }
            })
            .copied()
            .collect()
    }

    /// Total bytes of the blobs currently on disk: only real
    /// `{hash_hex}.zst` files count (stray `*.part` staging files and
    /// unreadable entries are ignored — they can never be evicted anyway).
    pub fn blob_bytes(&self) -> u64 {
        let Ok(entries) = fs::read_dir(self.dir.join("blobs")) else {
            return 0;
        };
        entries
            .flatten()
            .filter(|e| hash_from_blob_name(&e.path()).is_some())
            .filter_map(|e| e.metadata().ok())
            .filter(|m| m.is_file())
            .map(|m| m.len())
            .sum()
    }

    /// LRU enforcement (R2.8): while `blobs/` exceeds the cap, delete the
    /// least-recently-touched blob that the current table does **not**
    /// reference; referenced blobs are never evicted, so a full table over
    /// a tiny cap simply stays over. Returns the bytes freed.
    pub fn enforce_cap(&mut self) -> Result<u64, MpCacheError> {
        let mut total = self.blob_bytes();
        let mut freed = 0u64;
        while total > self.cap_bytes {
            let mut orphans: Vec<([u8; 32], u64, u64)> = Vec::new();
            let Ok(entries) = fs::read_dir(self.dir.join("blobs")) else {
                break;
            };
            for entry in entries.flatten() {
                let Some(hash) = hash_from_blob_name(&entry.path()) else {
                    continue;
                };
                if self.table.entries.values().any(|e| e.hash == hash) {
                    continue;
                }
                let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                let tick = self.touched.get(&hash).copied().unwrap_or(0);
                orphans.push((hash, tick, size));
            }
            if orphans.is_empty() {
                break;
            }
            // Oldest tick first; ties broken by hash for determinism.
            orphans.sort_unstable_by_key(|(hash, tick, _)| (*tick, *hash));
            let (hash, _, size) = orphans[0];
            fs::remove_file(self.blob_path(&hash))?;
            self.touched.remove(&hash);
            total = total.saturating_sub(size);
            freed += size;
        }
        Ok(freed)
    }
}

/// Parses `{hash_hex}.zst` blob file names; `None` for anything else (a
/// foreign or corrupt file is simply never evicted nor read).
fn hash_from_blob_name(path: &Path) -> Option<[u8; 32]> {
    let name = path.file_name()?.to_str()?;
    let hex = name.strip_suffix(".zst")?;
    if hex.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

// --- Tests ------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_data;
    use serde::{Deserialize, Serialize};
    use std::sync::{MutexGuard, OnceLock};
    use voxel_walkable_map::{
        FrontierLayout, GENERATOR_VERSION, STOCK_MAP_ID, build_frontier_chunk,
    };

    /// Fixed inputs of the golden vectors: the same seed / map_level the
    /// connect flow would agree on, three frontier chunks well outside the
    /// farm rectangle (pure seeded generation, no farm-cache involvement).
    const GOLDEN_SEED: u64 = 1;
    const GOLDEN_FIRST_NUMBER: u16 = 100;
    const GOLDEN_KEYS: [(i32, i32); 3] = [(20, 0), (20, 1), (21, 0)];
    /// The golden file pins a prefix of each chunk's canonical bytes plus
    /// the hash of the *whole* thing — identity is hash-pinned, the prefix
    /// catches codec drift the hash would also catch but localises it.
    const GOLDEN_PREFIX_LEN: usize = 256;

    /// Redirects `game_data` into a unique temp dir for the duration of one
    /// test (never the real `game_data/` or `%APPDATA%`), serialised
    /// against every other test root user via `game_data::TEST_LOCK`.
    struct TempRoot {
        dir: PathBuf,
        _lock: MutexGuard<'static, ()>,
    }

    impl TempRoot {
        fn new(tag: &str) -> Self {
            let lock = game_data::TEST_LOCK
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let dir = std::env::temp_dir().join(format!(
                "voxel-mp-cache-{tag}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or(0)
            ));
            fs::create_dir_all(&dir).expect("create temp dir");
            game_data::set_test_root(Some(dir.clone()));
            Self { dir, _lock: lock }
        }

        fn seed_dir(&self, seed: u64) -> PathBuf {
            self.dir
                .join("multiplayer_cache")
                .join(format!("{seed:016x}"))
        }
    }

    impl Drop for TempRoot {
        fn drop(&mut self) {
            game_data::set_test_root(None);
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    /// A deterministic synthetic chunk: a constant brick, a mixed-cell brick
    /// with air holes (exercises the mask path) and a negative position
    /// (exercises negative deltas). `tag` shifts every block id.
    fn synthetic_chunk(tag: u16) -> Vec<(BrickPos, Brick)> {
        let mut cells = [AIR; BRICK_VOXELS];
        for (i, c) in cells.iter_mut().enumerate() {
            *c = if i % 3 == 0 {
                AIR
            } else {
                1 + tag + (i % 5) as u16
            };
        }
        vec![
            (BrickPos::new(1, 2, 3), Brick::constant(1 + tag)),
            (
                BrickPos::new(0, 0, 0),
                Brick::from_cells(&cells).expect("mixed cells are not all air"),
            ),
            (BrickPos::new(-4, 7, 2), Brick::constant(40 + tag)),
        ]
    }

    fn vectors_path() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../docs/multiplayer/mp_cache_vectors.json")
    }

    /// Regenerates the golden chunks from scratch (fresh `FrontierLayout`
    /// every call — genuinely independent generations).
    fn generate_golden() -> GeneratedChunks {
        let layout = FrontierLayout::new(GOLDEN_SEED, GOLDEN_FIRST_NUMBER);
        GOLDEN_KEYS
            .into_iter()
            .map(|key| {
                let bricks = build_frontier_chunk(&layout, key.0, key.1);
                assert!(
                    !bricks.is_empty(),
                    "golden chunk {key:?} generated empty — pick different vector keys"
                );
                (key, bricks)
            })
            .collect()
    }

    #[derive(Serialize)]
    struct GoldenVectors {
        source: &'static str,
        generated_by: &'static str,
        note: &'static str,
        seed: u64,
        first_number: u16,
        map_level: &'static str,
        generator_version: u32,
        fields_overlay_hash: String,
        canonical_prefix_len: usize,
        root_hash: String,
        chunks: Vec<GoldenChunk>,
    }

    #[derive(Serialize, Deserialize)]
    struct GoldenChunk {
        key: [i32; 2],
        hash: String,
        canonical_len: usize,
        canonical_prefix_hex: String,
    }

    #[derive(Deserialize)]
    struct GoldenFile {
        source: String,
        seed: u64,
        first_number: u16,
        map_level: String,
        generator_version: u32,
        fields_overlay_hash: String,
        canonical_prefix_len: usize,
        root_hash: String,
        chunks: Vec<GoldenChunk>,
    }

    /// **Real generation**, not synthetic: re-run with
    /// `cargo test -p voxel_game mp_cache -- --ignored` after any change to
    /// the codec, the generator or `GENERATOR_VERSION`, and review the diff.
    /// The committed vectors were produced exactly this way.
    #[test]
    #[ignore = "regenerates docs/multiplayer/mp_cache_vectors.json; run explicitly with --ignored"]
    fn regenerate_golden_vectors() {
        let chunks: Vec<GoldenChunk> = generate_golden()
            .into_iter()
            .map(|(key, bricks)| {
                let canonical = canonical_chunk_bytes(&bricks);
                GoldenChunk {
                    key: [key.0, key.1],
                    hash: hex(&chunk_hash(&canonical)),
                    canonical_len: canonical.len(),
                    canonical_prefix_hex: hex(&canonical[..GOLDEN_PREFIX_LEN.min(canonical.len())]),
                }
            })
            .collect();
        let mut table = Table::new(GOLDEN_SEED, STOCK_MAP_ID, GENERATOR_VERSION);
        for (key, bricks) in generate_golden() {
            let hash = chunk_hash(&canonical_chunk_bytes(&bricks));
            table.entries.insert(
                key,
                TableEntry {
                    key,
                    hash,
                    flags: 0,
                },
            );
        }
        let vectors = GoldenVectors {
            source: "real-generation",
            generated_by: "game/src/mp_cache.rs tests::regenerate_golden_vectors",
            note: "Canonical UNCOMPRESSED bytes are pinned: chunk hashes and the root cover \
                   them, and zstd output may drift across zstd versions, so blob bytes are \
                   NOT pinned. canonical_prefix_hex is the first canonical_prefix_len bytes \
                   of the chunk's canonical encoding. Regenerate with: cargo test -p \
                   voxel_game mp_cache -- --ignored",
            seed: GOLDEN_SEED,
            first_number: GOLDEN_FIRST_NUMBER,
            map_level: STOCK_MAP_ID,
            generator_version: GENERATOR_VERSION,
            fields_overlay_hash: hex(&[0u8; 32]),
            canonical_prefix_len: GOLDEN_PREFIX_LEN,
            root_hash: hex(&table.root_hash()),
            chunks,
        };
        let json = serde_json::to_string_pretty(&vectors).expect("serialize vectors");
        fs::write(vectors_path(), json).expect("write mp_cache_vectors.json");
    }

    /// R2.10 golden vector: real generation for a fixed seed reproduces the
    /// committed hashes, canonical byte prefixes, lengths and the root hash
    /// in `docs/multiplayer/mp_cache_vectors.json` (handshake_vectors.rs
    /// pattern — the file must exist; a missing file fails loudly).
    #[test]
    fn golden_vector_matches_real_generation() {
        let text =
            fs::read_to_string(vectors_path()).expect("docs/multiplayer/mp_cache_vectors.json");
        let vectors: GoldenFile = serde_json::from_str(&text).expect("parse mp_cache_vectors.json");
        // The committed vectors must be the real ones, never a synthetic
        // stand-in (R2.10 prominence requirement).
        assert_eq!(
            vectors.source, "real-generation",
            "vectors file is not flagged as real generation"
        );
        assert_eq!(vectors.seed, GOLDEN_SEED);
        assert_eq!(vectors.first_number, GOLDEN_FIRST_NUMBER);
        assert_eq!(vectors.map_level, STOCK_MAP_ID);
        assert_eq!(vectors.generator_version, GENERATOR_VERSION);
        assert_eq!(vectors.canonical_prefix_len, GOLDEN_PREFIX_LEN);
        assert_eq!(vectors.fields_overlay_hash, hex(&[0u8; 32]));
        assert_eq!(vectors.chunks.len(), GOLDEN_KEYS.len());

        let generated = generate_golden();
        let mut table = Table::new(GOLDEN_SEED, STOCK_MAP_ID, GENERATOR_VERSION);
        for ((key, bricks), recorded) in generated.iter().zip(vectors.chunks.iter()) {
            assert_eq!(recorded.key, [key.0, key.1], "chunk key order drift");
            let canonical = canonical_chunk_bytes(bricks);
            assert_eq!(
                canonical.len(),
                recorded.canonical_len,
                "chunk {key:?} length drift"
            );
            let prefix = &canonical[..GOLDEN_PREFIX_LEN.min(canonical.len())];
            assert_eq!(
                hex(prefix),
                recorded.canonical_prefix_hex,
                "chunk {key:?} canonical prefix drift"
            );
            let hash = chunk_hash(&canonical);
            assert_eq!(hex(&hash), recorded.hash, "chunk {key:?} hash drift");
            table.entries.insert(
                *key,
                TableEntry {
                    key: *key,
                    hash,
                    flags: 0,
                },
            );
        }
        assert_eq!(
            hex(&table.root_hash()),
            vectors.root_hash,
            "stock root hash drift"
        );
    }

    /// R2.10 blob byte stability: two *independent* generations (fresh
    /// layouts) produce byte-identical canonical encodes, and the encoding
    /// is independent of the input brick order.
    #[test]
    fn blob_byte_stability_independent_generations() {
        let generated = generate_golden();
        let (key, bricks) = &generated[0];
        let canonical_a = canonical_chunk_bytes(bricks);
        // Second, genuinely independent generation.
        let layout = FrontierLayout::new(GOLDEN_SEED, GOLDEN_FIRST_NUMBER);
        let again = build_frontier_chunk(&layout, key.0, key.1);
        let canonical_b = canonical_chunk_bytes(&again);
        assert_eq!(
            canonical_a, canonical_b,
            "independent generations of chunk {key:?} differ"
        );
        // Order independence: a shuffled input encodes to the same bytes.
        let mut shuffled: Vec<(BrickPos, Brick)> = again.clone();
        shuffled.reverse();
        shuffled.rotate_left(7);
        assert_eq!(canonical_chunk_bytes(&shuffled), canonical_a);
        // And the hash is stable across all of it.
        assert_eq!(chunk_hash(&canonical_a), chunk_hash(&canonical_b));
    }

    /// Golden generation data, shared between tests via `OnceLock` (this
    /// is *not* used for the independence assertions, which regenerate on
    /// their own).
    type GeneratedChunks = Vec<(ChunkKey, Vec<(BrickPos, Brick)>)>;

    fn shared_generated() -> &'static GeneratedChunks {
        static GENERATED: OnceLock<GeneratedChunks> = OnceLock::new();
        GENERATED.get_or_init(generate_golden)
    }

    /// Real generated chunks survive canonical encode → decode → re-encode
    /// byte-identically (the property the whole content-addressing rests
    /// on), including the zstd blob layer.
    #[test]
    fn real_chunk_codec_roundtrip() {
        let (key, bricks) = &shared_generated()[1];
        let canonical = canonical_chunk_bytes(bricks);
        let decoded = decode_canonical_chunk(&canonical).expect("decode real chunk");
        assert_eq!(decoded.len(), bricks.len());
        assert_eq!(
            canonical_chunk_bytes(&decoded),
            canonical,
            "chunk {key:?} does not re-encode byte-identically"
        );
        // The blob layer: compress → decompress → hash matches.
        let blob = zstd_compress(&canonical).expect("compress");
        let back = zstd_decompress(&blob).expect("decompress");
        assert_eq!(back, canonical);
        assert_eq!(chunk_hash(&back), chunk_hash(&canonical));
    }

    /// R2.10 table round-trip + panic-free decoder property loop: every
    /// truncation, every byte mutation and every cap violation yields a
    /// clean `Err` — never a panic, never a silently accepted table.
    #[test]
    fn table_roundtrip_and_panic_free() {
        let mut table = Table::new(7, STOCK_MAP_ID, GENERATOR_VERSION);
        table.fields_overlay_hash = chunk_hash(b"overlay");
        table.map_image_hash = 0xdead_beef_cafe_babe;
        for i in 0..5i32 {
            let key = (i, -i);
            table.entries.insert(
                key,
                TableEntry {
                    key,
                    hash: chunk_hash(&[i as u8; 32]),
                    flags: 0,
                },
            );
        }
        let bytes = table.encode().expect("encode");
        let decoded = Table::decode(&bytes).expect("decode");
        assert_eq!(decoded, table);
        assert_eq!(decoded.root_hash(), table.root_hash());
        assert_eq!(decoded.map_level, STOCK_MAP_ID);
        assert_eq!(decoded.generator_version, GENERATOR_VERSION);
        assert_eq!(decoded.seed, 7);

        // Every truncation must Err.
        for len in 0..bytes.len() {
            assert!(
                Table::decode(&bytes[..len]).is_err(),
                "truncation at {len} decoded"
            );
        }

        // Deterministic mutation loop: 3000 rounds of byte flips and
        // overwrites; the decoder must never panic (R2.8).
        let mut state = 0x1234_5678_9abc_def0u64;
        let mut data = bytes.clone();
        for _ in 0..3000 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let pos = (state % data.len() as u64) as usize;
            data[pos] ^= 1u8 << (state % 8) as u32;
            for _ in 0..(state % 4) {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                let pos = (state % data.len() as u64) as usize;
                data[pos] = (state >> 32) as u8;
            }
            let _ = Table::decode(&data);
        }

        // Hard caps and structural rules, at computed offsets.
        let count_at = 4 + 2 + 8 + 1 + table.map_level.len() + 4 + 32 + 8;
        let mut bad = bytes.clone();
        bad[count_at..count_at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(matches!(
            Table::decode(&bad),
            Err(MpCacheError::BadTable(_))
        ));
        let mut bad = bytes.clone();
        bad[0] = b'X'; // magic
        assert!(matches!(
            Table::decode(&bad),
            Err(MpCacheError::BadTable(_))
        ));
        let mut bad = bytes.clone();
        bad[4..6].copy_from_slice(&2u16.to_le_bytes()); // unknown version
        assert!(matches!(
            Table::decode(&bad),
            Err(MpCacheError::BadTable(_))
        ));
        let mut bad = bytes.clone();
        bad.push(0); // trailing byte
        assert!(matches!(
            Table::decode(&bad),
            Err(MpCacheError::BadTable(_))
        ));
        // Duplicate keys are rejected (entries are stored sorted, so the
        // second entry's key is overwritten onto the first one's). Entries
        // start after the 4-byte count field.
        let mut dup = bytes.clone();
        let entry1 = count_at + 4 + TABLE_ENTRY_LEN as usize;
        dup[entry1..entry1 + 4].copy_from_slice(&0i32.to_le_bytes());
        dup[entry1 + 4..entry1 + 8].copy_from_slice(&0i32.to_le_bytes());
        assert!(matches!(
            Table::decode(&dup),
            Err(MpCacheError::BadTable(_))
        ));
        // Oversized map_level.
        let mut big = Table::new(7, &"x".repeat(65), GENERATOR_VERSION);
        big.entries = table.entries.clone();
        assert!(big.encode().is_err());
    }

    /// R2.10 cache round-trip identity: write → drop → re-open → verify,
    /// for chunks, the fields overlay and the map image.
    #[test]
    fn cache_roundtrip_identity() {
        let root = TempRoot::new("roundtrip");
        let bricks = synthetic_chunk(3);
        let canonical = canonical_chunk_bytes(&bricks);
        let hash = {
            let mut cache = MpCache::open(42).expect("open");
            cache.put_chunk((5, 6), &bricks).expect("put")
        };
        assert_eq!(hash, chunk_hash(&canonical));
        let mut cache = MpCache::open(42).expect("reopen");
        assert_eq!(cache.entry((5, 6)).map(|e| e.hash), Some(hash));
        let got = cache.get((5, 6)).expect("get").expect("some");
        assert_eq!(
            canonical_chunk_bytes(&got),
            canonical,
            "reopened chunk re-encodes differently"
        );
        // Unknown key: never downloaded, never edited.
        assert!(cache.get((9, 9)).expect("unknown key").is_none());
        // Fields overlay round-trip, hash-recorded in the table.
        let overlay = b"fields-overlay-bytes".to_vec();
        let overlay_hash = cache.put_fields(&overlay).expect("put fields");
        assert_eq!(overlay_hash, chunk_hash(&overlay));
        assert_eq!(
            cache.get_fields().expect("get fields").as_deref(),
            Some(overlay.as_slice())
        );
        // Map image round-trip, FNV-1a verified.
        let img = b"\x89PNG-fake-map-image-bytes".to_vec();
        let img_hash = cache.put_map_image(&img).expect("put map");
        assert_eq!(img_hash, crate::world_sync::map_image_hash(&img));
        assert_eq!(
            cache.get_map_image().expect("get map").as_deref(),
            Some(img.as_slice())
        );
        drop(cache);
        // Everything survives the reopen, roots included.
        let cache = MpCache::open(42).expect("reopen 2");
        assert_eq!(cache.table().fields_overlay_hash, overlay_hash);
        assert_eq!(cache.table().map_image_hash, img_hash);
        assert_eq!(cache.root_hash(), cache.table().root_hash());
        assert!(root.seed_dir(42).join("table.v1").is_file());
        assert!(
            root.seed_dir(42)
                .join("blobs")
                .join(blob_file_name(&hash))
                .is_file()
        );
    }

    /// R2.10 self-heal: a corrupt blob is a download signal (never wrong
    /// data, never a panic); re-downloading heals it; a missing blob is the
    /// same signal.
    #[test]
    fn self_heal_corrupt_blob() {
        let root = TempRoot::new("selfheal");
        let bricks = synthetic_chunk(1);
        let canonical = canonical_chunk_bytes(&bricks);
        let hash = chunk_hash(&canonical);
        let blob_path = root.seed_dir(7).join("blobs").join(blob_file_name(&hash));
        {
            let mut cache = MpCache::open(7).expect("open");
            assert_eq!(cache.put_chunk((1, 2), &bricks).expect("put"), hash);
        }
        // Corrupt in place: frame magic plus a mid-stream byte.
        let mut blob = fs::read(&blob_path).expect("blob");
        blob[0] ^= 0xff;
        let mid = blob.len() / 2;
        blob[mid] ^= 0xff;
        fs::write(&blob_path, &blob).expect("corrupt");
        let mut cache = MpCache::open(7).expect("reopen");
        assert!(
            cache.get((1, 2)).is_err(),
            "corrupt blob must not decode silently"
        );
        // The table still references the chunk: self-heal re-downloads, it
        // does not silently forget.
        assert_eq!(cache.entry((1, 2)).map(|e| e.hash), Some(hash));
        // Re-downloading over the corrupt blob heals it.
        let good_blob = zstd_compress(&canonical).expect("recompress");
        cache
            .store_downloaded((1, 2), &good_blob, hash)
            .expect("heal");
        let got = cache.get((1, 2)).expect("get after heal").expect("some");
        assert_eq!(canonical_chunk_bytes(&got), canonical);
        // A missing blob is likewise a download signal, and the table keeps
        // pointing at it until a fresh blob lands.
        fs::remove_file(&blob_path).expect("remove blob");
        assert!(matches!(cache.get((1, 2)), Err(MpCacheError::BadBlob(_))));
        assert_eq!(cache.missing_keys(), vec![(1, 2)]);
        cache.put_chunk((1, 2), &bricks).expect("re-put");
        assert!(cache.get((1, 2)).expect("get").is_some());
        assert!(cache.missing_keys().is_empty());
    }

    /// Corrupt or truncated `table.v1` is a clean `Err` on open — never a
    /// panic, never a silently rebuilt table; a foreign table (seed
    /// mismatch) is rejected too.
    #[test]
    fn corrupt_table_v1_open_is_clean_err() {
        let root = TempRoot::new("badtable");
        {
            let mut cache = MpCache::open(9).expect("open");
            cache.put_chunk((1, 1), &synthetic_chunk(2)).expect("put");
        }
        let table_path = root.seed_dir(9).join("table.v1");
        let full = fs::read(&table_path).expect("table");
        fs::write(&table_path, &full[..full.len() / 2]).expect("truncate");
        assert!(matches!(MpCache::open(9), Err(MpCacheError::BadTable(_))));
        fs::write(&table_path, b"definitely not a vxmt table").expect("garbage");
        assert!(MpCache::open(9).is_err());
        // A valid table sitting in another seed's directory: mismatch.
        fs::create_dir_all(root.seed_dir(11)).expect("dir 11");
        fs::write(root.seed_dir(11).join("table.v1"), &full).expect("cross-seed");
        assert!(matches!(MpCache::open(11), Err(MpCacheError::BadTable(_))));
        // No table at all: fresh empty one with the stock identity.
        let cache = MpCache::open(12).expect("fresh open");
        assert!(cache.table().entries.is_empty());
        assert_eq!(cache.table().map_level, STOCK_MAP_ID);
        assert_eq!(cache.table().generator_version, GENERATOR_VERSION);
        assert_eq!(cache.table().seed, 12);
    }

    /// R2.10 LRU accounting, exact: at the cap, orphans go oldest-first and
    /// table-referenced blobs are *never* evicted; the byte accounting matches
    /// the file sizes to the byte.
    #[test]
    fn lru_accounting_exact() {
        let root = TempRoot::new("lru");
        let (a, b, c, d, e) = (
            synthetic_chunk(1),
            synthetic_chunk(2),
            synthetic_chunk(3),
            synthetic_chunk(4),
            synthetic_chunk(5),
        );
        let (ha, hb, hc, hd, he) = {
            let mut cache = MpCache::open_with_cap(5, 0).expect("open");
            let ha = cache.put_chunk((1, 0), &a).expect("put a");
            let hb = cache.put_chunk((2, 0), &b).expect("put b");
            let hc = cache.put_chunk((1, 0), &c).expect("re-put c"); // a orphaned
            let hd = cache.put_chunk((3, 0), &d).expect("put d");
            let he = cache.put_chunk((3, 0), &e).expect("re-put e"); // d orphaned
            (ha, hb, hc, hd, he)
        };
        let blob = |h: &[u8; 32]| root.seed_dir(5).join("blobs").join(blob_file_name(h));
        let size = |h: &[u8; 32]| fs::metadata(blob(h)).expect("blob file").len();
        // Sizes up front: enforcement deletes the orphans below.
        let (size_a, size_b, size_c, size_d, size_e) =
            (size(&ha), size(&hb), size(&hc), size(&hd), size(&he));
        let total = size_a + size_b + size_c + size_d + size_e;
        let mut cache = MpCache::open_with_cap(5, 0).expect("reopen");
        assert_eq!(cache.blob_bytes(), total);
        // Cap 0: every orphan goes, referenced blobs stay.
        let freed = cache.enforce_cap().expect("enforce");
        assert_eq!(freed, size_a + size_d);
        assert!(!blob(&ha).exists(), "oldest orphan must be evicted");
        assert!(!blob(&hd).exists(), "second orphan must be evicted");
        assert!(blob(&hb).exists() && blob(&hc).exists() && blob(&he).exists());
        assert_eq!(
            cache.blob_bytes(),
            size_b + size_c + size_e,
            "byte accounting must be exact"
        );
        // Nothing left to free: everything on disk is table-referenced.
        assert_eq!(cache.enforce_cap().expect("enforce 2"), 0);
        // The survivors still read back.
        assert!(cache.get((1, 0)).expect("get c").is_some());
        assert!(cache.get((2, 0)).expect("get b").is_some());
        assert!(cache.get((3, 0)).expect("get e").is_some());
        assert!(cache.missing_keys().is_empty());
    }

    /// R2.10 atomic-write leftovers: staged `*.part` files and journal
    /// debris from a crash are ignored on load and cleaned up — the valid
    /// `table.v1` beside them still opens.
    #[test]
    fn atomic_leftovers_ignored_on_load() {
        let root = TempRoot::new("leftovers");
        {
            let mut cache = MpCache::open(3).expect("open");
            cache.put_chunk((0, 1), &synthetic_chunk(5)).expect("put");
        }
        let dir = root.seed_dir(3);
        fs::write(dir.join("table.v1.part"), b"half-written table").expect("stage");
        fs::write(
            dir.join("journal").join("dl-deadbeef.part"),
            b"half-download",
        )
        .expect("journal");
        fs::write(dir.join("blobs").join("ffff.zst.part"), b"half-blob").expect("blobs");
        let mut cache = MpCache::open(3).expect("open with leftovers");
        assert!(cache.get((0, 1)).expect("get").is_some());
        assert!(
            !dir.join("table.v1.part").exists(),
            "table leftover cleaned"
        );
        assert!(
            !dir.join("journal").join("dl-deadbeef.part").exists(),
            "journal cleaned"
        );
        assert!(
            !dir.join("blobs").join("ffff.zst.part").exists(),
            "blob leftover cleaned"
        );
        // The stray `.part` never counted towards the LRU bytes.
        assert_eq!(
            cache.blob_bytes(),
            fs::metadata(
                dir.join("blobs")
                    .join(blob_file_name(&cache.entry((0, 1)).expect("entry").hash))
            )
            .expect("blob")
            .len()
        );
    }

    /// The download flow verifies before anything lands: a wrong expected
    /// hash leaves no blob, no table entry and no journal debris; a good one
    /// lands atomically and survives the reopen.
    #[test]
    fn store_downloaded_verifies_before_landing() {
        let root = TempRoot::new("storedl");
        let bricks = synthetic_chunk(6);
        let canonical = canonical_chunk_bytes(&bricks);
        let hash = chunk_hash(&canonical);
        let blob = zstd_compress(&canonical).expect("compress");
        let mut cache = MpCache::open(11).expect("open");
        // Wrong expected hash: rejected outright.
        let wrong = chunk_hash(b"other content");
        assert!(matches!(
            cache.store_downloaded((1, 1), &blob, wrong),
            Err(MpCacheError::HashMismatch { .. })
        ));
        assert!(cache.entry((1, 1)).is_none());
        assert!(
            fs::read_dir(cache.dir().join("blobs"))
                .expect("blobs")
                .next()
                .is_none()
        );
        assert!(
            fs::read_dir(cache.dir().join("journal"))
                .expect("journal")
                .next()
                .is_none()
        );
        // Garbage that is not even a zstd frame: rejected, nothing lands.
        assert!(cache.store_downloaded((1, 1), b"not zstd", hash).is_err());
        // Good store: lands, table updated, journal drained by the rename.
        cache.store_downloaded((1, 1), &blob, hash).expect("store");
        assert!(
            root.seed_dir(11)
                .join("blobs")
                .join(blob_file_name(&hash))
                .is_file()
        );
        assert_eq!(cache.entry((1, 1)).map(|e| e.hash), Some(hash));
        assert!(
            fs::read_dir(cache.dir().join("journal"))
                .expect("journal")
                .next()
                .is_none()
        );
        drop(cache);
        let mut cache = MpCache::open(11).expect("reopen");
        assert_eq!(cache.entry((1, 1)).map(|e| e.hash), Some(hash));
        assert!(cache.get((1, 1)).expect("get").is_some());
    }

    /// Missing/stale enumeration against a foreign table: absent entries,
    /// hash drift and vanished blobs all show up as needs-download.
    #[test]
    fn needs_download_diffs_against_peer_table() {
        let root = TempRoot::new("diff");
        let bricks = synthetic_chunk(7);
        let hash = {
            let mut c = MpCache::open(13).expect("open");
            c.put_chunk((1, 1), &bricks).expect("put")
        };
        let mut peer = Table::new(13, STOCK_MAP_ID, GENERATOR_VERSION);
        peer.entries.insert(
            (1, 1),
            TableEntry {
                key: (1, 1),
                hash,
                flags: 0,
            },
        );
        peer.entries.insert(
            (2, 2),
            TableEntry {
                key: (2, 2),
                hash: chunk_hash(b"peer-only"),
                flags: 0,
            },
        );
        let mut drifted = Table::new(13, STOCK_MAP_ID, GENERATOR_VERSION);
        drifted.entries.insert(
            (1, 1),
            TableEntry {
                key: (1, 1),
                hash: chunk_hash(b"drifted"),
                flags: 0,
            },
        );
        let cache = MpCache::open(13).expect("open");
        assert_eq!(cache.needs_download(&peer), vec![(2, 2)]);
        assert_eq!(cache.needs_download(&drifted), vec![(1, 1)]);
        // Blob vanished underneath the table: still needs download.
        fs::remove_file(root.seed_dir(13).join("blobs").join(blob_file_name(&hash)))
            .expect("remove");
        assert_eq!(cache.needs_download(&peer), vec![(1, 1), (2, 2)]);
        assert_eq!(cache.missing_keys(), vec![(1, 1)]);
    }

    /// Pure helpers: hash plumbing, the empty chunk, corrupted canonical
    /// input (including the AIR-constant debug-assert trap and huge
    /// coordinates), and root-hash sensitivity.
    #[test]
    fn pure_helpers() {
        // hex / unhex round-trip.
        let hash = chunk_hash(b"abc");
        assert_eq!(unhex(&hex(&hash)), Some(hash));
        assert!(unhex("nope").is_none());
        assert!(unhex(&hex(&hash)[..63]).is_none());

        // The empty chunk encodes to a single varint and decodes back.
        let empty = canonical_chunk_bytes(&[]);
        assert!(
            decode_canonical_chunk(&empty)
                .expect("decode empty")
                .is_empty()
        );

        // Far-apart bricks: multi-byte delta varints, negative deltas.
        let far = vec![
            (BrickPos::new(0, 0, 0), Brick::constant(3)),
            (
                BrickPos::new(1_000_000, -2_000_000, 3_000_000),
                Brick::constant(4),
            ),
        ];
        let canonical = canonical_chunk_bytes(&far);
        let decoded = decode_canonical_chunk(&canonical).expect("far decode");
        assert_eq!(canonical_chunk_bytes(&decoded), canonical);

        // Corrupt canonical bytes: truncations and mutations must Err or
        // decode, never panic.
        let bricks = synthetic_chunk(9);
        let canonical = canonical_chunk_bytes(&bricks);
        for len in 0..canonical.len() {
            let _ = decode_canonical_chunk(&canonical[..len]);
        }
        let mut state = 0xcafe_babe_u64;
        let mut data = canonical.clone();
        for _ in 0..2000 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let pos = (state % data.len() as u64) as usize;
            data[pos] ^= 1u8 << (state % 8) as u32;
            let _ = decode_canonical_chunk(&data);
        }

        // A corrupt AIR constant must Err — `Brick::constant` debug-asserts
        // on air, so the decoder rejects it before ever calling it.
        let mut air = Vec::new();
        put_varint(&mut air, 1);
        put_signed(&mut air, 0);
        put_signed(&mut air, 0);
        put_signed(&mut air, 0);
        air.push(TAG_CONSTANT);
        air.extend_from_slice(&0u16.to_le_bytes());
        assert!(matches!(
            decode_canonical_chunk(&air),
            Err(MpCacheError::BadBlob(_))
        ));
        // Unknown tag: Err.
        let mut bad_tag = air.clone();
        bad_tag[4] = 9;
        assert!(matches!(
            decode_canonical_chunk(&bad_tag),
            Err(MpCacheError::BadBlob(_))
        ));

        // Root hash: order- and overlay-sensitive, deterministic.
        let h1 = chunk_hash(b"one");
        let h2 = chunk_hash(b"two");
        let zero = [0u8; 32];
        assert_ne!(
            compute_root(&[h1, h2], &zero),
            compute_root(&[h2, h1], &zero)
        );
        assert_ne!(
            compute_root(&[h1], &zero),
            compute_root(&[h1], &chunk_hash(b"overlay"))
        );
        assert_eq!(compute_root(&[], &zero), compute_root(&[], &zero));

        // put_chunk replaces the entry; the old blob stays on disk as an
        // orphan (content-addressed dedup: same content, same file).
        let _root = TempRoot::new("helpers");
        let mut cache = MpCache::open(21).expect("open");
        let h_a = cache.put_chunk((0, 0), &synthetic_chunk(1)).expect("put a");
        let h_b = cache.put_chunk((0, 0), &synthetic_chunk(2)).expect("put b");
        assert_ne!(h_a, h_b);
        assert_eq!(cache.entry((0, 0)).map(|e| e.hash), Some(h_b));
        let got = cache.get((0, 0)).expect("get").expect("some");
        assert_eq!(
            canonical_chunk_bytes(&got),
            canonical_chunk_bytes(&synthetic_chunk(2))
        );
        // Same content again: identical hash, one blob file, table unchanged.
        let h_b2 = cache
            .put_chunk((0, 0), &synthetic_chunk(2))
            .expect("re-put same");
        assert_eq!(h_b2, h_b);
        assert!(
            cache
                .dir()
                .join("blobs")
                .join(blob_file_name(&h_a))
                .is_file()
        );
    }
}
