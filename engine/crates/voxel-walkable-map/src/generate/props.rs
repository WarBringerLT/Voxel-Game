//! Seeded frontier structure placement, terrain pads, and structure baking.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, OnceLock},
};

use voxel_bricks::{BrickMap, VoxelPos};
use voxel_props::stamp::{stamp_rotated_with, stamped_bounds_rotated};

use super::frontier::{FrontierLayout, mix};
use super::*;
use crate::world::{Poi, PoiKind, WORLD_BOUNDS_MAX, WORLD_BOUNDS_MIN};

const GRID: i32 = 1024;
fn density_falloff(x: i32, z: i32) -> f32 {
    let dx = (x.abs() - MAP_SIZE_X / 2).max(0) as f32;
    let dz = (z.abs() - MAP_SIZE_Z / 2).max(0) as f32;
    0.15 + 0.85 * (1.0 - smoothstep(0.0, 90_000.0, dx.hypot(dz)))
}

fn claim_cluster(clusters: &mut Vec<(i32, i32, i32)>, x: i32, z: i32, radius: i32) -> bool {
    if clusters
        .iter()
        .any(|&(cx, cz, cr)| ((x - cx) as f32).hypot((z - cz) as f32) < (radius + cr) as f32)
    {
        return false;
    }
    clusters.push((x, z, radius));
    true
}
static PROP_MODELS: OnceLock<Mutex<HashMap<&'static str, Arc<voxel_model::VoxelModel>>>> =
    OnceLock::new();

