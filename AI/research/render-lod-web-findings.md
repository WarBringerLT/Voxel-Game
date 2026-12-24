# Render Distance / LOD / Tiering — Web Research Findings

Research date: 2026-12-22. Pages opened: 4 (GitHub releases API, docs.rs wgpu
Features v31.0.1, Svet repo, wgpu CHANGELOG); remainder from search snippets.
Repo versions checked locally in `Cargo.lock`: **wgpu 31.0.1, naga 31.0.1,
winit 0.30.13**.

Tags: [verified: URL] = seen on the cited page; [general knowledge] = engine
practice not tied to one page.

---

## 1. Executive summary (top 5 transferable wins)

1. **wgpu is already current (v31.0.1, released 2026-12-04/05)** — the repo has
   zero upgrade delta. v31 adds experimental Vulkan ray-tracing pipelines,
   `trace_rays_indirect`, Reflex (`VK_NV_low_latency2`) via hal, a DXGI
   swapchain option for Vulkan on Windows, and `StagingBelt::discard_free_chunks`.
2. **No sparse residency / bindless in wgpu — plan app-level eviction.** The
   `MAX_RESIDENT_BRICKS` spam is solved by distance-ranked LRU eviction in the
   streamer (GigaVoxels' exact design: small GPU brick pool + full cache in
   system RAM + ray-guided production), not by driver magic.
3. **"Raster far, march near" is the proven pattern for this engine class.**
   The Svet voxel engine (wgpu compute ray-march + 3-level clipmap far-field to
   1 km + FSR 2, targeting 60 fps 1080p on a 6 GB card) validates the hybrid
   scheme the owner wants; Distant Horizons proves the same for Minecraft at
   256+ chunks.
4. **FSR 2 (MIT, open source) is the realistic upscaler** — needs jittered
   projection + motion vectors + history, all of which a ray-marcher already
   computes or can cheaply emit; a wgpu port exists (`wgpu-ffx`). DLSS works on
   a 3060 Laptop but requires NVIDIA's Streamline/DLSS SDK binaries (license +
   registration friction); XeSS 2 DP4a also runs on Ampere.
5. **CUDA cannot help a wgpu/Vulkan engine.** Vulkan compute already uses the
   same SMs; CUDA is a separate runtime with no wgpu interop path (raw-Vulkan
   interop exists but is high-cost, high-risk). "Use the NVIDIA drivers"
   realistically means: persistent pipeline cache, Reflex low-latency hook, and
   *avoiding* VRAM system-memory spilling (stutter) — i.e., the eviction work in
   point 2 *is* the driver-level win.

---

## 2. Section A — wgpu status (late 2026)

