//! Crop residue: one byte per field column, saved, deterministic look.
//!
//! Packing: kind in bits 0–3 (0 none, 1 grass, 2 hay, 3 straw, 4–15 reserved),
//! amount in bits 4–5 (0–3), bits 6–7 spare. Kind records what was cut and is
//! independent of the column crop. Sowing does not clear residue
//! (`sowing_clears_residue`).

use crate::calendar::CropState;
use crate::crop::CropKind;
use crate::map::{Cover, FieldMap, hash01, tile_key};
use crate::work::AttachmentKind;

/// Visual seed mixed into the per-column hash. Same field, same look.
pub const RESIDUE_SEED: u32 = 0x51ED_5EED;

/// Block id of the residue slab cube (`assets/blocks.toml`). Not solid:
/// the player walks on the ground under it. The marcher draws it as a
/// slab of height `amount / 16` inside that one cube.
pub const RESIDUE_BLOCK: u16 = 52;

/// Collector removes this many amount steps (config).
pub const COLLECTOR_REDUCE: u8 = 2;

/// Sowing and growing leave residue in place.
pub const SOWING_CLEARS_RESIDUE: bool = false;

/// What a field tool does to the residue byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResidueEffect {
    /// Leave the byte unchanged.
    Ignore,
    /// Set the byte to 0.
    Clear,
    /// Subtract this many amount steps. Kind stays. Amount 0 clears the byte.
    Reduce(u8),
}

/// Per-tool residue rule. Rain is not a field tool and ignores residue.
pub fn residue_effect(kind: AttachmentKind) -> ResidueEffect {
    match kind {
        AttachmentKind::Plough | AttachmentKind::Harrow | AttachmentKind::Cultivator => {
            ResidueEffect::Clear
        }
        AttachmentKind::Collector => ResidueEffect::Reduce(COLLECTOR_REDUCE),
        AttachmentKind::None
        | AttachmentKind::Seeder
        | AttachmentKind::Fertilizer
        | AttachmentKind::Mower => ResidueEffect::Ignore,
    }
}

/// Residue kind stored in the low nibble.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ResidueKind {
    None = 0,
    Grass = 1,
    Hay = 2,
    Straw = 3,
}

impl ResidueKind {
    pub const fn from_u8(v: u8) -> Self {
        match v & 0x0F {
            1 => Self::Grass,
            2 => Self::Hay,
            3 => Self::Straw,
            _ => Self::None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Grass => "grass",
            Self::Hay => "hay",
            Self::Straw => "straw",
        }
    }
}

/// Kind of residue a cut of `crop` leaves. Hay grass is grass clippings.
pub const fn residue_kind_for(crop: CropKind) -> ResidueKind {
    match crop {
        CropKind::Hay => ResidueKind::Grass,
        CropKind::Wheat | CropKind::Sugarcane | CropKind::Sunflower => ResidueKind::Straw,
        CropKind::Carrot | CropKind::Potato | CropKind::Other => ResidueKind::Hay,
    }
}

/// Amount from the growth stage at the cut: immature 1, mature 2, ripe 3.
/// No calendar (stock look, tests) counts as fully grown.
pub fn residue_amount_for(state: Option<&CropState>) -> u8 {
    let Some(state) = state else {
        return 3;
    };
    match state.visual_stage() {
        0..=2 => 1,
        3 => 2,
        _ => 3,
    }
}

/// Pack kind and amount. Amount is clamped to 0–3. Amount 0 stores 0.
pub const fn pack_residue(kind: ResidueKind, amount: u8) -> u8 {
    let amount = if amount > 3 { 3 } else { amount };
    if amount == 0 || matches!(kind, ResidueKind::None) {
        0
    } else {
        (kind as u8) | (amount << 4)
    }
}

pub const fn residue_kind(byte: u8) -> ResidueKind {
    ResidueKind::from_u8(byte)
}

pub const fn residue_amount(byte: u8) -> u8 {
    (byte >> 4) & 3
}

