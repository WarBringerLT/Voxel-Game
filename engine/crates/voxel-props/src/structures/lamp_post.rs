//! Lamp post: a 1×1 ft stone-based timber pole with a glazed lantern head,
//! ~13 ft tall.
//!
//! Footprint 12×12 in at the base (1×1 ft), pole 8×8 in from y 12 to 131
//! (11 ft), WoodLog lantern frame 18×18×24 in at the top with WindowGlass
//! panes and a 22×22 in WoodLog cap. Symmetric about x = 0 (and z = 0):
//! every box is centred on the mirror plane, so no half-authoring needed.

use voxel_model::VoxelModel;

use crate::blocks::Block;
use crate::palette::standard_palette;

pub fn build() -> VoxelModel {
    let mut m = VoxelModel::framed([-12, 0, -12], [12, 162, 12], [0.0; 3]);
    standard_palette(&mut m);

    let stone = Block::Stone.mat();
    let wood = Block::WoodLog.mat();
    let glass = Block::WindowGlass.mat();

    // Base: 12×12 in stone plinth, y 0..12.
    m.fill([-6, 0, -6], [12, 12, 12], stone);

    // Pole: 8×8 in timber post, y 12..132 (11 ft).
    m.fill([-4, 12, -4], [8, 120, 8], wood);

    // Lantern frame: 18×18 in footprint, 24 in tall, y 132..156.
    m.fill([-9, 132, -9], [18, 24, 18], wood);

    // Glazed band: the middle 16 in of the frame becomes WindowGlass on all
    // four sides (the lantern reads as lit glass between wood bands).
    m.fill([-9, 136, -9], [18, 16, 18], glass);

    // Corner posts: 3×3 in WoodLog posts at the frame corners, full height,
    // re-imposed over the glass band.
    m.fill([-9, 132, -9], [3, 24, 3], wood);
    m.fill([6, 132, -9], [3, 24, 3], wood);
    m.fill([-9, 132, 6], [3, 24, 3], wood);
    m.fill([6, 132, 6], [3, 24, 3], wood);

    // Cap: 22×22 in WoodLog slab overhanging the frame, y 156..160.
    m.fill([-11, 156, -11], [22, 4, 22], wood);

    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks;

    #[test]
    fn bounds_and_shared_checks() {
        let m = build();
        assert_eq!(m.frame_bounds(), Some(([-11, 0, -11], [11, 160, 11])));
        checks::assert_grounded(&m);
        checks::assert_valid_palette(&m);
        checks::assert_symmetric_x(&m);
    }

    #[test]
    fn base_pole_and_lantern_glass() {
        let m = build();
        // Stone base at the ground.
        assert_eq!(m.at(0, 2, 0), Block::Stone.mat());
        // Timber pole.
        assert_eq!(m.at(0, 60, 0), Block::WoodLog.mat());
        // Lantern: glass band in the middle, wood frame bands above/below,
        // wood corner posts.
        assert_eq!(m.at(0, 140, 0), Block::WindowGlass.mat());
        assert_eq!(m.at(0, 134, 0), Block::WoodLog.mat());
        assert_eq!(m.at(0, 154, 0), Block::WoodLog.mat());
        assert_eq!(m.at(-8, 140, -8), Block::WoodLog.mat());
        // Cap on top.
        assert_eq!(m.at(0, 158, 0), Block::WoodLog.mat());
    }
}
