//! Checks the shipped `blocks.toml` against the locked design docs.

use std::collections::HashSet;
use std::path::Path;

use voxel_blocks::{BlockFlags, BlockId, BlockTable, Rgba8, AIR};

/// Starter palette as locked on 2026-12-11. IDs and names are append-only:
/// extend this list, never edit or reorder an existing line.
const LOCKED: [(BlockId, &str, Option<&str>); 63] = [
    (0, "air", None),
    (1, "dirt", Some("#6B4423")),
    (2, "grass_top", Some("#3F7D3A")),
    (3, "scrub", Some("#4B631C")),
    (4, "wood_log", Some("#8B5A2B")),
    (5, "leaves", Some("#8DA135")),
    (6, "stone", Some("#7A7A7A")),
    (7, "gravel", Some("#9A9080")),
    (8, "sand", Some("#C2B280")),
    (9, "bedrock", Some("#2A2A32")),
    (10, "barn_plank", Some("#6B4423")),
    (11, "metal_gray", Some("#8C9299")),
    (12, "crop_wheat_young", Some("#A3C96B")),
    (13, "crop_wheat_ripe", Some("#F2D45C")),
    (14, "soil_tilled", Some("#5A3A22")),
    (15, "marker_yellow", Some("#E0C040")),
    (16, "dirt_track", Some("#6B5A45")),
    (17, "house_cream", Some("#F0E6D4")),
    (18, "roof_tile_red", Some("#C43C2C")),
    (19, "tractor_red", Some("#D10000")),
    (20, "crop_gold", Some("#EBB400")),
    (21, "flower_red", Some("#E02020")),
    (22, "flower_blue", Some("#3A6FDB")),
    (23, "pumpkin_orange", Some("#E07020")),
    (24, "vine_green", Some("#4E6B32")),
    (25, "birch_bark", Some("#E8E4DC")),
    (26, "fence_wood", Some("#5A4030")),
    (27, "asphalt", Some("#3A3A40")),
    (28, "concrete_silo", Some("#B0B0B0")),
    (29, "metal_store", Some("#6A7A8A")),
    (30, "soil_ploughed", Some("#3A2416")),
    (31, "soil_harrowed", Some("#6B4A32")),
    (32, "soil_mud", Some("#3D2E22")),
    (33, "crop_carrot_leaf", Some("#3F8A3A")),
    (34, "crop_carrot", Some("#E07020")),
    (35, "crop_potato_leaf", Some("#4B7A32")),
    (36, "crop_potato", Some("#C2A36B")),
    (37, "crop_hay", Some("#6B8F3A")),
    (38, "crop_hay_ripe", Some("#C4B15A")),
    (39, "crop_cane", Some("#5E8A38")),
    (40, "crop_cane_ripe", Some("#D8C878")),
    (41, "crop_sunflower_stem", Some("#4E7A32")),
    (42, "crop_sunflower_head", Some("#E8C43A")),
    (43, "bush_leaf", Some("#3A6B32")),
    (44, "silo_grate", Some("#5A6168")),
    (45, "soil_sown", Some("#6A4C34")),
    (46, "soil_seed_row", Some("#40291A")),
    (47, "soil_fertilized", Some("#2F2318")),
    (48, "fertilizer_granule", Some("#E2DED0")),
    (49, "flower_yellow", Some("#E8C43A")),
    (50, "flower_white", Some("#F4F0E4")),
    (51, "crop_sunflower_center", Some("#5A3418")),
    (52, "field_residue", Some("#C4B15A")),
    (53, "crop_cane_leaf", Some("#86B83C")),
    (54, "crop_cane_joint", Some("#7C5A38")),
    (55, "barn_red", Some("#94302A")),
    (56, "paint_white", Some("#E4DFD4")),
    (57, "roof_slate", Some("#363C48")),
    (58, "roof_zinc", Some("#8E9396")),
    (59, "brick_red", Some("#87473A")),
    (60, "window_glass", Some("#2B3D52")),
    (61, "wood_light", Some("#B48456")),
    (62, "straw_bale", Some("#C9A650")),
];

/// One data row of the palette table in `docs/content/BLOCKS.md`.
#[derive(Debug)]
struct DocRow {
    id: BlockId,
    name: String,
    colour: Option<String>,
    flags: BlockFlags,
    mass_g: u16,
    sell_price: i32,
}

fn read_doc(relative: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .join(relative);
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("read {}: {err}", path.display()))
}

fn section<'a>(doc: &'a str, heading: &str) -> &'a str {
    let start = doc
        .find(heading)
        .unwrap_or_else(|| panic!("heading `{heading}` not found"));
    let body = &doc[start + heading.len()..];
    let end = body.find("\n## ").unwrap_or(body.len());
    &body[..end]
}

fn cells(line: &str) -> Option<Vec<&str>> {
    let inner = line.trim().strip_prefix('|')?.strip_suffix('|')?;
    Some(inner.split('|').map(str::trim).collect())
}