/// Slab height in cubes: amount 1–3 → 1/16, 2/16, 3/16, plus a small
/// deterministic jitter that stays inside the surface cube.
pub fn slab_height(byte: u8, x: i32, z: i32) -> f32 {
    let amount = residue_amount(byte);
    if amount == 0 {
        return 0.0;
    }
    let base = f32::from(amount) / 16.0;
    let jitter = (hash01(x, z, RESIDUE_SEED) - 0.5) * (0.5 / 16.0);
    (base + jitter).clamp(1.0 / 32.0, 3.5 / 16.0)
}

/// Linear-ish sRGB albedo for a residue kind, jittered per column.
pub fn residue_color(byte: u8, x: i32, z: i32) -> [f32; 3] {
    let base = match residue_kind(byte) {
        ResidueKind::Grass => [0.42, 0.58, 0.22],
        ResidueKind::Hay => [0.72, 0.64, 0.28],
        ResidueKind::Straw => [0.78, 0.66, 0.32],
        ResidueKind::None => [0.5, 0.5, 0.5],
    };
    let j = (hash01(x, z, RESIDUE_SEED ^ 0x9E37) - 0.5) * 0.12;
    [
        (base[0] + j).clamp(0.0, 1.0),
        (base[1] + j * 0.6).clamp(0.0, 1.0),
        (base[2] + j * 0.3).clamp(0.0, 1.0),
    ]
}

impl FieldMap {
    /// Residue byte of a registered column. Unregistered columns are 0.
    pub fn residue(&self, x: i32, z: i32) -> u8 {
        let (key, i) = tile_key(x, z);
        self.tiles.get(&key).map(|t| t.residue[i]).unwrap_or(0)
    }

    /// Shared harvest writer. Adds `amount` onto any existing residue and
    /// clamps the total to 3. `kind` replaces the stored kind (what was cut).
    /// Returns true when the byte changed.
    pub fn deposit_residue(&mut self, x: i32, z: i32, kind: ResidueKind, amount: u8) -> bool {
        if amount == 0 || matches!(kind, ResidueKind::None) {
            return false;
        }
        let (key, i) = tile_key(x, z);
        let Some(tile) = self.tiles.get_mut(&key) else {
            return false;
        };
        if tile.meta[i] == 0 {
            return false;
        }
        let prev = tile.residue[i];
        let next_amount = residue_amount(prev).saturating_add(amount).min(3);
        let next = pack_residue(kind, next_amount);
        if next == prev {
            return false;
        }
        tile.residue[i] = next;
        tile.touched = true;
        self.bump_residue_generation();
        self.sync_residue_tile(key);
        self.note_residue_edit(x, z);
        true
    }

    /// Sets the residue byte. Used by the F8 paint / clear tools.
    pub fn set_residue(&mut self, x: i32, z: i32, byte: u8) -> bool {
        let (key, i) = tile_key(x, z);
        let Some(tile) = self.tiles.get_mut(&key) else {
            return false;
        };
        if tile.meta[i] == 0 || tile.residue[i] == byte {
            return false;
        }
        tile.residue[i] = byte;
        tile.touched = true;
        self.bump_residue_generation();
        self.sync_residue_tile(key);
        self.note_residue_edit(x, z);
        true
    }

    /// Clears residue on one column.
    pub fn clear_residue(&mut self, x: i32, z: i32) -> bool {
        self.set_residue(x, z, 0)
    }

    /// Applies the tool's residue rule. Returns true when the byte changed.
    pub fn apply_residue_effect(&mut self, x: i32, z: i32, kind: AttachmentKind) -> bool {
        match residue_effect(kind) {
            ResidueEffect::Ignore => false,
            ResidueEffect::Clear => self.clear_residue(x, z),
            ResidueEffect::Reduce(n) => {
                let byte = self.residue(x, z);
                let amount = residue_amount(byte);
                if amount == 0 {
                    return false;
                }
                let left = amount.saturating_sub(n);
                let next = if left == 0 {
                    0
                } else {
                    pack_residue(residue_kind(byte), left)
                };
                self.set_residue(x, z, next)
            }
        }
    }

