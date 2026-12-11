//! Voxel-Game engine: cube-first voxel engine on Rust + wgpu (Vulkan).
//!
//! Design contracts live in `docs/architecture/`. This crate must not depend
//! on the `game` crate.
//!
//! | Module | Contents | Package |
//! |---|---|---|
//! | [`gpu`] | Vulkan bring-up: adapter selection (discrete NVIDIA first), device, window surface | WP-E01, WP-E04 |
//! | [`app`] | Window, thread model, frame loop and the hooks a game plugs into | WP-E04 |
//! | [`input`] | Keyboard and mouse state per simulation tick | WP-E04 |
//! | [`threads`] | Stream and asset worker pools | WP-E04 |
//!
//! Start at [`app::run`]. Bricks, GPU upload and the ray marcher belong to
//! later work packages.

pub mod app;
pub mod gpu;
pub mod input;
pub mod threads;
