//! Chunk-space distance helpers.

use voxel_bricks::ChunkPos;

/// Chebyshev distance between two chunk positions (`max(|dx|,|dy|,|dz|)`).
pub fn chebyshev(a: ChunkPos, b: ChunkPos) -> u32 {
    let dx = a.x.abs_diff(b.x);
    let dy = a.y.abs_diff(b.y);
    let dz = a.z.abs_diff(b.z);
    dx.max(dy).max(dz)
}

/// Every chunk whose Chebyshev distance from `center` is ≤ `radius`.
///
/// Order is deterministic: Y outer, Z middle, X inner (east-fast within a
/// horizontal layer), matching the crate's preference for stable event lists.
pub fn chunks_in_radius(center: ChunkPos, radius: u32) -> impl Iterator<Item = ChunkPos> {
    let r = radius as i32;
    let cy = center.y;
    let cz = center.z;
    let cx = center.x;
    (-r..=r).flat_map(move |dy| {
        (-r..=r).flat_map(move |dz| {
            (-r..=r).filter_map(move |dx| {
                let dist = dx
                    .unsigned_abs()
                    .max(dy.unsigned_abs())
                    .max(dz.unsigned_abs());
                if dist <= radius {
                    Some(ChunkPos::new(cx + dx, cy + dy, cz + dz))
                } else {
                    None
                }
            })
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chebyshev_is_max_axis() {
        assert_eq!(
            chebyshev(ChunkPos::new(0, 0, 0), ChunkPos::new(3, -1, 2)),
            3
        );
        assert_eq!(
            chebyshev(ChunkPos::new(-2, 5, 1), ChunkPos::new(-2, 5, 1)),
            0
        );
    }

    #[test]
    fn radius_zero_is_center_only() {
        let c = ChunkPos::new(4, -1, 7);
        let v: Vec<_> = chunks_in_radius(c, 0).collect();
        assert_eq!(v, vec![c]);
    }

    #[test]
    fn radius_one_is_3x3x3() {
        let v: Vec<_> = chunks_in_radius(ChunkPos::new(0, 0, 0), 1).collect();
        assert_eq!(v.len(), 27);
        assert!(v.contains(&ChunkPos::new(1, 1, 1)));
        assert!(!v.contains(&ChunkPos::new(2, 0, 0)));
    }
}
