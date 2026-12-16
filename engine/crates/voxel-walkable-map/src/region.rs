//! Build only part of the farm.
//!
//! The full farm is several million bricks and needs several GB of RAM to
//! build. Tests, captures and tools usually need a few spots (the farmyard,
//! the silo, one field), so [`build_walkable_map_region`] lays out the whole
//! map as usual (roads, plots, crop rolls, tree placement) but only writes
//! cubes inside the region's rectangles. Inside a rectangle every cube matches
//! the full build exactly; outside it the world is empty.
//!
//! [`build_walkable_map_region`]: crate::build_walkable_map_region

use std::cell::RefCell;

use voxel_bricks::{BRICK_SIZE, BlockId, BrickMap, EditError, VoxelBox, VoxelPos};

use crate::{MAP_BOUNDS_MAX, MAP_BOUNDS_MIN};

/// XZ rectangles, in cubes, that a build writes into. Each rectangle is
/// half-open (`x0..x1`, `z0..z1`) and rounded out to whole bricks so the
/// ground pass writes complete bricks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapRegion {
    rects: Vec<[i32; 4]>,
}

impl MapRegion {
    /// The whole map (what [`crate::build_walkable_map`] builds).
    pub fn full() -> Self {
        Self {
            rects: vec![[
                MAP_BOUNDS_MIN[0],
                MAP_BOUNDS_MIN[2],
                MAP_BOUNDS_MAX[0],
                MAP_BOUNDS_MAX[2],
            ]],
        }
    }

    /// One rectangle, rounded out to bricks and clamped to the map.
    pub fn rect(x0: i32, z0: i32, x1: i32, z1: i32) -> Self {
        let mut region = Self { rects: Vec::new() };
        region.push(x0, z0, x1, z1);
        region
    }

    /// Rectangles anywhere in the open world (rounded out to bricks and
    /// clamped to the world limits, not to the farm).
    pub fn world_rects(rects: &[[i32; 4]]) -> Self {
        let (min, max) = (crate::WORLD_BOUNDS_MIN, crate::WORLD_BOUNDS_MAX);
        let lo = |v: i32, m: i32| (v.div_euclid(BRICK_SIZE) * BRICK_SIZE).max(m);
        let hi = |v: i32, m: i32| ((v + BRICK_SIZE - 1).div_euclid(BRICK_SIZE) * BRICK_SIZE).min(m);
        let rects = rects
            .iter()
            .map(|&[x0, z0, x1, z1]| {
                [
                    lo(x0.min(x1), min[0]),
                    lo(z0.min(z1), min[2]),
                    hi(x0.max(x1), max[0]),
                    hi(z0.max(z1), max[2]),
                ]
            })
            .filter(|r| r[0] < r[2] && r[1] < r[3])
            .collect();
        Self { rects }
    }

    /// A square of half-size `half` cubes centred on `(x, z)`.
    pub fn around(x: i32, z: i32, half: i32) -> Self {
        Self::rect(x - half, z - half, x + half, z + half)
    }

    /// Adds `other`'s rectangles. Overlap is allowed.
    pub fn with(mut self, other: Self) -> Self {
        for [x0, z0, x1, z1] in other.rects {
            self.push(x0, z0, x1, z1);
        }
        self
    }

    fn push(&mut self, x0: i32, z0: i32, x1: i32, z1: i32) {
        if x0 == x1 || z0 == z1 {
            return;
        }
        let lo = |v: i32, min: i32| (v.div_euclid(BRICK_SIZE) * BRICK_SIZE).max(min);
        let hi =
            |v: i32, max: i32| ((v + BRICK_SIZE - 1).div_euclid(BRICK_SIZE) * BRICK_SIZE).min(max);
        let r = [
            lo(x0.min(x1), MAP_BOUNDS_MIN[0]),
            lo(z0.min(z1), MAP_BOUNDS_MIN[2]),
            hi(x0.max(x1), MAP_BOUNDS_MAX[0]),
            hi(z0.max(z1), MAP_BOUNDS_MAX[2]),
        ];
        if r[0] < r[2] && r[1] < r[3] {
            self.rects.push(r);
        }
    }

    /// Rectangles as `[x0, z0, x1, z1]` (half-open, brick aligned).
    pub fn rects(&self) -> &[[i32; 4]] {
        &self.rects
    }

    pub fn is_full(&self) -> bool {
        *self == Self::full()
    }

    pub fn contains(&self, x: i32, z: i32) -> bool {
        self.rects
            .iter()
            .any(|&[x0, z0, x1, z1]| (x0..x1).contains(&x) && (z0..z1).contains(&z))
    }

