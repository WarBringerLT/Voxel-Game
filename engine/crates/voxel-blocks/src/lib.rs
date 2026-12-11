//! Block table for Voxel-Game (WP-C01).
//!
//! The table lives in `assets/blocks.toml` so that non-Rust tools can read the
//! same file. This crate embeds that file, validates it and offers lookups by
//! id and by name.
//!
//! Row schema follows `docs/architecture/DATA.md`; the rows mirror
//! `docs/content/BLOCKS.md`.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::OnceLock;

use serde::Deserialize;

/// Stable block identifier used in saves and content tables.
pub type BlockId = u16;

/// Implicit empty block.
pub const AIR: BlockId = 0;

/// Contents of `assets/blocks.toml`, embedded at build time.
pub const BLOCKS_TOML: &str = include_str!("../../../../assets/blocks.toml");

/// Roughness for rows that do not set one. The docs give no per-block values
/// yet; fully rough matches the flat Lambert palette look.
pub const DEFAULT_ROUGHNESS: u8 = 255;

/// Metalness for rows that do not set one.
pub const DEFAULT_METALNESS: u8 = 0;

/// 8-bit sRGB colour with alpha.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgba8 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba8 {
    /// Colour of air: nothing to draw.
    pub const TRANSPARENT: Self = Self {
        r: 0,
        g: 0,
        b: 0,
        a: 0,
    };

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// Parses `#RRGGBB` (alpha 255) or `#RRGGBBAA`.
    pub fn from_hex(s: &str) -> Option<Self> {
        let hex = s.strip_prefix('#')?;
        if !(hex.len() == 6 || hex.len() == 8) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let channel = |i: usize| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok();
        Some(Self {
            r: channel(0)?,
            g: channel(1)?,
            b: channel(2)?,
            a: if hex.len() == 8 { channel(3)? } else { 255 },
        })
    }

    pub const fn to_array(self) -> [u8; 4] {
        [self.r, self.g, self.b, self.a]
    }
}

/// Formats as `#RRGGBB`, or `#RRGGBBAA` when not fully opaque.
impl fmt::Display for Rgba8 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02X}{:02X}{:02X}", self.r, self.g, self.b)?;
        if self.a != 255 {
            write!(f, "{:02X}", self.a)?;
        }
        Ok(())
    }
}

/// Block behaviour flags. `blocks.toml` stores them by name, so the bit
/// positions are an in-memory detail of this crate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct BlockFlags(u8);

impl BlockFlags {
    pub const NONE: Self = Self(0);
    pub const SOLID: Self = Self(1 << 0);
    pub const CUTTABLE: Self = Self(1 << 1);
    pub const GATHERABLE: Self = Self(1 << 2);
    pub const PILEABLE: Self = Self(1 << 3);
    pub const REPLACEABLE: Self = Self(1 << 4);
    /// Reserved by DATA.md for later; no starter block uses it.
    pub const FLUID: Self = Self(1 << 5);

    const NAMED: [(&'static str, Self); 6] = [
        ("SOLID", Self::SOLID),
        ("CUTTABLE", Self::CUTTABLE),
        ("GATHERABLE", Self::GATHERABLE),
        ("PILEABLE", Self::PILEABLE),
        ("REPLACEABLE", Self::REPLACEABLE),
        ("FLUID", Self::FLUID),
    ];

    pub const fn bits(self) -> u8 {
        self.0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// True when every flag in `other` is set in `self`.
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Looks up a single flag by its `blocks.toml` name, such as `"SOLID"`.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::NAMED
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, flag)| *flag)
    }

    /// Names of the set flags, in declaration order.
    pub fn names(self) -> impl Iterator<Item = &'static str> {
        Self::NAMED
            .iter()
            .filter(move |(_, flag)| self.contains(*flag))
            .map(|(name, _)| *name)
    }
}

impl std::ops::BitOr for BlockFlags {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self {
        self.union(rhs)
    }
}

/// One row of the block table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub id: BlockId,
    /// snake_case key, unique in the table.
    pub name: String,
    /// sRGB albedo tint. [`Rgba8::TRANSPARENT`] for air.
    pub base_color: Rgba8,
    pub roughness: u8,
    pub metalness: u8,
    pub flags: BlockFlags,
    /// Mass of one cube in grams.
    pub mass_g: u16,
    /// 0 means not sellable.
    pub sell_price: i32,
}