    /// Paint or clear residue in a cube radius around `(cx, cz)`.
    /// `byte` 0 clears. Returns columns changed.
    pub fn paint_residue_radius(&mut self, cx: i32, cz: i32, radius: i32, byte: u8) -> usize {
        let r = radius.max(0);
        let r2 = r * r;
        let mut n = 0;
        for z in (cz - r)..=(cz + r) {
            for x in (cx - r)..=(cx + r) {
                let dx = x - cx;
                let dz = z - cz;
                if dx * dx + dz * dz > r2 {
                    continue;
                }
                if self.set_residue(x, z, byte) {
                    n += 1;
                }
            }
        }
        n
    }

    /// Columns whose residue byte is non-zero.
    pub fn count_residue(&self) -> usize {
        self.tiles
            .values()
            .map(|t| t.residue.iter().filter(|&&b| b != 0).count())
            .sum()
    }

    /// Residue-only restamps waiting (columns).
    pub fn residue_pending(&self) -> usize {
        self.residue_dirty.len()
    }

    /// Milliseconds spent in the last residue restamp pass.
    pub fn last_residue_restamp_ms(&self) -> f32 {
        self.last_residue_ms
    }

    /// Show or hide residue slabs. Hiding queues a restamp of residue columns
    /// so the cubes come off; showing queues them back. Data is unchanged.
    pub fn set_residue_visible(&mut self, on: bool) {
        if self.residue_visible == on {
            return;
        }
        self.residue_visible = on;
        let cols: Vec<(i32, i32)> = self
            .iter_cells()
            .filter(|((x, z), _)| self.residue(*x, *z) != 0)
            .map(|(k, _)| k)
            .collect();
        for (x, z) in cols {
            self.note_residue_edit(x, z);
        }
    }

    pub fn residue_visible(&self) -> bool {
        self.residue_visible
    }

    /// Columns converted since the last [`Self::take_work_events`].
    pub fn take_work_events(&mut self) -> Vec<WorkEvent> {
        std::mem::take(&mut self.work_events)
    }

    pub(crate) fn push_work_event(
        &mut self,
        x: i32,
        z: i32,
        kind: AttachmentKind,
        had_residue: bool,
    ) {
        self.work_events.push(WorkEvent {
            x,
            z,
            kind,
            had_residue,
        });
    }

    fn note_residue_edit(&mut self, x: i32, z: i32) {
        // Growing columns keep stock voxels; the byte is data only until cut.
        if self.cover(x, z) == Some(Cover::Growing) {
            return;
        }
        // Duplicates are fine: a restamp is idempotent, and a linear scan of
        // a full-field harvest would be quadratic.
        self.residue_dirty.push_back((x, z));
    }
}