    /// Brick columns `(bx, bz)` covered by the region, each once.
    pub(crate) fn brick_columns(&self) -> Vec<(i32, i32)> {
        let mut out = Vec::new();
        for &[x0, z0, x1, z1] in &self.rects {
            for bz in brick_range(z0, z1) {
                for bx in brick_range(x0, x1) {
                    out.push((bx, bz));
                }
            }
        }
        out.sort_unstable_by_key(|&(bx, bz)| (bz, bx));
        out.dedup();
        out
    }
}

fn brick_range(a: i32, b: i32) -> std::ops::Range<i32> {
    a.div_euclid(BRICK_SIZE)..b.div_euclid(BRICK_SIZE)
}

thread_local! {
    /// Rectangles the current build on this thread may write. `None` = all.
    static CLIP: RefCell<Option<Vec<[i32; 4]>>> = const { RefCell::new(None) };
}

/// Restricts writes made through this module on this thread until dropped.
pub(crate) struct ClipGuard {
    previous: Option<Vec<[i32; 4]>>,
}

impl ClipGuard {
    pub(crate) fn new(region: &MapRegion) -> Self {
        let next = if region.is_full() {
            None
        } else {
            Some(region.rects.clone())
        };
        let previous = CLIP.with(|c| c.replace(next));
        Self { previous }
    }
}

impl Drop for ClipGuard {
    fn drop(&mut self) {
        let previous = self.previous.take();
        CLIP.with(|c| *c.borrow_mut() = previous);
    }
}

/// True when the current clip lets a write touch `x0..x1 × z0..z1`.
pub(crate) fn touches(x0: i32, z0: i32, x1: i32, z1: i32) -> bool {
    CLIP.with(|c| match &*c.borrow() {
        None => true,
        Some(rects) => rects
            .iter()
            .any(|&[a0, b0, a1, b1]| x0 < a1 && a0 < x1 && z0 < b1 && b0 < z1),
    })
}

/// [`BrickMap::set`] that respects the build clip.
pub(crate) fn set(world: &mut BrickMap, pos: VoxelPos, id: BlockId) {
    if touches(pos.x, pos.z, pos.x + 1, pos.z + 1) {
        world.set(pos, id);
    }
}

/// [`BrickMap::fill`] that respects the build clip.
pub(crate) fn fill(world: &mut BrickMap, region: VoxelBox, id: BlockId) -> Result<u64, EditError> {
    if region.is_empty() {
        return Ok(0);
    }
    CLIP.with(|c| match &*c.borrow() {
        None => world.fill(region, id),
        Some(rects) => {
            let mut changed = 0;
            for &[x0, z0, x1, z1] in rects {
                let lo = VoxelPos::new(region.min.x.max(x0), region.min.y, region.min.z.max(z0));
                let hi = VoxelPos::new(region.max.x.min(x1), region.max.y, region.max.z.min(z1));
                if lo.x < hi.x && lo.z < hi.z {
                    changed += world.fill(VoxelBox::new(lo, hi), id)?;
                }
            }
            Ok(changed)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rects_round_out_to_bricks_and_clamp() {
        let r = MapRegion::rect(3, -5, 17, 9);
        assert_eq!(r.rects(), &[[0, -8, 24, 16]]);
        let full = MapRegion::rect(-1_000_000, -1_000_000, 1_000_000, 1_000_000);
        assert!(full.is_full());
        assert!(MapRegion::rect(5, 5, 5, 20).rects().is_empty());
    }

    #[test]
    fn clip_limits_fill_and_set() {
        let mut world = BrickMap::new();
        {
            let _clip = ClipGuard::new(&MapRegion::rect(0, 0, 8, 8));
            fill(
                &mut world,
                VoxelBox::from_min_size(VoxelPos::new(-8, 0, -8), [24, 1, 24]),
                1,
            )
            .unwrap();
            set(&mut world, VoxelPos::new(20, 1, 0), 1);
        }
        assert_eq!(world.get(VoxelPos::new(0, 0, 0)), 1);
        assert_eq!(world.get(VoxelPos::new(7, 0, 7)), 1);
        assert_eq!(world.get(VoxelPos::new(8, 0, 0)), 0);
        assert_eq!(world.get(VoxelPos::new(-1, 0, 0)), 0);
        assert_eq!(world.get(VoxelPos::new(20, 1, 0)), 0);
        // Guard dropped: writes are unrestricted again.
        set(&mut world, VoxelPos::new(20, 1, 0), 1);
        assert_eq!(world.get(VoxelPos::new(20, 1, 0)), 1);
    }
}
