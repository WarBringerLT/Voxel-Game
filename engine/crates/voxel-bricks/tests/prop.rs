//! Randomized checks against a naive dense reference.

use std::collections::HashMap;

use voxel_bricks::{
    AIR, Aabb, BrickMap, BrickPos, SolidTable, VoxelBox, VoxelPos, BlockId,
};

/// Dense ground truth. Missing keys are air.
struct Naive {
    cells: HashMap<VoxelPos, BlockId>,
    solid: SolidTable,
}

impl Naive {
    fn new() -> Self {
        Self {
            cells: HashMap::new(),
            solid: SolidTable::all_non_air(),
        }
    }

    fn get(&self, pos: VoxelPos) -> BlockId {
        self.cells.get(&pos).copied().unwrap_or(AIR)
    }

    fn set(&mut self, pos: VoxelPos, id: BlockId) {
        if id == AIR {
            self.cells.remove(&pos);
        } else {
            self.cells.insert(pos, id);
        }
    }

    fn fill(&mut self, region: VoxelBox, id: BlockId) {
        for pos in region.positions() {
            self.set(pos, id);
        }
    }

    fn write_box(&mut self, region: VoxelBox, ids: &[BlockId]) {
        for (pos, &id) in region.positions().zip(ids.iter()) {
            self.set(pos, id);
        }
    }

    fn is_solid_at(&self, pos: VoxelPos) -> bool {
        self.solid.is_solid(self.get(pos))
    }

    fn box_hits_solid(&self, aabb: Aabb) -> bool {
        let Some(region) = aabb.voxel_box() else {
            return false;
        };
        region
            .positions()
            .any(|pos| self.solid.is_solid(self.get(pos)))
    }
}

fn seed(mut x: u64) -> u64 {
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    x
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = seed(self.0);
        self.0
    }

    fn i32(&mut self, lo: i32, hi: i32) -> i32 {
        let span = (hi as i64 - lo as i64) as u64;
        lo + (self.next() % span.max(1)) as i32
    }

    fn u16(&mut self, max_inclusive: u16) -> u16 {
        (self.next() % (max_inclusive as u64 + 1)) as u16
    }

    fn bool(&mut self) -> bool {
        self.next() & 1 == 1
    }

    fn pos(&mut self, lo: i32, hi: i32) -> VoxelPos {
        VoxelPos::new(self.i32(lo, hi), self.i32(lo, hi), self.i32(lo, hi))
    }

    fn box_in(&mut self, lo: i32, hi: i32) -> VoxelBox {
        let a = self.pos(lo, hi);
        let b = self.pos(lo, hi);
        VoxelBox::new(
            VoxelPos::new(a.x.min(b.x), a.y.min(b.y), a.z.min(b.z)),
            VoxelPos::new(a.x.max(b.x) + 1, a.y.max(b.y) + 1, a.z.max(b.z) + 1),
        )
    }
}

fn assert_agree(map: &BrickMap, naive: &Naive, samples: &[VoxelPos]) {
    for &pos in samples {
        assert_eq!(map.get(pos), naive.get(pos), "get {pos:?}");
        assert_eq!(map.is_solid_at(pos), naive.is_solid_at(pos), "solid {pos:?}");
    }
}

#[test]
fn random_edits_match_naive() {
    let mut rng = Rng(0xC0FFEE_u64);
    let mut map = BrickMap::new();
    let mut naive = Naive::new();
    let mut samples = Vec::new();

    for step in 0..400 {
        match rng.next() % 5 {
            0 | 1 => {
                let pos = rng.pos(-24, 24);
                let id = if rng.bool() { AIR } else { rng.u16(12) + 1 };
                map.set(pos, id);
                naive.set(pos, id);
                samples.push(pos);
            }
            2 => {
                let region = rng.box_in(-16, 16);
                // Keep fills small so the test stays fast.
                if region.volume() > 512 {
                    continue;
                }
                let id = if rng.bool() { AIR } else { rng.u16(8) + 1 };
                map.fill(region, id).unwrap();
                naive.fill(region, id);
                samples.extend(region.positions().take(32));
            }
            3 => {
                let region = rng.box_in(-12, 12);
                if region.volume() == 0 || region.volume() > 256 {
                    continue;
                }
                let ids: Vec<_> = (0..region.volume() as u16)
                    .map(|_| {
                        if rng.bool() {
                            AIR
                        } else {
                            rng.u16(15) + 1
                        }
                    })
                    .collect();
                map.write_box(region, &ids).unwrap();
                naive.write_box(region, &ids);
                samples.extend(region.positions().take(32));
            }
            _ => {
                let region = rng.box_in(-20, 20);
                if region.volume() > 200 {
                    continue;
                }
                assert_eq!(map.read_box(region), {
                    region.positions().map(|p| naive.get(p)).collect::<Vec<_>>()
                });
            }
        }

        if step % 40 == 39 {
            // Dedup samples a bit.
            samples.sort_by_key(|p| (p.y, p.z, p.x));
            samples.dedup();
            samples.truncate(200);
            assert_agree(&map, &naive, &samples);

            // AABB probes.
            for _ in 0..20 {
                let min = [
                    rng.i32(-20, 20) as f32 + (rng.next() % 100) as f32 / 100.0,
                    rng.i32(-20, 20) as f32 + (rng.next() % 100) as f32 / 100.0,
                    rng.i32(-20, 20) as f32 + (rng.next() % 100) as f32 / 100.0,
                ];
                let max = [
                    min[0] + 0.1 + (rng.next() % 300) as f32 / 100.0,
                    min[1] + 0.1 + (rng.next() % 300) as f32 / 100.0,
                    min[2] + 0.1 + (rng.next() % 300) as f32 / 100.0,
                ];
                let aabb = Aabb::new(min, max);
                assert_eq!(
                    map.box_hits_solid(aabb),
                    naive.box_hits_solid(aabb),
                    "aabb {aabb:?} at step {step}"
                );
            }

            let _ = map.drain_dirty();
        }
    }

    // Final full agreement on every non-air cell the naive map knows.
    let cells: Vec<_> = naive.cells.keys().copied().collect();
    assert_agree(&map, &naive, &cells);
    assert_eq!(
        map.brick_count(),
        {
            let mut bricks = std::collections::HashSet::new();
            for pos in naive.cells.keys() {
                bricks.insert(pos.brick());
            }
            bricks.len()
        }
    );
}

#[test]
fn random_negative_origin_boxes() {
    let mut rng = Rng(42);
    let mut map = BrickMap::new();
    let mut naive = Naive::new();
    for _ in 0..50 {
        let region = VoxelBox::new(
            VoxelPos::new(rng.i32(-40, -1), rng.i32(-40, -1), rng.i32(-40, -1)),
            VoxelPos::new(rng.i32(1, 40), rng.i32(1, 40), rng.i32(1, 40)),
        );
        if region.volume() > 800 {
            continue;
        }
        let id = rng.u16(5) + 1;
        map.fill(region, id).unwrap();
        naive.fill(region, id);
    }
    for pos in naive.cells.keys() {
        assert_eq!(map.get(*pos), naive.get(*pos));
    }
    // Spot-check air outside.
    for _ in 0..100 {
        let pos = rng.pos(-50, 50);
        assert_eq!(map.get(pos), naive.get(pos));
    }
    let _ = BrickPos::new(0, 0, 0);
}