/// Why a block table was rejected.
#[derive(Debug, Clone, PartialEq)]
pub enum BlockTableError {
    Parse(toml::de::Error),
    /// Row 0 is absent, or is not a colourless, flagless block named `air`.
    InvalidAir(&'static str),
    DuplicateId(BlockId),
    DuplicateName(String),
    InvalidName {
        id: BlockId,
        name: String,
    },
    MissingColor {
        id: BlockId,
    },
    InvalidColor {
        id: BlockId,
        value: String,
    },
    UnknownFlag {
        id: BlockId,
        flag: String,
    },
}

impl fmt::Display for BlockTableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse(err) => write!(f, "block table is not valid TOML: {err}"),
            Self::InvalidAir(why) => write!(f, "block 0 must be air: {why}"),
            Self::DuplicateId(id) => write!(f, "block id {id} appears more than once"),
            Self::DuplicateName(name) => write!(f, "block name `{name}` appears more than once"),
            Self::InvalidName { id, name } => {
                write!(f, "block {id}: name `{name}` is not snake_case")
            }
            Self::MissingColor { id } => write!(f, "block {id}: base_color is required"),
            Self::InvalidColor { id, value } => {
                write!(
                    f,
                    "block {id}: base_color `{value}` is not #RRGGBB or #RRGGBBAA"
                )
            }
            Self::UnknownFlag { id, flag } => write!(f, "block {id}: unknown flag `{flag}`"),
        }
    }
}

impl std::error::Error for BlockTableError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Parse(err) => Some(err),
            _ => None,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTable {
    content_version: u32,
    blocks: Vec<RawBlock>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawBlock {
    id: BlockId,
    name: String,
    base_color: Option<String>,
    roughness: Option<u8>,
    metalness: Option<u8>,
    flags: Vec<String>,
    mass_g: u16,
    sell_price: i32,
}

/// Validated block table, ordered by id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockTable {
    content_version: u32,
    blocks: Vec<Block>,
    index_by_name: HashMap<String, usize>,
}

impl BlockTable {
    /// The table shipped with the game, parsed once from [`BLOCKS_TOML`].
    pub fn builtin() -> &'static BlockTable {
        static TABLE: OnceLock<BlockTable> = OnceLock::new();
        TABLE.get_or_init(|| {
            BlockTable::from_toml_str(BLOCKS_TOML)
                .unwrap_or_else(|err| panic!("embedded blocks.toml is invalid: {err}"))
        })
    }

    /// Parses and validates a table in the `blocks.toml` format.
    pub fn from_toml_str(src: &str) -> Result<Self, BlockTableError> {
        let raw: RawTable = toml::from_str(src).map_err(BlockTableError::Parse)?;

        let mut seen_ids = HashSet::new();
        let mut blocks = Vec::with_capacity(raw.blocks.len());
        for row in raw.blocks {
            if !seen_ids.insert(row.id) {
                return Err(BlockTableError::DuplicateId(row.id));
            }
            blocks.push(validate_row(row)?);
        }
        blocks.sort_by_key(|block| block.id);

        if blocks.first().map(|block| block.id) != Some(AIR) {
            return Err(BlockTableError::InvalidAir("row with id 0 is missing"));
        }

        let mut index_by_name = HashMap::with_capacity(blocks.len());
        for (index, block) in blocks.iter().enumerate() {
            if index_by_name.insert(block.name.clone(), index).is_some() {
                return Err(BlockTableError::DuplicateName(block.name.clone()));
            }
        }

        Ok(Self {
            content_version: raw.content_version,
            blocks,
            index_by_name,
        })
    }

    /// Version of the content table, recorded in save headers.
    pub fn content_version(&self) -> u32 {
        self.content_version
    }

    /// Every block, in ascending id order. Never empty: air is always present.
    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    pub fn get(&self, id: BlockId) -> Option<&Block> {
        self.blocks
            .binary_search_by_key(&id, |block| block.id)
            .ok()
            .map(|index| &self.blocks[index])
    }

    pub fn by_name(&self, name: &str) -> Option<&Block> {
        self.index_by_name
            .get(name)
            .map(|&index| &self.blocks[index])
    }
}

