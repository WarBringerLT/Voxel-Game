# Research: voxel ray march / brickmap / LOD / streaming

Summaries for implementers. Map → [../architecture/PERFORMANCE.md](../architecture/PERFORMANCE.md), [STREAMING.md](../architecture/STREAMING.md), [ENGINE.md](../architecture/ENGINE.md).

## Takeaways we adopt

| Technique | Why it matters | Our mapping |
|---|---|---|
| Sparse **brickmap** (small bricks, empty skip) | Rays skip empty regions; thin detail must not poison huge bricks | **8³** bricks + occupancy mask |
| **LOD by pixel footprint** | Far detail wasted if &lt; ~1 px | LOD rings when cube ≈ 1 px |
| **Ray-/occlusion-guided streaming** | Upload what rays hit, not the whole world | Hot/warm/cold chunks + upload budget |
| Hierarchical / mip bricks (GigaVoxels-style) | Coarser samples at distance | Brick-mip / virtual cubes in outer rings |
| Leave motion out of the grid | Per-frame world rewrite kills FPS | Leave-world debris (our design) |

## Sources (summarized)

1. **GigaVoxels — Ray-Guided Streaming for Efficient and Detailed Voxel Rendering** (Crassin et al., 2009)  
   - https://gigavoxels.inria.fr/Publications/2009/CNLE09/CNLE09.pdf  
   - Idea: N³-tree + bricks; LOD from ray cone / pixel footprint; streaming guided by render feedback; mip-like bricks for filtering.  
   - Use: justify distance LOD + not keeping full fine volume resident.

2. **Brickmap / occlusion-based streaming thesis** (Utrecht, brickmaps + GPU feedback upload)  
   - https://studenttheses.uu.nl/bitstream/handle/20.500.12932/20460/final.pdf?isAllowed=y&sequence=2  
   - Idea: brick grid + LOD colour for unloaded bricks; feedback buffer of requested bricks; visibility filter before upload.  
   - Use: STREAMING upload priorities + missing-brick fallback colour.

3. **Extended brickmap for real-time ray tracing** (NTNU / related work citing Teardown-class voxel RT)  
   - https://hdl.handle.net/11250/3035458  
   - Idea: brick structures for RT without requiring dedicated RT hardware in all cases; Teardown referenced as proprietary voxel RT game.  
   - Use: confidence that software/compute brick marching is a viable product path (we use wgpu compute/fragment march).

4. **Teardown** (public knowledge / interviews — no asset dump)  
   - Commercial voxel destruction game; dense editable voxels; strong lesson that **edit locality** and **not naively meshing every change** matter.  
   - Use: reinforce batched dirty bricks + leave-world debris (our PERFORMANCE bible).

## Explicit non-adoptions (for now)

- Full SVO deep recursion as the *only* structure (we prefer flat brick page table + LOD rings for farm outdoor scale).  
- Hardware DXR-only path as a requirement (3060 can help later; primary path is brick march).
