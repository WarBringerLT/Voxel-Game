//! Which block ids block movement.

use voxel_blocks::{AIR, BlockFlags, BlockId, BlockTable};

const WORDS: usize = (BlockId::MAX as usize + 1) / 64;

/// One bit per block id: does the block block movement?
///
/// Air is never solid. The table is 8 KB and is consulted by every solid
/// query of a [`BrickMap`](crate::BrickMap).
#[derive(Clone)]
pub struct SolidTable {
    bits: Box<[u64; WORDS]>,
    all_non_air: bool,
}

impl SolidTable {
    /// Every block except air is solid.
    pub fn all_non_air() -> Self {
        let mut bits = Self::zeroed();
        bits.fill(u64::MAX);
        bits[0] &= !1;
        Self {
            bits,
            all_non_air: true,
        }
    }

    /// `is_solid(id)` decides each id from 1 to 65535. Air stays non-solid.
    pub fn from_fn(mut is_solid: impl FnMut(BlockId) -> bool) -> Self {
        let mut bits = Self::zeroed();
        for id in 1..=BlockId::MAX {
            if is_solid(id) {
                bits[id as usize >> 6] |= 1 << (id & 63);
            }
        }
        let mut table = Self {
            bits,
            all_non_air: false,
        };
        table.refresh();
        table
    }

    /// A block listed in `table` is solid when it has the `SOLID` flag. An id
    /// the table does not list is solid, following the "mystery solid" rule
    /// for unknown ids in `docs/architecture/DATA.md`.
    pub fn from_block_table(table: &BlockTable) -> Self {
        Self::from_fn(|id| {
            table
                .get(id)
                .is_none_or(|block| block.flags.contains(BlockFlags::SOLID))
        })
    }

    #[inline]
    pub fn is_solid(&self, id: BlockId) -> bool {
        self.bits[id as usize >> 6] >> (id & 63) & 1 == 1
    }

    /// Changes one id. Air cannot be made solid; the call is ignored for it.
    pub fn set_solid(&mut self, id: BlockId, solid: bool) {
        if id == AIR {
            return;
        }
        let bit = 1u64 << (id & 63);
        if solid {
            self.bits[id as usize >> 6] |= bit;
        } else {
            self.bits[id as usize >> 6] &= !bit;
        }
        self.refresh();
    }

    /// True when every id except air is solid, which lets queries use brick
    /// occupancy directly.
    #[inline]
    pub fn all_non_air_solid(&self) -> bool {
        self.all_non_air
    }

    fn refresh(&mut self) {
        self.all_non_air =
            self.bits[0] == !1 && self.bits[1..].iter().all(|&word| word == u64::MAX);
    }

    fn zeroed() -> Box<[u64; WORDS]> {
        vec![0u64; WORDS]
            .into_boxed_slice()
            .try_into()
            .expect("length is WORDS")
    }
}

impl std::fmt::Debug for SolidTable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let solid: u32 = self.bits.iter().map(|word| word.count_ones()).sum();
        f.debug_struct("SolidTable")
            .field("solid_ids", &solid)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_non_air_table() {
        let table = SolidTable::all_non_air();
        assert!(!table.is_solid(AIR));
        assert!(table.is_solid(1));
        assert!(table.is_solid(63));
        assert!(table.is_solid(64));
        assert!(table.is_solid(BlockId::MAX));
        assert!(table.all_non_air_solid());
    }

    #[test]
    fn from_fn_never_makes_air_solid() {
        let table = SolidTable::from_fn(|_| true);
        assert!(!table.is_solid(AIR));
        assert!(table.all_non_air_solid());

        let odd = SolidTable::from_fn(|id| id % 2 == 1);
        assert!(odd.is_solid(1) && !odd.is_solid(2) && odd.is_solid(65535));
        assert!(!odd.all_non_air_solid());
    }

    #[test]
    fn set_solid_updates_the_fast_path_flag() {
        let mut table = SolidTable::all_non_air();
        table.set_solid(20, false);
        assert!(!table.is_solid(20));
        assert!(!table.all_non_air_solid());
        table.set_solid(20, true);
        assert!(table.all_non_air_solid());
        table.set_solid(AIR, true);
        assert!(!table.is_solid(AIR));
    }

    #[test]
    fn block_table_flags_decide_and_unknown_ids_are_solid() {
        let src = r##"
content_version = 1
blocks = [
  { id = 0, name = "air", flags = [], mass_g = 0, sell_price = 0 },
  { id = 1, name = "dirt", base_color = "#6B4423", flags = ["SOLID"], mass_g = 1, sell_price = 0 },
  { id = 2, name = "mist", base_color = "#FFFFFF", flags = ["CUTTABLE"], mass_g = 1, sell_price = 0 },
]
"##;
        let blocks = BlockTable::from_toml_str(src).unwrap();
        let table = SolidTable::from_block_table(&blocks);
        assert!(!table.is_solid(0));
        assert!(table.is_solid(1));
        assert!(!table.is_solid(2));
        assert!(table.is_solid(3));
        assert!(table.is_solid(40000));
        assert!(!table.all_non_air_solid());
    }

    #[test]
    fn builtin_blocks_follow_the_solid_flag() {
        let blocks = BlockTable::builtin();
        let table = SolidTable::from_block_table(blocks);
        let mut saw_residue = false;
        let mut saw_leaves = false;
        for block in blocks.blocks() {
            // Air, non-solid flora (field_residue) and leaf blocks stay
            // walk-through. Every other builtin block still carries SOLID.
            let expect_solid = block.id != AIR && block.flags.contains(BlockFlags::SOLID);
            assert_eq!(table.is_solid(block.id), expect_solid, "{}", block.name);
            if block.name == "field_residue" {
                saw_residue = true;
                assert!(
                    !block.flags.contains(BlockFlags::SOLID),
                    "field_residue stays non-solid"
                );
                assert!(!table.is_solid(block.id), "field_residue stays non-solid");
            } else if block.name.ends_with("_leaf") || block.name == "leaves" {
                saw_leaves = true;
                assert!(
                    !block.flags.contains(BlockFlags::SOLID),
                    "{} is a leaf block and must stay non-solid",
                    block.name
                );
                assert!(!table.is_solid(block.id), "{} stays non-solid", block.name);
            } else if block.id != AIR {
                assert!(
                    block.flags.contains(BlockFlags::SOLID),
                    "{} is not residue or leaves and must stay solid",
                    block.name
                );
            }
        }
        assert!(saw_residue, "builtin table includes field_residue");
        assert!(saw_leaves, "builtin table includes leaf blocks");
        assert!(!table.all_non_air_solid());
    }
}