fn validate_row(row: RawBlock) -> Result<Block, BlockTableError> {
    let id = row.id;

    if !is_snake_case(&row.name) {
        return Err(BlockTableError::InvalidName { id, name: row.name });
    }

    let mut flags = BlockFlags::NONE;
    for name in &row.flags {
        let flag = BlockFlags::from_name(name).ok_or_else(|| BlockTableError::UnknownFlag {
            id,
            flag: name.clone(),
        })?;
        flags = flags | flag;
    }

    let base_color = if id == AIR {
        if row.name != "air" {
            return Err(BlockTableError::InvalidAir("name must be `air`"));
        }
        if row.base_color.is_some() {
            return Err(BlockTableError::InvalidAir("must not have a base_color"));
        }
        if !flags.is_empty() {
            return Err(BlockTableError::InvalidAir("must not have flags"));
        }
        Rgba8::TRANSPARENT
    } else {
        let value = row.base_color.ok_or(BlockTableError::MissingColor { id })?;
        Rgba8::from_hex(&value).ok_or(BlockTableError::InvalidColor { id, value })?
    };

    Ok(Block {
        id,
        name: row.name,
        base_color,
        roughness: row.roughness.unwrap_or(DEFAULT_ROUGHNESS),
        metalness: row.metalness.unwrap_or(DEFAULT_METALNESS),
        flags,
        mass_g: row.mass_g,
        sell_price: row.sell_price,
    })
}