- Repo pins wgpu/naga 31.0.1, winit 0.30.13 [verified: local Cargo.lock].
- Latest wgpu release is **v31.0.1 (2026-12-05)**; v31.0.0 landed 2026-12-04.
  **No upgrade delta** — the repo is on the current release. [verified:
  https://api.github.com/repos/gfx-rs/wgpu/releases/latest ,
  https://github.com/gfx-rs/wgpu/blob/trunk/CHANGELOG.md]
- v31.0.0 notable changes: `parking_lot` cargo feature removed (locks now via
  new `wgpu-sync` crate); `DeviceDescriptor::default_queue` added;
  `Queue::submit` returns `Option<SubmissionIndex>` (better fence/poll
  discipline); Metal alpha mode now `PreMultiplied`; `TEXTURE_COMPONENT_SWIZZLE`
  + `TextureViewDescriptor::swizzle`; `texture_binding_view_dimension`;
  experimental **ray tracing pipelines** (`create_ray_tracing_pipeline`,
  `begin_ray_tracing_pass`, `trace_rays`, `trace_rays_indirect` — Vulkan only,
  explicitly marked experimental/"may have major bugs"); `UNRESTRICTED_BYTES_PER_ROW`
  (removes the 256-byte copy pitch restriction — nice for tight brick writes);
  `StagingBelt::discard_free_chunks`; `debugPrintf`; Vulkan backend can present
  via a **DXGI swapchain on Windows** (default-off; better frame pacing/consistency,
  `WGPU_VULKAN_SWAPCHAIN_KIND`); hal gained `set_next_submit_chain` enabling
  **VK_NV_low_latency2 (NVIDIA Reflex)** and `AccelerationStructure::raw_handle`.
  [verified: https://raw.githubusercontent.com/gfx-rs/wgpu/trunk/CHANGELOG.md]
- **Buffer device address (BDA): not a `wgpu::Features` flag.** The documented
  path is `wgpu_hal::vulkan::Adapter::open_with_callback` (since v26.0) to push
  `VK_KHR_buffer_device_address` into the device create chain yourself. Useful
  for u64 pointer-style indexing into giant buffers, but it is *addressing*,
  not residency. [verified: CHANGELOG v26.0 section "Enabling
  Vulkan Features/Extensions"]
- **Sparse textures / sparse buffers / residency management: NOT supported in
  wgpu v31.0.1.** The complete `wgpu::Features` list (docs.rs v31.0.1) contains
  no sparse or residency feature; bindless is an open tracking issue whose own
  text says "WGPU doesn't have that machinery". Vulkan proper has
  `VK_EXT_sparse_texture2` / residency APIs, but reaching them means raw-Vulkan
  hacks through hal with non-portable shaders — do not plan on it. [verified:
  https://docs.rs/wgpu/latest/wgpu/struct.Features.html ,
  https://github.com/gfx-rs/wgpu/issues/3637]
- **16-bit / storage**: `SHADER_I16` (Vulkan/Metal/DX12-SM6.2+), f16 storage,
  `SHADER_FLOAT32_ATOMIC`, `TEXTURE_ATOMIC` all present — a 16-bit brick index
  or compact summary format is viable in WGSL on Vulkan. [verified: docs.rs
  Features v31.0.1]
- **Binding arrays (for pointer-indexed atlases)**: `BUFFER_BINDING_ARRAY` is
  **Vulkan-only**; `STORAGE_RESOURCE_BINDING_ARRAY` Vulkan+Metal;
  non-uniform indexing Vulkan 1.2+/DX12/Metal. So buffer-array indexing of a
  brick table works on our Vulkan target but not on Metal/DX12 without
  fallbacks. [verified: docs.rs Features v31.0.1]
- **Indirect draws**: `MULTI_DRAW_INDIRECT_COUNT` (Vulkan 1.2+/DX12) means
  `multi_draw_indirect_count` is a real GPU-side draw count, not emulated;
  Metal in v31 now batches ≥512 fixed draws through GPU-generated indirect
  command buffers. GPU-driven far-field LOD rasterization is well supported.
  [verified: docs.rs Features + CHANGELOG v31.0 Metal section]
- **Render bundles**: supported (`RenderBundleEncoder`, `execute_render_bundle`);
  v31 adds debug markers/groups inside bundles. Good for replaying per-LOD-ring
  draw sets. [verified: https://wgpu.rs/doc/wgpu/api/render_bundle/struct.RenderBundle.html]
- **Timestamp queries**: `Features::TIMESTAMP_QUERY`, plus
  `TIMESTAMP_QUERY_INSIDE_ENCODERS` and `TIMESTAMP_QUERY_INSIDE_PASSES`
  ("generally not available on tile-based rasterization GPUs" — we're on a
  desktop Ampere, fine). Resolve with `resolve_query_set`, multiply by
  `Queue::get_timestamp_period`. `wgpu-profiler` crate wraps this into GPU
  timeline + zone UI. [verified: docs.rs Features v31.0.1,
  https://github.com/Wumpf/wgpu-profiler]
- **Multi-adapter / hybrid laptop**: `PowerPreference::HighPerformance` on
  `request_adapter` is the standard way to select the dGPU on an
  Optimus/hybrid laptop; enumerate per-backend adapters to offer a manual
  choice. Combined with the v31 Vulkan DXGI-swapchain option, this is the
  modern recipe for Windows gaming laptops. [verified:
  https://wgpu.rs/doc/wgpu_types/features/struct.Features.html (PowerPreference
  HighPerformance = "discrete GPU"), https://learnwebgpu.dev/adapter-and-device ,
  CHANGELOG v31]
- **Ray query**: `EXPERIMENTAL_RAY_QUERY` exists (Vulkan-only, experimental
  flag) — available if we ever want `RayQuery` in compute instead of full RT
  pipelines. [verified: docs.rs Features v31.0.1]

---

## 3. Section B — Large render distance for voxel / ray-marched worlds

- **GigaVoxels (Crassin et al., SIGGRAPH/EuroGraphics 2009)** is the canonical
  blueprint: sparse voxel pyramid; a limited **GPU "brick pool"** (3D texture)
  holds only what's needed; the full dataset lives in a **CPU-side cache in
  system RAM**; streaming is **ray-guided** — the render pass itself reports
  which bricks/LOD levels the camera rays actually need, and production/paging
  follows that, with occlusion + LOD guidance so hidden detail is never
  produced. Interactive rates on billions of voxels far exceeding GPU memory.
  [verified: https://citeseerx.ist.psu.edu/viewdoc/download?doi=10.1.1.696.4755&rep=rep1&type=pdf ,
  https://gigavoxels.inria.fr/Publications/2009/CNLE09/CNLE09.pdf]
  - Direct lesson for us: **fine bricks = evictable GPU pool; coarse levels
    (small) = always resident; system RAM = authoritative cache**. The pool
    being full is normal — the fix is eviction + re-request, not a bigger pool.
- **Distant Horizons (Minecraft mod)** achieves 256+ chunk render distance by
  *changing the representation*: it precomputes per-chunk LODs (heightmap-style
  summaries), stores them to disk, renders them as simplified geometry with
  quality decreasing by distance, and generates them asynchronously. It does
  not stream real chunk geometry that far. [verified: https://distanthorizons.io ,
  https://curseforge.com/minecraft/mc-mods/distant-horizons]
  - Lesson: huge render distance = **different (coarser) representation at
    distance**, generated off the critical path, cached persistently. Our
    "field proxy" is the right idea; DH validates pushing it to 256+ chunks
    equivalents with disk/RAM caching of the summaries.
- **Sodium/Embeddium and Java MC bottlenecks**: vanilla Java chunk render
  distance is CPU/mesh-bound (single-threaded chunk build, meshing, upload),
  not GPU-bound; Sodium rewrites the render pipeline (multithreaded meshing,
  frustum culling, better batching) and typically 2–3× vanilla FPS, letting
  midrange hardware run distances vanilla can't. [verified:
  https://spyld.com/minecraft-and-java-performance-tuning ,
  https://targetfps.com/games/minecraft]
  - Transfers: frustum + distance culling before any expensive work; do all
    preparation off-thread; batch draws. Does NOT transfer: greedy per-chunk
    meshing (we ray-march; there is no per-chunk mesh to build). For a
    ray-marcher the analogous CPU cost is brick *generation/upload*, so the
    lesson becomes: never block a frame on generation, and cull before
    streaming.
- **Svet (IgorKonovalov/voxel-engine)** — closest open analog to our engine:
  streaming 10 cm voxels **ray-marched in wgpu/WGSL compute**; near field
  marched, **distant terrain to ~1 km drawn as a three-level clipmap** (raster
  far-field); includes **FSR 2**; target baseline 60 fps @ 1080p (FSR 2 at 2×)
  on a GTX 1660-class 6 GB card; publishes budgets/NFRs and a "GPU mirror /
  VRAM streaming" architecture doc. [verified: https://github.com/IgorKonovalov/voxel-engine]
  - Lesson: "rasterize far, march near" + clipmap rings + FSR 2 is a
    *working* combination at our VRAM class. Their `docs/architecture.md`
    (storage/streaming/GPU-mirror) and `docs/nfr.md` (budgets) are worth
    studying as reference, not dependency (pre-alpha, 15 stars).
- **Clipmaps / virtualized heightfields**: streaming concentric rings of
  progressively coarser, screen-space-sized grids; each ring only uploads the
  cells the camera moved into. Ideal for a far-field heightfield proxy
  (constant memory per frame, seamless LOD rings). [general knowledge;
  corroborated by Svet's three-level clipmap above]
- **Pixel-footprint LOD rings**: choose LOD so each detail level covers ~N
  pixels; cap total marched pixels per frame (budget-driven step counts).
  [general knowledge — standard virtual-texture/GigaVoxels practice]
- **Occlusion / hierarchical-Z for marchers**: render a depth prepass (or
  reuse last frame's depth), then early-out rays that start behind occluders;
  GigaVoxels explicitly uses occlusion info to guide production. A HiZ
  (max-z mip pyramid) built once per frame from the depth prepass lets the
  marcher skip empty space cheaply. [verified (occlusion-guided production):
  GigaVoxels paper above; HiZ detail: general knowledge]
- **Step capping + temporal reprojection**: cap ray steps per pixel (budget),
  dither the start/step offset per frame, and let TAA/upscaler accumulate —
  standard for cone/ray-marchers; converts "too many steps" into noise that
  FSR2/TAA resolves over frames. [general knowledge]
- **Imposters/billboards for distant terrain**: cheaper than clipmaps at
  extreme range but worse for a deformable voxel world (trees change, digging);
  DH-style heightfield LODs handle edits more gracefully. [general knowledge]

---

## 4. Section C — VRAM/RAM tiering on a 6 GB dGPU

- **Two-tier residency is exactly GigaVoxels**: GPU pool (limited) + CPU RAM
  cache (unlimited by our 64 GB) + ray-guided paging. Our atlas cap of
  4,194,304 bricks ≈ 2 GiB of cells means **512 bytes/brick**; the whole cap
  is tiny in bandwidth terms — the problem is purely *capacity management*,
  not PCIe. [verified (pool/cache design): GigaVoxels paper; arithmetic: local
  repo facts]
- **Eviction policy**: distance-ranked LRU with hysteresis — keep a high-water
  mark (e.g. 85% of cap), evict farthest/least-recently-hit bricks down to a
  low-water mark (e.g. 60%) to avoid thrash at the boundary; pin coarse-LOD
  bricks (they're small and always needed); prefetch along camera velocity so
  moving forward doesn't evict-then-immediately-refetch the same bricks.
  GigaVoxels' key insight: *evict what the rays stopped visiting* (ray-guided),
  which beats blind LRU because invisible detail is free to drop. [verified
  (ray-guided cache): GigaVoxels; hysteresis/water marks: general knowledge]
- **Coarse summaries in system RAM**: keep per-column heightfield + per-brick
  AABB/min-max-colour summaries for the *entire* world in RAM (kilobytes per
  chunk-region), so the GPU only ever holds fine bricks near the camera.
  Far-field rendering reads the RAM summaries directly (or uploads only the
  visible clipmap ring cells — a few hundred KB/frame). DH stores its LOD data
  per-chunk on disk (~2.5 GB for 4096 blocks radius) which shows the scale:
  summaries are ~0.1% of full voxel data. [verified (DH size):
  https://ve-mc.com/doc/posts/distanthorizons; summary-in-RAM pattern:
  general knowledge + GigaVoxels]
- **PCIe realities (3060 Laptop)**: GA106 laptops are typically wired PCIe
  4.0 **x8** (some x16); x8 ≈ 16 GB/s theoretical, ~12 GB/s realistic.
  [verified-ish: https://www.reddit.com/r/GamingLaptops/comments/108i5w5/
  (discussion confirms PCIe4 x8 = 16 GB/s class on a 3060 laptop; exact lane
  count varies by OEM — check GPU-Z on the owner's machine)]
  Budget math: at 60 fps a sustained 4–6 MB/frame of uploads is comfortable
  (~0.3 GB/s ≪ 12 GB/s), and bursts of tens of MB during movement are fine.
  1,000 bricks = 0.5 MB — **refilling an entire evicted ring costs ~1–2 ms of
  PCIe time**. Bandwidth is not the constraint; allocation churn and
  synchronization are. [general knowledge arithmetic on verified link speed]
- **wgpu staging best practices**: `queue.write_buffer` internally uses a ring
  of sub-allocated staging buffers (StagingBelt) — fine for our pattern; for
  high-frequency brick uploads prefer **few large buffers written via
  `write_buffer` in batches**, or persistent-mapped
  (`MAP_WRITE|COPY_DST`) buffers where the CPU writes directly (documented as
  the faster path; wgpu issue #9123 "Speedup data uploads" recommends
  suballocated staging + avoiding per-upload buffer creation). v31's
  `UNRESTRICTED_BYTES_PER_ROW` removes the 256-byte pitch alignment pain for
  buffer→texture copies. Never create/destroy buffers per brick — reuse atlas
  slots (free-list) and only update contents. [verified:
  https://github.com/gfx-rs/wgpu/issues/9123 ,
  https://docs.rs/wgpu/24.0.0/src/wgpu/util/belt.rs.html , CHANGELOG v31]
- **No driver help for residency**: wgpu/NVIDIA expose no "evict this / keep
  that" API to apps; system-memory fallback (VRAM spill) exists in the NVIDIA
  driver but is PCIe-slow and stuttery — treat spill as the failure mode our
  eviction prevents, not a feature. [general knowledge; consistent with
  gpuweb bindless proposal noting residency "needs information from the
  application": https://github.com/gpuweb/gpuweb/blob/main/proposals/bindless.md]

---

## 5. Section D — Upscaling & driver-level

- **FSR 2**: open source (MIT), Vulkan-ready compute implementation in
  AMD's FidelityFX-SDK / GPUOpen-Effects. Inputs required: **jittered
  projection** (jitter applied to projection, NOT to motion vectors, unless
  the jitter-cancellation flag is set), per-pixel **motion vectors**, color +
  velocity **history**, reactive mask, exposure key. A ray-marcher naturally
  has all of these (or can emit them cheaply: motion = reprojection delta).
  [verified: https://github.com/GPUOpen-Effects/FidelityFX-FSR2 ,
  https://gpuopen.com/manuals/fsr_sdk/techniques/super-resolution-temporal/ ,
  https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK]
- **FSR in wgpu specifically**: `cwfitzgerald/wgpu-ffx` — a port of
  FidelityFX shaders to wgpu by a wgpu maintainer, with helpers like
  `get_jitter_offset` (apply jitter to projection matrix and pass same offsets
  to the FSR dispatch). This de-risks FSR2 integration enormously. [verified:
  https://github.com/cwfitzgerald/wgpu-ffx]
- **FSR 3** (frame generation) is also open source (MIT) but needs optical
  flow + UI-injection handling; more machinery than FSR2; consider later.
  [verified: FidelityFX-SDK repo; complexity: general knowledge]
- **Honest note on "without dropping render scale"**: every upscaler renders
  internally below output resolution (FSR2 Quality ≈ 67% linear, i.e.
  1280×720→1920×1080). FSR2 Quality/DSR modes recover most sharpness, but
  "no render-scale drop" + "more distance" is only achievable by making the
  *far* representation cheaper (clipmaps), not by making upscaling free.
  [general knowledge]
- **DLSS**: RTX 3060 **Laptop** (GA106/Ampere) supports DLSS 2 super
  resolution (all RTX GPUs do); DLSS 3 Frame Generation is RTX 40-series-only
  (laptops mirror their generation's feature set). [verified:
  https://dlss5.net/dlss-supported-cards ,
  https://www.reddit.com/r/techsupport/comments/12azumk/]
  Integration requires NVIDIA's **Streamline + DLSS SDK** (developer program,
  binary redistribution restrictions, per-app registration) — legal but
  friction-heavy; no official Rust support, though a community crate exists
  (`attackgoat/nvidia`, v0.2: bindings for DLSS/NGX/NRD/SHARC/Streamline).
  Via wgpu this would mean raw-Vulkan interop through hal. Verdict: FSR 2
  first; DLSS optional later if the owner wants the NVIDIA-brand badge.
  [verified: https://github.com/attackgoat/nvidia ,
  https://developer.nvidia.com/rtx/dlss ,
  https://github.com/NVIDIA-RTX/Streamline]
- **XeSS**: XeSS 2 SDK 2.1 opened frame-gen/SR to **all SM 6.4 DP4a GPUs**
  (Ampere has native DP4a); only Intel Arc gets the XMX path. Works on our
  3060 as DP4a. License is permissive for shipping but check terms; quality
  ≈ FSR2 tier. [verified: https://techpowerup.com/339492/ ,
  https://github.com/intel/xess]
- **NVIDIA driver-level things that actually matter for a Vulkan game**:
  (a) persistent **pipeline cache** — wgpu `Features::PIPELINE_CACHE` (Vulkan)
  avoids recompiling SPIR-V each launch (big first-run stutter fix);
  (b) **Reflex / low latency** — v31 hal exposes `VK_NV_low_latency2` via
  `set_next_submit_chain`, the official low-latency hook;
  (c) the DXGI-swapchain option for Vulkan on Windows (v31) for steadier
  frame pacing; (d) keep VRAM headroom so the driver never spills to system
  RAM (spilling = PCIe thrash + stutter). "Driver tweaks" beyond this are
  placebo for a well-behaved Vulkan app. [verified: docs.rs Features
  (PIPELINE_CACHE, Vulkan-only), CHANGELOG v31 (Reflex chain, DXGI swapchain);
  spill behavior: general knowledge]
- **CUDA — honest answer: no.** CUDA is a separate runtime from Vulkan; a
  Vulkan compute shader already occupies the same Ampere SMs, so "using CUDA
  cores" for our ray-marcher gains nothing — there is no separate pool of
  cores. CUDA↔Vulkan interop does exist at the driver level (share buffers /
  linear images / semaphores via OS handles: NVIDIA CUDA Programming Guide
  §4.22), and wgpu could reach it only via raw-Vulkan hal interop plus a
  CUDA/C++ toolchain — Windows-centric, fragile, high maintenance, and the
  only plausible use (e.g. NRD denoising) also has a Vulkan path. Recommendation:
  **do not pursue CUDA**; it is not a shortcut to render distance. [verified:
  https://docs.nvidia.com/cuda/cuda-programming-guide/04-special-topics/graphics-interop.html ,
  https://www.reddit.com/r/GraphicsProgramming/comments/htydio/ ; recommendation:
  general knowledge]
- **DXR / ray queries on Ampere for voxel shadows**: wgpu 31 has experimental
  ray-tracing pipelines + `EXPERIMENTAL_RAY_QUERY` (Vulkan-only, "may have
  major bugs" per docs). DXR 1.1/1.2 proper is D3D12-only and not exposed by
  wgpu's DX12 backend. Feasibility: shadow rays are the cheapest RT use-case
  and Ampere RT cores handle them, but a voxel grid gives *analytic* DDA
  shadow rays in plain compute already — RT cores mainly win for complex
  triangle geometry, not uniform grids. Cost class: single-bounce shadow rays
  at 1080p are a few ms on first-gen RT cores with denoising; not worth it
  while the main cost is far-field geometry. Revisit after eviction + clipmaps
  land. [verified (wgpu status): docs.rs Features v31.0.1; DXR scope:
  https://devblogs.microsoft.com/directx/dxr-1-1 ; cost reasoning: general
  knowledge]

---

## 6. Section E — Rust ecosystem

- **wgpu-profiler** (Wumpf): timestamp-query-based GPU profiling, zone/timeline
  UI, Chrome-trace style; the de-facto choice for wgpu GPU timing. [verified:
  https://github.com/Wumpf/wgpu-profiler]
- **wgpu-ffx** (cwfitzgerald): FidelityFX (FSR-class) shader ports for wgpu
  incl. jitter helpers — see Section D. [verified:
  https://github.com/cwfitzgerald/wgpu-ffx]
- **nvidia** crate (attackgoat): Rust bindings for DLSS/NGX, NRD, SHARC, OMM,
  Streamline (v0.2.x) — the only Rust path to DLSS; early-stage. [verified:
  https://github.com/attackgoat/nvidia]
- **Svet** (IgorKonovalov/voxel-engine): Apache-2.0/MIT, pre-alpha, very active
  (4.9k commits); best *reference* architecture for wgpu compute ray-march +
  clipmap far-field + FSR 2 + VRAM budgets. Not a crates.io dependency yet.
  [verified: https://github.com/IgorKonovalov/voxel-engine]
- **Minerust** (B4rtekk1): Minecraft-inspired Rust voxel engine with GPU
  indirect rendering + compute-shader culling + ray-traced sun shadows —
  another reference point for GPU-driven voxel culling patterns. [verified:
  https://github.com/B4rtekk1/Minerust]
- **voxelo / kubikron**: neither appeared in current search results as actively
  maintained; both are believed stale (last activity years ago). Treat as
  unmaintained; do not build on them. [general knowledge — flagged, not fully
  verified]
- Indirect-draw helpers: nothing beyond wgpu itself needed — `MULTI_DRAW_INDIRECT_COUNT`
  is native in v31; no extra crate required. [general knowledge]

---

## 7. Transferable lessons table

| Lesson | Source | Applies to our ray-marcher? | Effort | Risk |
|---|---|---|---|---|
| GPU brick pool + system-RAM cache + ray-guided paging (GigaVoxels) | gigavoxels.inria.fr / citeseerx | **Yes** — this is the eviction architecture | M | Low |
| Distance-ranked LRU eviction w/ high/low water marks + velocity prefetch | general knowledge + GigaVoxels | **Yes** — fixes MAX_RESIDENT_BRICKS spam directly | S–M | Low |
| Keep coarse summaries (heightfield columns, brick AABB+colour) in RAM; GPU holds fine bricks only | DH + GigaVoxels + general | **Yes** | M | Low |
| Raster far / march near with 3-level clipmap far-field | Svet repo | **Yes** — proven at 6 GB VRAM class | L | Medium |
| LOD = different representation at distance, generated async + cached (Distant Horizons) | distanthorizons.io | **Yes** — for the field proxy | M | Low |
| FSR 2 (MIT) via wgpu-ffx: jittered projection + motion vectors + history | GPUOpen / wgpu-ffx | **Yes** — buys distance at 1080p output | M | Medium (history artifacts) |
| Persistent pipeline cache + Reflex low-latency hook + DXGI swapchain | wgpu v31 Features/CHANGELOG | **Yes** — cheap driver-level wins | S | Low |
| Batched staging uploads; reuse atlas slots, never create/destroy per brick | wgpu #9123, belt.rs | **Yes** | S | Low |
| HiZ/depth-prepass early-out for march rays + step budget + temporal dithering | GigaVoxels (occlusion) + general | **Yes** | M | Medium |
| DLSS via Streamline SDK / `nvidia` crate | developer.nvidia.com, attackgoat/nvidia | Partial — works on 3060 Laptop but license/SDK friction | L | Medium |
| XeSS 2 DP4a path | intel/xess, techpowerup | Partial — alternative to FSR2, similar inputs | M | Low–Med |
| CUDA interop for extra compute | NVIDIA CUDA guide §4.22 | **No** — same SMs; no wgpu path; high risk | — | High |
| DXR/RT-core voxel shadows | docs.rs ray-tracing features | Partial — later; DDA shadows already cheap | L | Medium |
| Sodium-style meshing/culling lessons | spyld.com etc. | Partial — culling/async yes; meshing no (we march) | S | Low |

---

## 8. Source list (all accessed 2026-12-22)

1. https://api.github.com/repos/gfx-rs/wgpu/releases/latest — wgpu latest
   release = v31.0.1, published 2026-12-05.
2. https://github.com/gfx-rs/wgpu/blob/trunk/CHANGELOG.md — full changelog;
   v31.0.0 feature list (RT pipelines, Reflex hal chain, DXGI swapchain,
   staging belt, UNRESTRICTED_BYTES_PER_ROW) and v26 BDA-via-hal recipe.
3. https://docs.rs/wgpu/latest/wgpu/struct.Features.html — complete wgpu
   v31.0.1 feature list (timestamps, binding arrays, indirect count, ray
   query/RT experimental; **no sparse/residency features**).
4. https://github.com/IgorKonovalov/voxel-engine — Svet: wgpu compute
   ray-marched voxel engine, 3-level clipmap far field to 1 km, FSR 2, 6 GB
   VRAM budget targets.
5. https://citeseerx.ist.psu.edu/viewdoc/download?doi=10.1.1.696.4755&rep=rep1&type=pdf
   — GigaVoxels paper (brick pool on GPU, CPU cache, ray-guided streaming).
6. https://gigavoxels.inria.fr/Publications/2009/CNLE09/CNLE09.pdf —
   GigaVoxels (INRIA mirror).
7. https://distanthorizons.io — Distant Horizons: LOD-based 256+ chunk render
   distance in Minecraft.
8. https://curseforge.com/minecraft/mc-mods/distant-horizons — DH description
   (LOD summaries, disk-cached, async generation).
9. https://ve-mc.com/doc/posts/distanthorizons — DH FAQ: LOD range/storage
   sizes (~2.5 GB for 4096-block radius).
10. https://spyld.com/minecraft-and-java-performance-tuning — Java MC is
    CPU/chunk-load bound, not GPU bound.
11. https://targetfps.com/games/minecraft — Sodium rewrites chunk pipeline,
    2–3× vanilla FPS.
12. https://github.com/GPUOpen-Effects/FidelityFX-FSR2 — FSR 2 open source
    (MIT).
13. https://gpuopen.com/manuals/fsr_sdk/techniques/super-resolution-temporal/
    — FSR 2 input requirements (jitter, motion vectors, history).
14. https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK — FSR SDK
    (Vulkan/DX12).
15. https://github.com/cwfitzgerald/wgpu-ffx — FidelityFX shaders ported to
    wgpu (jitter helpers).
16. https://dlss5.net/dlss-supported-cards — DLSS support matrix; laptops
    mirror generation features; FG = RTX 40+.
17. https://developer.nvidia.com/rtx/dlss — DLSS/Streamline overview.
18. https://github.com/attackgoat/nvidia — Rust bindings for DLSS/NGX/NRD/
    Streamline (v0.2).
19. https://github.com/NVIDIA-RTX/Streamline — Streamline SDK docs (NIS/DLSS
    integration guide).
20. https://techpowerup.com/339492/ — XeSS 2 SDK 2.1 opens to NVIDIA/AMD via
    DP4a.
21. https://github.com/intel/xess — XeSS SDK README (SR on all SM 6.4 DP4a
    GPUs).
22. https://docs.nvidia.com/cuda/cuda-programming-guide/04-special-topics/graphics-interop.html
    — CUDA graphics interop (Vulkan/D3D buffer sharing).
23. https://www.reddit.com/r/GraphicsProgramming/comments/htydio/ — practitioner
    discussion: Vulkan↔CUDA interop realities.
24. https://github.com/gfx-rs/wgpu/issues/9123 — "Speedup data uploads":
    suballocated staging, persistent mapped buffers.
25. https://docs.rs/wgpu/24.0.0/src/wgpu/util/belt.rs.html — StagingBelt
    internals (ring of sub-allocated staging buffers).
26. https://github.com/Wumpf/wgpu-profiler — GPU timestamp profiling crate.
27. https://github.com/gfx-rs/wgpu/issues/3637 — Bindless tracking issue
    ("WGPU doesn't have that machinery").
28. https://github.com/gpuweb/gpuweb/blob/main/proposals/bindless.md —
    gpuweb bindless proposal: residency needs application-provided info.
29. https://www.reddit.com/r/GamingLaptops/comments/108i5w5/ — 3060 laptop
    PCIe wiring discussion (PCIe 4.0 x8 ≈ 16 GB/s class).
30. https://devblogs.microsoft.com/directx/dxr-1-1 — DXR 1.1 features/scope.
31. https://github.com/B4rtekk1/Minerust — Rust voxel engine: GPU indirect +
    compute culling reference.
32. https://wgpu.rs/doc/wgpu/api/render_bundle/struct.RenderBundle.html —
    render bundles.
33. https://learnwebgpu.dev/adapter-and-device — powerPreference high-performance
    for dGPU selection.

---

## 9. Open questions for the codebase team

1. **Atlas internals**: are bricks stored in a 3D texture atlas, a storage
   buffer, or both (`voxel-upload`)? Eviction + slot free-lists differ per
   layout; slot reuse is mandatory to avoid alloc churn.
2. **Where is the `MAX_RESIDENT_BRICKS` check** (`voxel-stream`?), and does
   the streamer already track per-brick last-hit time / distance? The eviction
   policy needs a hit-time + distance key; if absent, add it at insert.
3. **Do coarse LOD levels (ring-3 boxes, field proxy) consume the same
   resident-atlas cap** as fine bricks? If yes, pinning them separately may
   free most of the 4.19 M budget for fine bricks.
4. **Does the marcher already have a step budget / early-out** (depth prepass,
   HiZ, or previous-frame depth)? Temporal dithering + FSR2 motion vectors
   need a stable history buffer — does a TAA pass exist yet?
5. **What is the actual PCIe link width** on the owner's laptop (GPU-Z:
   PCIe x8 vs x16, gen)? Determines the sustainable upload budget per frame.
6. **Can the field proxy's heightfield columns double as the RAM-resident
   coarse tier**, or does it generate its own? Reusing it avoids a second
   summary pipeline.
7. **Is there existing GPU timing plumbing** (wgpu-profiler? manual timestamp
   queries?) to measure eviction/refill cost per frame before and after the
   change?
8. **Ownership of the 4,194,304 constant**: is it a hard driver/atlas-shape
   limit (e.g. texture dimension) or a software cap in `voxel-upload`? If it's
   a software cap, a larger atlas may be possible within the 2 GiB cell budget
   — worth checking before designing eviction around it.