fn doc_flag(letter: &str) -> BlockFlags {
    match letter {
        "S" => BlockFlags::SOLID,
        "C" => BlockFlags::CUTTABLE,
        "G" => BlockFlags::GATHERABLE,
        "P" => BlockFlags::PILEABLE,
        "R" => BlockFlags::REPLACEABLE,
        other => panic!("BLOCKS.md uses flag `{other}` that is not in its legend"),
    }
}

fn blocks_md_rows() -> Vec<DocRow> {
    let doc = read_doc("docs/content/BLOCKS.md");
    section(&doc, "## Palette")
        .lines()
        .filter_map(cells)
        .filter_map(|cells| {
            let id = cells.first()?.parse().ok()?;
            assert_eq!(cells.len(), 7, "block {id}: expected 7 columns");
            let colour = match cells[2] {
                "—" => None,
                cell => Some(cell.trim_matches('`').to_string()),
            };
            let flags = match cells[3] {
                "—" => BlockFlags::NONE,
                cell => cell
                    .split_whitespace()
                    .map(doc_flag)
                    .fold(BlockFlags::NONE, |all, flag| all | flag),
            };
            Some(DocRow {
                id,
                name: cells[1].to_string(),
                colour,
                flags,
                mass_g: cells[4].parse().expect("mass column"),
                sell_price: cells[5].parse().expect("sell column"),
            })
        })
        .collect()
}

#[test]
fn ids_are_unique_and_gapless() {
    let table = BlockTable::builtin();
    let ids: Vec<BlockId> = table.blocks().iter().map(|block| block.id).collect();
    let expected: Vec<BlockId> = (0..LOCKED.len() as BlockId).collect();
    assert_eq!(ids, expected);

    let names: HashSet<&str> = table.blocks().iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names.len(), table.blocks().len());
}

#[test]
fn locked_ids_names_and_colours_are_unchanged() {
    let table = BlockTable::builtin();
    assert_eq!(table.blocks().len(), LOCKED.len());

    for (id, name, colour) in LOCKED {
        let block = table
            .get(id)
            .unwrap_or_else(|| panic!("block {id} missing"));
        assert_eq!(block.name, name, "block {id}");
        assert_eq!(table.by_name(name).map(|b| b.id), Some(id), "{name}");
        match colour {
            Some(hex) => assert_eq!(block.base_color.to_string(), hex, "{name}"),
            None => assert_eq!(block.base_color, Rgba8::TRANSPARENT, "{name}"),
        }
    }
}

#[test]
fn every_blocks_md_row_round_trips_through_the_table() {
    let table = BlockTable::builtin();
    let rows = blocks_md_rows();

    let doc_ids: Vec<BlockId> = rows.iter().map(|row| row.id).collect();
    let table_ids: Vec<BlockId> = table.blocks().iter().map(|block| block.id).collect();
    assert_eq!(
        doc_ids, table_ids,
        "BLOCKS.md and blocks.toml list different IDs"
    );

    for row in rows {
        let block = table.get(row.id).unwrap();
        assert_eq!(block.name, row.name, "block {}", row.id);
        assert_eq!(table.by_name(&row.name), Some(block), "{}", row.name);

        match &row.colour {
            Some(hex) => {
                assert_eq!(Rgba8::from_hex(hex), Some(block.base_color), "{}", row.name);
                assert_eq!(&block.base_color.to_string(), hex, "{}", row.name);
            }
            None => {
                assert_eq!(row.id, AIR, "only air may have no colour");
                assert_eq!(block.base_color, Rgba8::TRANSPARENT);
            }
        }

        assert_eq!(block.flags, row.flags, "{} flags", row.name);
        assert_eq!(block.mass_g, row.mass_g, "{} mass", row.name);
        assert_eq!(block.sell_price, row.sell_price, "{} sell", row.name);
    }
}

#[test]
fn art_direction_hero_colours_are_in_the_table() {
    let doc = read_doc("docs/art/ART_DIRECTION.md");
    let table_colours: HashSet<String> = BlockTable::builtin()
        .blocks()
        .iter()
        .map(|block| block.base_color.to_string())
        .collect();

    let mut checked = 0;
    for cells in section(&doc, "## Palette").lines().filter_map(cells) {
        let [role, hexes, _use] = cells[..] else {
            panic!("palette row has {} columns, expected 3", cells.len());
        };
        let colours: Vec<&str> = hexes
            .split('`')
            .filter(|part| Rgba8::from_hex(part).is_some())
            .collect();

        for hex in colours {
            if role == "Haze" {
                // Fog tint is a lighting constant, not a block (BLOCKS.md).
                assert!(
                    !table_colours.contains(hex),
                    "haze {hex} must not be a block"
                );
            } else {
                assert!(table_colours.contains(hex), "{role} {hex} has no block");
            }
            checked += 1;
        }
    }
    assert_eq!(
        checked, 17,
        "ART_DIRECTION palette changed; update this test"
    );
}
