//! Shovel: a 5.5 ft digging spade stuck in the ground, blade down.
//!
//! Pose convention: working head DOWN — the MetalGray blade sits at the
//! bottom touching y = 0, the WoodLog handle runs vertically up to the
//! D-grip at the top (y 58..68). Total height 68 in ≈ 5.7 ft.
//!
//! The blade is 18 wide × 30 tall × 4 thick, stepping its width in over
//! the top 8 in (18 → 12) toward the socket; a MetalGray collar wraps the
//! handle where blade meets shaft. The D-grip is a rectangular ring of
//! cells above the shaft top, hole facing ±Z. Symmetric about x = 0.

use voxel_model::VoxelModel;

use crate::blocks::Block;
use crate::palette::standard_palette;

pub fn build() -> VoxelModel {
    let mut m = VoxelModel::framed([-9, 0, -4], [9, 68, 4], [0.0; 3]);
    standard_palette(&mut m);

    let wood = Block::WoodLog.mat();
    let metal = Block::MetalGray.mat();

    // Blade: 18 wide × 30 tall × 4 thick, bottom edge on the ground.
    // Width steps in over the top 8 in (y 22..30) toward the socket.
    m.fill([-9, 0, -2], [18, 22, 4], metal);
    m.fill([-6, 22, -2], [12, 8, 4], metal);

    // Socket collar around the shaft just above the blade.
    m.fill([-4, 26, -4], [8, 8, 8], metal);

    // Handle: 6×6 shaft from inside the collar up to the grip.
    m.fill([-3, 30, -3], [6, 30, 6], wood);

    // D-grip: rectangular ring (bottom bar merges into the shaft top).
    m.fill([-7, 58, -1], [14, 3, 2], wood); // bottom bar y 58..61
    m.fill([-7, 61, -1], [3, 4, 2], wood); // left post x -7..-4
    m.fill([4, 61, -1], [3, 4, 2], wood); // right post x 4..7
    m.fill([-7, 65, -1], [14, 3, 2], wood); // top bar y 65..68

    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks;

    #[test]
    fn bounds_and_shared_checks() {
        let m = build();
        assert_eq!(m.frame_bounds(), Some(([-9, 0, -4], [9, 68, 4])));
        checks::assert_grounded(&m);
        checks::assert_valid_palette(&m);
        checks::assert_symmetric_x(&m);
    }

    #[test]
    fn blade_is_at_the_bottom_and_grip_has_a_hole() {
        let m = build();
        // Blade centre touches the ground.
        assert_eq!(m.at(0, 0, 0), Block::MetalGray.mat());
        // Tapered top of the blade is narrower than the bottom edge.
        assert_eq!(m.at(8, 24, 0), 0);
        assert_eq!(m.at(5, 24, 0), Block::MetalGray.mat());
        // Shaft is wood above the collar.
        assert_eq!(m.at(0, 40, 0), Block::WoodLog.mat());
        // D-grip: bottom bar solid, hole above the shaft top is empty.
        assert_eq!(m.at(5, 59, 0), Block::WoodLog.mat());
        assert_eq!(m.at(0, 63, 0), 0);
        assert_eq!(m.at(0, 66, 0), Block::WoodLog.mat());
    }
}
