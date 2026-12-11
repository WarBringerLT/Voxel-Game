//! Voxel-Game engine: cube-first voxel engine on Rust + wgpu (Vulkan).
//!
//! Design contracts live in `docs/architecture/`. This crate must not depend
//! on the `game` crate.
//!
//! Current contents (WP-E01): GPU bring-up only. [`gpu::GpuContext`] opens a
//! wgpu device on the preferred adapter (discrete NVIDIA first) without a
//! window. Bricks, the window/thread model and the ray marcher belong to later
//! work packages.

pub mod gpu;
