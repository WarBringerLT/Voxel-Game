# Decision log (pointers)

Canonical prose lives in `docs/`. This file is a checklist for agents.

| ID | Decision | Canonical doc |
|---|---|---|
| D01 | Brick 8³ | `docs/architecture/ENGINE.md`, PERFORMANCE |
| D02 | English UI | SETTINGS, VISION |
| D03 | Piles-first mass-cut | PHYSICS, FARMING_SIM_LOOP |
| D04 | In-process splash + threads + NVIDIA | SETTINGS |
| D05 | Realistic player scale | PHYSICS |
| D06 | **Rust + wgpu** custom engine | VISION, SETTINGS, engine/README |
| D07 | Ref HW RTX 3060 6GB + 5600H; RAM WS 10–24 GB | PERFORMANCE |
| D08 | A★ lawnmower, rake/collector, bunker silo, liters | FARMING_SIM_LOOP |
| D09 | One stock map `homestead_01` | WORLD_AND_SAVES |
| D10 | Shadow default = cascaded heightfield/brick-mip | PERFORMANCE, SETTINGS |
| D11 | MP ≤4, host-auth, Python :43933, no auth | `docs/multiplayer/*` |
| D12 | Silo/depot visual fill; **sell economy** (per litre) + one-time first-delivery bonus **£250** (amended 2026-12-14; was £3000 once at ≥80% field objective) | FARMING_SIM_LOOP, STORY_AND_PROGRESSION |
| D13 | Networking **TCP only** | PROTOCOL, ARCHITECTURE |
| D14 | `homestead_01` default envelope **1280×1280 m** (map-v1; was 640² / 320²) | WORLD_AND_SAVES, VISION |
| D15 | Lease equipment early, purchase later (FS-like) | FARMING_SIM_LOOP, ROADMAP |
| D16 | MP framing magic `VXMP`, LE, zstd bulk, chunked delta sync + BLAKE3 | PACKET_DESIGN, PROTOCOL |
| D17 | Session crypto: X25519 ECDH + ChaCha20-Poly1305 + seq replay; **≠ login auth** | SECURITY |
| D18 | v1 **server-mediated** keys (relay can read); host still world authority | SECURITY, ARCHITECTURE |
| D19 | Art direction: golden-hour dense pastoral voxels (refs in `docs/art/refs/`) | ART_DIRECTION, VISION |
| D23 | Minimap + full map on `M`; fog-of-war **off** v1 | MAP_UI, VISION |
| D24 | Purchasable irregular plots; price size × rectangularity; tiers ~10/15/4–5/3 | PLOTS, VISION |
| D25 | Vehicle + attachment stores + mechanic; config-only upgrades (no mesh v1) | SHOPS_AND_UPGRADES, VISION |
| D26 | Primary layout `07-homestead-map-v1.png`; hills/dips; collection hubs; no fence/label/vehicle/legend on map art | ART_DIRECTION, MAP_UI, PLOTS |
| D27 | Usernames unique per server: a colliding join is refused (`HelloReject` 7 `USERNAME_TAKEN`) and the client prompts a rename with only **Disconnect** / **Change & Connect** | `docs/multiplayer/PACKET_DESIGN.md`, `docs/multiplayer/UX.md` |
| D28 | World axes: +X east, +Y up, +Z north; **left-handed**; `homestead_01` XZ origin at map centre | ENGINE.md "Coordinate systems" |
| D29 | Units: 1 cube = 1 inch = 0.0254 m; engine maths in cubes; meters only at UI/authored edges | ENGINE.md |
| D30 | Blender Z-up → engine: `(x,y,z)→(x,z,y)` / 0.0254; voxelize does not convert; WP-T02 applies swap | ENGINE.md "From Blender", tools/voxelize |
| D31 | Block flag bits: SOLID 0, CUTTABLE 1, GATHERABLE 2, PILEABLE 3, REPLACEABLE 4, FLUID 5 | DATA.md |
| D32 | `content_version` lives top-level in `assets/blocks.toml`; saves copy into `meta.json` | DATA.md, SAVES.md |
| D33 | Optional `roughness`/`metalness` in blocks.toml; defaults 255 / 0 | DATA.md, BLOCKS.md |
| D34 | `gravel` stays gatherable without pileable; not cut so outside cut→pile path | BLOCKS.md |
| D35 | v1 Vulkan-only wgpu; non-NVIDIA adapter warned unless `--require-nvidia`; no DX12/GL fallback | SETTINGS.md |
| D36 | Occupied = non-air; collision solid = `SOLID` flag (equal for IDs 1–29 today) | DATA.md |
| D37 | Walkable test farm `walkable_test_01` is about **304 × 203 m** (11968 × 8000 cubes). Owner asked for a **30% increase** from the previous 234 × 156 m size (2026-12-12). `homestead_01` envelope lock unchanged | voxel-walkable-map README |
| D38 | Generated farm is cached locally (`saves/cache/`, git-ignored), keyed by generator version + block table; New Game reuses it | game/README |
| D39 | Map screen shows plot numbers with sizes (ha / a / m²) — owner request overrides MAP_UI "no ha labels" | MAP_UI.md |
| D41 | Far LOD: ring 3 brick boxes past ~4 cubes/px and a heightfield field proxy past ~5 cubes/px, both default **on**, toggles on Settings → LOD; launch-arg overrides never saved | `docs/research/FAR_LOD.md`, game README |
| D42 | Game clock: 12 months × **3 days**, one game day = **40 real min** (05:00–21:00 in 25 min, night in 15 min), new saves start **1 Jun 2026 08:00**; day / night light keyed on sun elevation, the 24° row is the D19 golden-hour rig (≈ 18:10) | `docs/architecture/GAME_TIME.md` |
| D43 | Crop calendar (FS-like): per-crop sowing window in `assets/crops.toml`, out-of-window sowing **refused**, late months −20 %/month yield; growth by month on **elapsed** game time only (skips grow, date jumps don't); ripe window then withering to 0; stock fields clamped to plausible 1 Jun stages; per-tile sowings saved in `fields.bin` | `docs/architecture/CROPS_AND_SEASONS.md` |
| D44 | Weather: event chain (clear / cloudy / rain / storm / snow) rolled from a per-save seed with monthly odds, driven only by the clock's elapsed game time; snow only Nov–Mar and when cold; ground wetness + snow depth; `weather.json` per save; visuals only (no mechanics change) | `docs/architecture/WEATHER.md` |
| D45 | F8 developer menu ships in **every build** (owner wants it), opened only by F8 (`BindAction::DevMenu`, rebindable) or `--dev-menu`; world and clock keep running under it; time skips use `add_*` (count as played), set time / date are calendar jumps | `docs/ux/DEV_MENU.md` |
| D46 | Story & progression (owner 2026-12-14): grandpa-handover quest chain (Ch 0–2 scripted, Ch 3+ open sandbox, no hard win); quest HUD auto-advances/dismisses, shared coop state; **sell economy** replaces the £3000 one-shot (+£250 first-delivery bonus); lease = **20% upfront + 1.5%/game-day**; starter fields **~0.2 ha** (enlarge; regenerate map); chapter-2 machine is a **combine harvester** (UI name "harvester"); grass regrows ~2 game days after mow (dormant in winter, until ploughed); FS-style sleep/"wait until ripe"; workers = much later, keep sim player-agnostic | `docs/gameplay/STORY_AND_PROGRESSION.md`, VISION |
| D47 | Fuel is realistic & charged (placeholder £1.50/L): full tank ≈ **30 min** runtime on the starter tractor, **≈ 40 min** on a good tractor; `fuel_capacity`/`fuel_efficiency` upgrades change burn; current catalog burn rates (≈7–11 h/tank) need rebalancing | `docs/gameplay/STORY_AND_PROGRESSION.md` §6.6 |
| D40 | Vehicles are raster meshes over the march (shared reverse-Z depth), not baked bricks; tractor keys F / E / WASD / Space / V | voxel-vehicle README |

**D27, owner's words (2026-12-11):** "Usernames if they collide on the server reject the join and prompt the client to rename as that name in this server is already taken and "Disconnect" or "Change & Connect" will be the only available buttons that will attempt reconnect with the new username".

Readings the owner did not spell out: names compare **without letter case** (`Bob` = `bob`; owner told, no objection recorded yet); the accepted new name **replaces the saved username** (not yet confirmed by owner).

### Gap fills (2026-12-11 — Stage 1 walkable docs)

One-line reasons (D28–D36; do not change D01–D27):

- **D28** Aligns ENGINE +Y-up with map-v1 "+X east, +Z north"; left-handed so +Z can be north without mirroring wgpu clip space.
- **D29** Keeps brick/ray maths in cubes; avoids silent meter/cube mix-ups across packages.
- **D30** Blender Z-up cannot reach engine axes by OBJ Forward/Up alone; one documented swap shared by T02 and authors.
- **D31** E02/GPU palette need stable bit positions; matches `voxel_blocks::BlockFlags` already on main.
- **D32** C01 already shipped top-level `content_version`; saves already mirror it — document, don't move.
- **D33** Codifies C01 loader defaults so E06 shading doesn't invent per-block PBR.
- **D34** Avoids a silent content rewrite of gravel; cut→pile rule still holds for cuttable gatherables.
- **D35** Records E01 as-built behaviour under the existing Vulkan stack lock (not a new backend lock).
- **D36** Lets Stage 1 collision use occupancy until a non-solid occupied block appears.

### Proposed (awaiting owner ack — see CONCEPT_LEAD.md)

| ID | Proposal | Default in lead |
|---|---|---|
| D20 | ~~Keep silo visual fill after £3000~~ — moot 2026-12-14: sell economy keeps the fill as a progress prop | **Keep** |
| D21 | Lease fee / plot £/m² placeholders for UI wiring — lease **model** locked (20% + 1.5%/day, D46); numbers still placeholders | Collector £440+£33/day; see PLOTS rates |
| D22 | Exact authored polygons for plots/POIs on **1280²** (trace map-v1) | WORLD_AND_SAVES + refs/07 |

Update VISION when promoting proposals to locked rows.
