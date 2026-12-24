//! Atlas sizes and device-limit requests (no wgpu dependency).

use crate::resident::MAX_RESIDENT_BRICKS;
use voxel_bricks::BRICK_VOXELS;

/// Approximate GPU payload per brick: 512-bit mask (64 B) + `u16` cells (1024 B).
pub const fn brick_payload_bytes() -> u64 {
    64 + (BRICK_VOXELS as u64 * 2)
}

/// `GpuBrickHeader` size: pos(16) + mask(64) + aabb_min(16) + aabb_max(16) = 112 B.
pub const fn brick_header_bytes() -> u64 {
    112
}

/// Packed cell atlas: one byte per cube (four per `u32` word).
pub const fn atlas_cells_bytes() -> u64 {
    MAX_RESIDENT_BRICKS as u64 * BRICK_VOXELS as u64
}

pub const fn atlas_headers_bytes() -> u64 {
    MAX_RESIDENT_BRICKS as u64 * brick_header_bytes()
}

pub const fn atlas_page_table_bytes() -> u64 {
    crate::resident::PAGE_TABLE_SIZE as u64 * 4
}

/// Total GPU brick atlas footprint (page table + headers + cells).
pub const fn atlas_total_bytes() -> u64 {
    atlas_page_table_bytes() + atlas_headers_bytes() + atlas_cells_bytes()
}

/// Plain-number limits for `voxel_engine::gpu` to merge into wgpu `Limits`.
///
/// Values are **minimums we need**. The engine clamps them to the adapter and
/// never drops below wgpu defaults for unrelated fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceLimitRequest {
    pub max_storage_buffer_binding_size: u64,
    pub max_buffer_size: u64,
}

/// Headroom multiplier on the largest atlas buffer (cascades / staging later).
const ATLAS_LIMIT_HEADROOM: u64 = 2;

const fn max_u64(a: u64, b: u64) -> u64 {
    if a > b { a } else { b }
}

/// Largest GPU column skip grid (brick columns per side) the marcher may
/// use; must match `voxel_march::renderer::MAX_VIEW_COLUMNS`.
const MAX_SKIP_GRID_COLUMNS: u64 = 8192;

/// Column buffer bytes of a `columns²` skip grid: two words per column, one
/// per 8×8 tile, then the 8192² residue byte window. Must match
/// `column_buffer_bytes` in `voxel_march::renderer` (one storage binding).
const fn skip_grid_buffer_bytes(columns: u64) -> u64 {
    let tiles = columns / 8;
    (columns * columns * 2 + tiles * tiles) * 4 + (8192 * 8192)
}

/// Hard ceiling for the coarse macro word grid side (T2.3): slots =
/// `side²`, one `i32` word per macro block. The sizing rule
/// (`game/src/frontier.rs::macro_grid_side`) derives the side from the
/// drop radius plus the forward-lead extent; this is the defensive clamp
/// so a pathological radius can never allocate an unbounded GPU buffer
/// (blocks beyond the clamp alias — counted, never fatal).
pub const MAX_MACRO_GRID_SIDE: u64 = 1024;

/// Bytes of the coarse macro word grid at `side²` slots (one `i32` each).
pub const fn macro_grid_buffer_bytes(side: u64) -> u64 {
    side * side * 4
}

/// Storage/buffer sizes required for the resident brick atlas (WP-E05)
/// and the largest column skip grid.
pub const fn required_device_limits() -> DeviceLimitRequest {
    // Cells are split into 128 MiB parts, so the largest single binding is a
    // part (or the headers), not the whole atlas.
    let part = crate::resident::ATLAS_PART_BRICKS as u64 * BRICK_VOXELS as u64;
    let largest = max_u64(
        part,
        max_u64(atlas_headers_bytes(), atlas_page_table_bytes()),
    );
    let needed = max_u64(
        largest.saturating_mul(ATLAS_LIMIT_HEADROOM),
        skip_grid_buffer_bytes(MAX_SKIP_GRID_COLUMNS),
    );
    // wgpu `Limits::default()` already allows 128 MiB storage bindings / 256 MiB
    // buffers; raise the floor so an atlas growth still fits explicitly.
    const DEFAULT_STORAGE: u64 = 128 << 20;
    const DEFAULT_BUFFER: u64 = 256 << 20;
    DeviceLimitRequest {
        max_storage_buffer_binding_size: max_u64(needed, DEFAULT_STORAGE),
        max_buffer_size: max_u64(needed, DEFAULT_BUFFER),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atlas_fits_inside_requested_limits() {
        let req = required_device_limits();
        // Cells are split into parts; each part (and the headers / page
        // table) must fit one binding, and stay within the portable 128 MiB.
        let part = crate::resident::ATLAS_PART_BRICKS as u64 * BRICK_VOXELS as u64;
        assert!(part <= 128 << 20);
        assert!(req.max_storage_buffer_binding_size >= part);
        assert!(req.max_storage_buffer_binding_size >= atlas_headers_bytes());
        assert!(req.max_buffer_size >= part);
        assert!(req.max_storage_buffer_binding_size >= skip_grid_buffer_bytes(8192));
        assert!(req.max_buffer_size >= skip_grid_buffer_bytes(8192));
        assert_eq!(
            atlas_cells_bytes(),
            part * crate::resident::ATLAS_CELL_PARTS as u64,
            "cell parts cover the ceiling"
        );
    }

    #[test]
    fn coarse_macro_grid_fits_the_existing_floor() {
        // T2.3 deviation (documented): the coarse word grid never inflates
        // `required_device_limits` — even at the hard side ceiling it is
        // two orders of magnitude below the wgpu-default 128 MiB storage
        // binding / 256 MiB buffer floors the request already guarantees.
        let worst = macro_grid_buffer_bytes(MAX_MACRO_GRID_SIDE);
        assert_eq!(worst, 4 << 20); // 1024² × 4 B = 4 MiB
        assert!(worst <= 128 << 20, "fits the storage-binding floor");
        assert!(worst <= 256 << 20, "fits the buffer-size floor");
        // The realistic worst preset (Extreme @ scale 2.0, side 704 — see
        // `game/src/frontier.rs::macro_grid_side`) is ~1.9 MiB.
        let extreme = macro_grid_buffer_bytes(704);
        assert!(extreme < worst);
        assert!(extreme <= 2 << 20);
    }
}
