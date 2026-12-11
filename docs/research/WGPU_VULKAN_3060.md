# Research: wgpu / Vulkan on RTX 3060-class

Map → [../architecture/PERFORMANCE.md](../architecture/PERFORMANCE.md), [../ux/SETTINGS.md](../ux/SETTINGS.md).

## Takeaways we adopt

| Practice | Why on 6 GB laptop | Our mapping |
|---|---|---|
| Few `Queue::submit`s / frame | CPU submit cost | 1–few submits; batch copies |
| Don’t create buffers every frame | Allocator pressure | Pooled brick atlas + staging ring |
| Cap device-local usage under OS budget | Demotion → hitch | VRAM soft budgets in PERFORMANCE |
| Staging ring / budgeted uploads | Discrete VRAM (3060) | Dirty brick upload MB/frame cap |
| Bind groups by change frequency | Fewer rebinds | Frame / pass / material groups |
| Parallel command recording where useful | 5600H has cores | Align with our render/sim/stream threads |

## Sources (summarized)

1. **wgpu Dos and Don’ts**  
   - https://docs.rs/wgpu/latest/wgpu/documentation/best_practices/dos_and_donts/index.html  
   - Prefer `write_buffer` / pooled staging; coalesce resources; limit submits.

2. **NVIDIA Vulkan Dos and Don’ts**  
   - https://developer.nvidia.com/blog/vulkan-dos-donts/  
   - Suballocate memory; watch memory budget; minimize queue submits; record CB on worker threads.

3. **wgpu staging / upload discussion**  
   - https://github.com/gfx-rs/wgpu/issues/3698  
   - Discrete GPUs often need staging→device-local copy; batch copies; submit transfer early.

4. **Persistent staging ring pattern** (Vulkan upload rings)  
   - https://techoverflow.net/2026/09/28/how-to-stream-uploads-through-a-persistent-staging-ring-in-vulkan/  
   - frames-in-flight + 1 slots; avoid overwrite of in-flight data.

## RTX 3060 laptop notes

- Treat as **discrete 6 GB** — never assume UMA.  
- Prefer cascade shadow maps (cheap proxies) over uncapped shadow rays (our lock).  
- Keep warm GPU brick residency bounded; cold chunks CPU/disk only.