fn is_snake_case(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    const AIR_ROW: &str = r#"{ id = 0, name = "air", flags = [], mass_g = 0, sell_price = 0 }"#;

    fn table_with(rows: &[&str]) -> Result<BlockTable, BlockTableError> {
        let src = format!(
            "content_version = 7\nblocks = [\n{AIR_ROW},\n{}\n]\n",
            rows.join(",\n")
        );
        BlockTable::from_toml_str(&src)
    }

    #[test]
    fn parses_a_minimal_table() {
        let table = table_with(&[
            r##"{ id = 300, name = "beet", base_color = "#80104080", flags = ["SOLID", "CUTTABLE"], mass_g = 90, sell_price = -2, roughness = 10, metalness = 20 }"##,
            r##"{ id = 5, name = "leaves", base_color = "#8da135", flags = [], mass_g = 80, sell_price = 1 }"##,
        ])
        .unwrap();

        assert_eq!(table.content_version(), 7);
        let ids: Vec<BlockId> = table.blocks().iter().map(|b| b.id).collect();
        assert_eq!(ids, [0, 5, 300]);

        let beet = table.get(300).unwrap();
        assert_eq!(table.by_name("beet"), Some(beet));
        assert_eq!(
            beet.base_color,
            Rgba8 {
                r: 0x80,
                g: 0x10,
                b: 0x40,
                a: 0x80
            }
        );
        assert_eq!(beet.flags, BlockFlags::SOLID | BlockFlags::CUTTABLE);
        assert_eq!((beet.roughness, beet.metalness), (10, 20));
        assert_eq!((beet.mass_g, beet.sell_price), (90, -2));

        let leaves = table.get(5).unwrap();
        assert_eq!(leaves.base_color, Rgba8::rgb(0x8D, 0xA1, 0x35));
        assert_eq!(
            (leaves.roughness, leaves.metalness),
            (DEFAULT_ROUGHNESS, DEFAULT_METALNESS)
        );

        let air = table.get(AIR).unwrap();
        assert_eq!(air.base_color, Rgba8::TRANSPARENT);
        assert!(air.flags.is_empty());

        assert_eq!(table.get(1), None);
        assert_eq!(table.by_name("missing"), None);
    }

    #[test]
    fn rejects_duplicate_id() {
        let err = table_with(&[
            r##"{ id = 1, name = "dirt", base_color = "#6B4423", flags = [], mass_g = 1, sell_price = 0 }"##,
            r##"{ id = 1, name = "mud", base_color = "#6B4423", flags = [], mass_g = 1, sell_price = 0 }"##,
        ])
        .unwrap_err();
        assert_eq!(err, BlockTableError::DuplicateId(1));
    }

    #[test]
    fn rejects_duplicate_name() {
        let err = table_with(&[
            r##"{ id = 1, name = "dirt", base_color = "#6B4423", flags = [], mass_g = 1, sell_price = 0 }"##,
            r##"{ id = 2, name = "dirt", base_color = "#6B4423", flags = [], mass_g = 1, sell_price = 0 }"##,
        ])
        .unwrap_err();
        assert_eq!(err, BlockTableError::DuplicateName("dirt".into()));
    }

    #[test]
    fn rejects_bad_names() {
        for name in ["", "Dirt", "dirt-track", "1dirt", "dirt track"] {
            let row = format!(
                r##"{{ id = 1, name = "{name}", base_color = "#6B4423", flags = [], mass_g = 1, sell_price = 0 }}"##
            );
            let err = table_with(&[&row]).unwrap_err();
            assert_eq!(
                err,
                BlockTableError::InvalidName {
                    id: 1,
                    name: name.into()
                }
            );
        }
    }

    #[test]
    fn rejects_bad_or_missing_colour() {
        for value in ["6B4423", "#6B442", "#6B44233", "#GGGGGG", "#+B4423", "red"] {
            let row = format!(
                r##"{{ id = 1, name = "dirt", base_color = "{value}", flags = [], mass_g = 1, sell_price = 0 }}"##
            );
            let err = table_with(&[&row]).unwrap_err();
            assert_eq!(
                err,
                BlockTableError::InvalidColor {
                    id: 1,
                    value: value.into()
                }
            );
        }

        let err =
            table_with(&[r#"{ id = 1, name = "dirt", flags = [], mass_g = 1, sell_price = 0 }"#])
                .unwrap_err();
        assert_eq!(err, BlockTableError::MissingColor { id: 1 });
    }

    #[test]
    fn rejects_unknown_flag() {
        let err = table_with(&[
            r##"{ id = 1, name = "dirt", base_color = "#6B4423", flags = ["SOLID", "S"], mass_g = 1, sell_price = 0 }"##,
        ])
        .unwrap_err();
        assert_eq!(
            err,
            BlockTableError::UnknownFlag {
                id: 1,
                flag: "S".into()
            }
        );
    }

    #[test]
    fn rejects_missing_or_malformed_air() {
        let dirt = r##"{ id = 1, name = "dirt", base_color = "#6B4423", flags = [], mass_g = 1, sell_price = 0 }"##;
        let table = |air: &str| {
            BlockTable::from_toml_str(&format!("content_version = 1\nblocks = [{air}{dirt}]"))
        };

        assert!(matches!(table(""), Err(BlockTableError::InvalidAir(_))));
        assert!(matches!(
            BlockTable::from_toml_str("content_version = 1\nblocks = []"),
            Err(BlockTableError::InvalidAir(_))
        ));
        for air in [
            r#"{ id = 0, name = "void", flags = [], mass_g = 0, sell_price = 0 },"#,
            r##"{ id = 0, name = "air", base_color = "#000000", flags = [], mass_g = 0, sell_price = 0 },"##,
            r#"{ id = 0, name = "air", flags = ["SOLID"], mass_g = 0, sell_price = 0 },"#,
        ] {
            assert!(
                matches!(table(air), Err(BlockTableError::InvalidAir(_))),
                "{air}"
            );
        }
    }

    #[test]
    fn rejects_schema_violations() {
        for src in [
            "blocks = []",
            "content_version = 1",
            "content_version = 1\nblocks = [\n{ id = 0, name = \"air\", flags = [], mass_g = 0, sell_price = 0, colour = \"#000000\" }]",
            "content_version = 1\nblocks = [\n{ id = 0, name = \"air\", flags = [], mass_g = 70000, sell_price = 0 }]",
            "content_version = 1\nblocks = [\n{ id = 65536, name = \"air\", flags = [], mass_g = 0, sell_price = 0 }]",
            "content_version = 1\nblocks = [\n{ id = 0, name = \"air\", flags = [], sell_price = 0 }]",
            "not toml at all",
        ] {
            assert!(
                matches!(
                    BlockTable::from_toml_str(src),
                    Err(BlockTableError::Parse(_))
                ),
                "{src}"
            );
        }
    }

    #[test]
    fn colour_hex_round_trips() {
        for hex in ["#000000", "#6B4423", "#FFFFFF", "#12345678", "#D1000000"] {
            assert_eq!(Rgba8::from_hex(hex).unwrap().to_string(), hex);
        }
        assert_eq!(Rgba8::from_hex("#abcdefff").unwrap().to_string(), "#ABCDEF");
        assert_eq!(Rgba8::rgb(1, 2, 3).to_array(), [1, 2, 3, 255]);
    }

    #[test]
    fn flag_names_round_trip() {
        let mut all = BlockFlags::NONE;
        let mut bits_seen = 0u8;
        for (name, flag) in BlockFlags::NAMED {
            assert_eq!(BlockFlags::from_name(name), Some(flag));
            assert_eq!(flag.names().collect::<Vec<_>>(), [name]);
            assert_eq!(flag.bits().count_ones(), 1);
            assert_eq!(bits_seen & flag.bits(), 0, "{name} shares a bit");
            bits_seen |= flag.bits();
            all = all | flag;
        }
        assert_eq!(all.names().count(), BlockFlags::NAMED.len());
        assert!(all.contains(BlockFlags::SOLID | BlockFlags::FLUID));
        assert!(!BlockFlags::SOLID.contains(BlockFlags::SOLID | BlockFlags::FLUID));
        assert_eq!(BlockFlags::from_name("solid"), None);
        assert_eq!(BlockFlags::NONE.names().count(), 0);
    }
}
