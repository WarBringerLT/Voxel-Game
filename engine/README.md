# engine/

**Implementation later.** Cube-first voxel engine (8³ bricks, ray marcher, LOD, streaming hooks, GPU upload, collision queries).

**Recommended stack:** Rust + `wgpu` (Vulkan), NVIDIA reference — see `docs/ux/SETTINGS.md`.

Contracts: `docs/architecture/{ENGINE,PERFORMANCE,STREAMING,DATA,PHYSICS}.md`. Packages: `WP-E*`, `WP-S*` (engine side).

No source until WP-E01. `engine` must not depend on `game`.