fn model(name: &'static str) -> Arc<voxel_model::VoxelModel> {
    let cache = PROP_MODELS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut models = cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    Arc::clone(
        models
            .entry(name)
            .or_insert_with(|| Arc::new(voxel_props::build(name))),
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PropSite {
    pub name: &'static str,
    pub x: i32,
    pub z: i32,
    pub y: i32,
    pub rot: u8,
    pub pad: i32,
    pub pad_r: i32,
}

#[derive(Debug, Clone, Default)]
pub(super) struct PropField {
    sites: Vec<PropSite>,
    cells: HashMap<(i32, i32), Vec<usize>>,
}

impl PropField {
    fn push(&mut self, site: PropSite) {
        let i = self.sites.len();
        for gz in (site.z - site.pad_r).div_euclid(GRID)..=(site.z + site.pad_r).div_euclid(GRID) {
            for gx in
                (site.x - site.pad_r).div_euclid(GRID)..=(site.x + site.pad_r).div_euclid(GRID)
            {
                self.cells.entry((gx, gz)).or_default().push(i);
            }
        }
        self.sites.push(site);
    }

    fn candidates(&self, x: i32, z: i32) -> impl Iterator<Item = &PropSite> {
        let (gx, gz) = (x.div_euclid(GRID), z.div_euclid(GRID));
        (-1..=1).flat_map(move |dz| {
            (-1..=1).flat_map(move |dx| {
                self.cells
                    .get(&(gx + dx, gz + dz))
                    .into_iter()
                    .flatten()
                    .map(|&i| &self.sites[i])
            })
        })
    }

    fn chunk_sites(&self, rects: &[[i32; 4]]) -> Vec<&PropSite> {
        const CONTENT_REACH: i32 = 700;
        let mut indices = HashSet::new();
        for &[x0, z0, x1, z1] in rects {
            for gz in (z0 - CONTENT_REACH).div_euclid(GRID)..=(z1 + CONTENT_REACH).div_euclid(GRID)
            {
                for gx in
                    (x0 - CONTENT_REACH).div_euclid(GRID)..=(x1 + CONTENT_REACH).div_euclid(GRID)
                {
                    if let Some(bucket) = self.cells.get(&(gx, gz)) {
                        indices.extend(bucket.iter().copied());
                    }
                }
            }
        }
        let mut indices: Vec<_> = indices.into_iter().collect();
        indices.sort_unstable();
        indices.into_iter().map(|i| &self.sites[i]).collect()
    }

    pub(super) fn near(&self, x: i32, z: i32, distance: i32) -> bool {
        self.candidates(x, z)
            .any(|s| ((x - s.x) as f32).hypot((z - s.z) as f32) <= (s.pad_r + distance) as f32)
    }

    pub(super) fn terrain(&self, x: i32, z: i32, mut y: f32) -> f32 {
        for s in self.candidates(x, z) {
            let d = ((x - s.x) as f32).hypot((z - s.z) as f32);
            if d < s.pad as f32 {
                let blend = smoothstep(0.0, s.pad as f32, d);
                y = s.y as f32 * (1.0 - blend) + y * blend;
            }
        }
        y
    }
}

pub(super) fn place_props(layout: &FrontierLayout) -> PropField {
    let mut result = PropField::default();
    let mut occupied = HashSet::<(i32, i32)>::new();
    let mut clusters = Vec::new();
    let seed = layout.seed;

    let mut add = |name: &'static str, x: i32, z: i32, rot: u8, pad: i32, pad_r: i32| {
        // Frontier chunk rectangles exclude the farm: keep every influence pad
        // well clear so a frontier worker can never overwrite farm buildings.
        const FARM_CLEARANCE: i32 = 2500;
        if x.abs() < MAP_SIZE_X / 2 + FARM_CLEARANCE && z.abs() < MAP_SIZE_Z / 2 + FARM_CLEARANCE {
            return;
        }
        const CONTENT_REACH: i32 = 700;
        if x < WORLD_BOUNDS_MIN[0] + CONTENT_REACH
            || z < WORLD_BOUNDS_MIN[2] + CONTENT_REACH
            || x > WORLD_BOUNDS_MAX[0] - CONTENT_REACH
            || z > WORLD_BOUNDS_MAX[2] - CONTENT_REACH
        {
            return;
        }
        if !crate::world::in_world(x, z) || !occupied.insert((x, z)) {
            return;
        }
        let roads = layout.roads_raw(x, z, false);
        if roads.asphalt < 250.0 {
            return;
        }
        let y = layout.terrain_base(x, z, &roads).round() as i32;
        result.push(PropSite {
            name,
            x,
            z,
            y,
            rot: rot & 3,
            pad,
            pad_r,
        });
    };

    // Farmsteads on field margins, with their yard details kept nearby.
    for field in &layout.fields {
        let [x0, z0, x1, z1] = field.rect;
        let chance = mix(seed, field.key as i32, x0, 0xFA12);
        let density = density_falloff((x0 + x1) / 2, (z0 + z1) / 2);
        let (x, z) = (x0 - 125, (z0 + z1) / 2);
        if chance < 0.12 * density
            && layout.roads_raw(x, z, false).track < 850.0
            && claim_cluster(&mut clusters, x, z, 1200)
        {
            let rot = (mix(seed, field.key as i32, z0, 0xFA13) * 4.0) as u8;
            add("barn", x - 850, z, rot, 320, 480);
            add("field_shed", x, z, rot, 190, 260);
            add("silo", x - 450, z, rot, 160, 220);
            add("windmill_small", x + 500, z + 500, rot, 220, 360);
            add("haystack", x + 260, z + 280, 0, 65, 100);
            add("cart", x + 270, z - 250, rot, 50, 85);
        }

        // Hamlet sites come from actual field margins, not nominal grid-cell
        // centres, so they reliably sit in settled land near dirt tracks.
        if mix(seed, field.key as i32, z0, 0xA11A) < 0.012 * density {
            let (x, z) = (x0 - 170, (z0 + z1) / 2);
            if layout.roads_raw(x, z, false).track < 900.0
                && claim_cluster(&mut clusters, x, z, 1500)
            {
                let rot = (mix(seed, field.key as i32, z1, 0xA11B) * 4.0) as u8;
                for (dx, dz, name) in [
                    (0, 0, "house_cottage"),
                    (450, 20, "house_long"),
                    (40, 470, "house_cottage"),
                    (470, 480, "brewery"),
                    (-250, 190, "well"),
                    (900, 210, "market_stall"),
                    (300, 850, "lamp_post"),
                ] {
                    add(name, x + dx, z + dz, rot, 250, 330);
                }
            }
        }

        // Field detail, away from small plots and always seed-stable.
        if x1 - x0 > 500 && z1 - z0 > 500 && mix(seed, field.key as i32, z0, 0x5CA2) < 0.16 {
            add("scarecrow", (x0 + x1) / 2, (z0 + z1) / 2, 0, 45, 65);
        }
    }

    // Sparse decorations and landmarks on a deterministic 4.2k-cube grid.
    let max_ix = WORLD_BOUNDS_MAX[0].div_euclid(4200) + 1;
    let max_iz = WORLD_BOUNDS_MAX[2].div_euclid(4200) + 1;
    for iz in -max_iz..=max_iz {
        for ix in -max_ix..=max_ix {
            let x = ix * 4200 + 2100;
            let z = iz * 4200 + 2100;
            let roll = mix(seed, ix, iz, 0xA11A);
            let woodland_edge = matches!(layout.surface(x, z), Surface::Wood)
                && [(0, -300), (0, 300), (-300, 0), (300, 0)]
                    .into_iter()
                    .any(|(dx, dz)| !matches!(layout.surface(x + dx, z + dz), Surface::Wood));
            if woodland_edge && roll < 0.08 {
                add("log_pile", x, z, 0, 60, 90);
            }
            if roll < 0.025 && super::swell(x, z) > 15.0 {
                let h = super::swell(x, z);
                if h >= super::swell(x - 500, z)
                    && h >= super::swell(x + 500, z)
                    && h >= super::swell(x, z - 500)
                    && h >= super::swell(x, z + 500)
                {
                    add(
                        "windmill_big",
                        x,
                        z,
                        (mix(seed, ix, iz, 0x71D1) * 4.0) as u8,
                        240,
                        360,
                    );
                }
            }
            let cross_x = layout.line_pos(0, ix);
            let cross_z = layout.line_pos(1, iz);
            if layout.line_asphalt(0, ix)
                && layout.line_asphalt(1, iz)
                && mix(seed, ix, iz, 0x7A7E) < 0.025
            {
                add(
                    "water_tower",
                    cross_x + 300,
                    cross_z + 300,
                    (mix(seed, ix, iz, 0x7A7F) * 4.0) as u8,
                    200,
                    280,
                );
            }
        }
    }

    result
}

pub(super) fn build_props(world: &mut BrickMap, props: &PropField, rects: &[[i32; 4]]) {
    for site in props.chunk_sites(rects) {
        let model = model(site.name);
        // Crop-hay is walk-through flora and must sit above (not replace) its
        // solid terrain support cube.
        let model_y = site.y + i32::from(site.name == "haystack");
        let at = VoxelPos::new(site.x, model_y, site.z);
        let (lo, hi) = stamped_bounds_rotated(model.as_ref(), at, site.rot);
        // Avoid scanning huge sparse frames for chunks nowhere near a prop.
        if region::touches(lo[0], lo[2], hi[0], hi[2]) {
            stamp_rotated_with(model.as_ref(), at, site.rot, |pos, id| {
                region::set(world, pos, id);
            });
        }
    }
}

pub(super) fn build_core_farm(world: &mut BrickMap) {
    for (name, x, z, rot) in [
        ("windmill_small", 2700, -1950, 1),
        ("outhouse", 2950, -1730, 2),
        ("well", 3400, -1400, 0),
        ("tool_shed", 3750, -1250, 0),
        ("haystack", 3900, -1450, 0),
        ("haystack", 3500, -1150, 0),
    ] {
        let model = model(name);
        let model_y = FARMSTEAD.y + i32::from(name == "haystack");
        let at = VoxelPos::new(x, model_y, z);
        let (lo, hi) = stamped_bounds_rotated(&model, at, rot);
        if region::touches(lo[0], lo[2], hi[0], hi[2]) {
            stamp_rotated_with(&model, at, rot, |pos, id| {
                region::set(world, pos, id);
            });
        }
    }
}

pub(super) fn pois(props: &PropField) -> Vec<Poi> {
    props
        .sites
        .iter()
        .filter_map(|s| {
            let kind = match s.name {
                "windmill_big" => PoiKind::Landmark,
                "water_tower" => PoiKind::WaterTower,
                "brewery" => PoiKind::Hamlet,
                _ => return None,
            };
            Some(Poi {
                kind,
                pos: [s.x as f32, s.z as f32],
                name: kind.label().to_string(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terrain_pads_flatten_their_centre_and_decay_to_base() {
        let mut pads = PropField::default();
        pads.push(PropSite {
            name: "well",
            x: 0,
            z: 0,
            y: 24,
            rot: 0,
            pad: 100,
            pad_r: 150,
        });
        assert_eq!(pads.terrain(0, 0, 80.0), 24.0);
        assert_eq!(pads.terrain(100, 0, 80.0), 80.0);
        assert!(pads.near(200, 0, 60));
        assert!(!pads.near(250, 0, 60));
    }

    #[test]
    fn seeded_prop_layout_is_reproducible() {
        let a = FrontierLayout::new(0x5eed, 1);
        let b = FrontierLayout::new(0x5eed, 1);
        assert_eq!(a.props.sites, b.props.sites);
        assert_ne!(a.props.sites, FrontierLayout::new(0x5eee, 1).props.sites);
        assert!(!a.props.sites.is_empty());
        let pois = a.pois();
        assert!(pois.iter().any(|poi| poi.kind == PoiKind::Hamlet));
        assert!(pois.iter().any(|poi| poi.kind == PoiKind::Landmark));
        assert!(pois.iter().any(|poi| poi.kind == PoiKind::WaterTower));
    }

    #[test]
    fn frontier_chunk_bakes_a_seeded_building_inside_its_region() {
        use voxel_bricks::{AIR, BrickMap};

        let layout = FrontierLayout::new(0x5eed, 1);
        let site = layout
            .props
            .sites
            .iter()
            .find(|site| site.name == "field_shed")
            .expect("fixture seed places a farmstead");
        let chunk = super::super::frontier::build_frontier_chunk(
            &layout,
            site.x.div_euclid(super::super::frontier::FRONTIER_CHUNK),
            site.z.div_euclid(super::super::frontier::FRONTIER_CHUNK),
        );
        let mut world = BrickMap::new();
        for (pos, brick) in chunk {
            world.insert_brick(pos, brick);
        }

        let m = model(site.name);
        let (lo, hi) = m.frame_bounds().expect("nonempty structure");
        let mut probe = None;
        'cells: for z in lo[2]..hi[2] {
            for y in lo[1]..hi[1] {
                for x in lo[0]..hi[0] {
                    let mat = m.at(x, y, z);
                    if mat != 0 {
                        let (rx, rz) = match site.rot & 3 {
                            0 => (x, z),
                            1 => (z, -x),
                            2 => (-x, -z),
                            _ => (-z, x),
                        };
                        probe = Some((
                            VoxelPos::new(site.x + rx, site.y + y, site.z + rz),
                            voxel_props::Block::from_mat(mat).id(),
                        ));
                        break 'cells;
                    }
                }
            }
        }
        let (pos, id) = probe.expect("model has filled cells");
        assert_ne!(world.get(pos), AIR);
        assert_eq!(world.get(pos), id);
    }
}