/// One column whose cover changed this tick. Particles spawn from these.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkEvent {
    pub x: i32,
    pub z: i32,
    pub kind: AttachmentKind,
    /// Residue was present before the tool ran (straw bits on harrow spray).
    pub had_residue: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::Cover;

    fn hay_field() -> FieldMap {
        let mut f = FieldMap::from_builtin();
        f.register_column(0, 0, CropKind::Hay, Cover::Growing);
        f.register_column(1, 0, CropKind::Wheat, Cover::Growing);
        f
    }

    #[test]
    fn pack_round_trip_and_clamp() {
        let b = pack_residue(ResidueKind::Grass, 3);
        assert_eq!(residue_kind(b), ResidueKind::Grass);
        assert_eq!(residue_amount(b), 3);
        assert_eq!(
            pack_residue(ResidueKind::Straw, 9),
            pack_residue(ResidueKind::Straw, 3)
        );
        assert_eq!(pack_residue(ResidueKind::None, 2), 0);
    }

    #[test]
    fn mow_deposits_grass_and_collector_leaves_scraps() {
        let mut f = hay_field();
        assert!(f.apply_tool(0, 0, AttachmentKind::Mower, 0.0));
        let byte = f.residue(0, 0);
        assert_eq!(residue_kind(byte), ResidueKind::Grass);
        assert_eq!(residue_amount(byte), 3);
        assert!(f.apply_tool(0, 0, AttachmentKind::Collector, 0.0));
        assert_eq!(residue_amount(f.residue(0, 0)), 1);
        assert_eq!(f.cover(0, 0), Some(Cover::Collected));
    }

    #[test]
    fn plough_harrow_and_cultivator_clear_residue() {
        let mut f = hay_field();
        f.apply_tool(0, 0, AttachmentKind::Mower, 0.0);
        assert_ne!(f.residue(0, 0), 0);
        assert!(f.apply_tool(0, 0, AttachmentKind::Plough, 0.0));
        assert_eq!(f.residue(0, 0), 0);

        f.set_residue(0, 0, pack_residue(ResidueKind::Straw, 2));
        // Harrow only works ploughed / mud.
        assert!(f.apply_tool(0, 0, AttachmentKind::Harrow, 0.0));
        assert_eq!(f.residue(0, 0), 0);

        f.apply_tool(1, 0, AttachmentKind::Mower, 0.0);
        // Wheat is not mown. Paint residue, then cultivator on harvested.
        f.set_cover(1, 0, Cover::Harvested);
        f.deposit_residue(1, 0, ResidueKind::Straw, 2);
        assert!(f.apply_tool(1, 0, AttachmentKind::Cultivator, 0.0));
        assert_eq!(f.residue(1, 0), 0);
    }

    #[test]
    fn seeder_and_sowing_leave_residue() {
        let mut f = hay_field();
        f.apply_tool(0, 0, AttachmentKind::Mower, 0.0);
        f.apply_tool(0, 0, AttachmentKind::Plough, 0.0);
        f.set_residue(0, 0, pack_residue(ResidueKind::Grass, 2));
        assert!(f.apply_tool(0, 0, AttachmentKind::Seeder, 0.0));
        assert_eq!(residue_amount(f.residue(0, 0)), 2);
        assert_eq!(
            residue_effect(AttachmentKind::Seeder),
            ResidueEffect::Ignore
        );
        assert_eq!(
            residue_effect(AttachmentKind::Fertilizer),
            ResidueEffect::Ignore
        );
    }

    #[test]
    fn deposit_clamps_at_three_and_replaces_kind() {
        let mut f = hay_field();
        f.set_cover(0, 0, Cover::Harvested);
        assert!(f.deposit_residue(0, 0, ResidueKind::Grass, 2));
        assert!(f.deposit_residue(0, 0, ResidueKind::Straw, 2));
        assert_eq!(residue_kind(f.residue(0, 0)), ResidueKind::Straw);
        assert_eq!(residue_amount(f.residue(0, 0)), 3);
    }

    #[test]
    fn residue_tile_cache_patches_the_edited_tile() {
        let mut f = hay_field();
        let empty = f.residue_tiles();
        assert!(empty.is_empty());
        assert!(f.apply_tool(0, 0, AttachmentKind::Mower, 0.0));
        let tiles = f.residue_tiles();
        assert_eq!(tiles.len(), 1);
        assert_eq!(residue_kind(tiles[0].1[0]), ResidueKind::Grass);
        assert_eq!(residue_amount(tiles[0].1[0]), 3);
        let again = f.residue_tiles();
        assert!(std::sync::Arc::ptr_eq(&tiles, &again));
        assert!(f.clear_residue(0, 0));
        assert!(f.residue_tiles().is_empty());
        assert_eq!(f.residue_generation(), 2);
    }

    #[test]
    fn slab_height_stays_inside_the_surface_cube() {
        for amount in 1..=3 {
            let h = slab_height(pack_residue(ResidueKind::Hay, amount), 4, -7);
            assert!(h > 0.0 && h < 1.0, "{h}");
            assert!((h - f32::from(amount) / 16.0).abs() < 0.5 / 16.0 + 1e-5);
        }
        assert_eq!(slab_height(0, 0, 0), 0.0);
    }
}
