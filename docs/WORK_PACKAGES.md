# Work packages

Bite-sized, **parallel-safe** packages. Claim via PR + note in [`AI/HANDOFF.md`](../AI/HANDOFF.md). Fine detail always in linked docs — do not re-decide contracts here.

**Legend:** WP-D docs · WP-E engine/graphics · WP-S streaming · WP-T tools · WP-C content · WP-U UX · WP-G gameplay · WP-P physics · WP-V vehicles · **WP-N multiplayer**

## Parallel lanes (ownership)

| Lane | Packages | Paths | Must not touch |
|---|---|---|---|
| Engine / graphics | WP-E* | `engine/` | `server/`, economy UI copy |
| Streaming / saves | WP-S*, WP-U03 | engine stream + game save I/O | MP protocol |
| Gameplay A★ | WP-G*, WP-P*, WP-V* | `game/` sim | Python server internals |
| MP server | WP-N01, N02 | `server/` | Voxel brick formats |
| MP client/UI | WP-N03–N05, U-MP | `game/` net + menus | Authoritative sim on peer |
| Content | WP-C*, WP-T* | `assets/` | Engine tracer |

Update [`AI/CHANGELOG.md`](../AI/CHANGELOG.md) when a package lands meaningfully.

---

## Tier 0 — Docs

### WP-D01 — Stage 0 acceptance
- **Docs:** all of `docs/`, `AI/`
- **Done when:** locks acknowledged; Stage 1 unblocked  
- **Status:** **COMPLETE** on `main` (PRs #1/#2/#4) — handoff [../AI/STAGE1_ASTAR_HANDOFF.md](../AI/STAGE1_ASTAR_HANDOFF.md)
- **Parallel-safe:** gate

---

## Tier 1 — Engine (Rust + wgpu)

### WP-E01 — Engine skeleton
- **Docs:** REPO_LAYOUT, SETTINGS, engine/README  
- **Scope:** Rust crate + wgpu device on NVIDIA path; tests harness  
- **Done when:** builds; README build cmd  
- **Parallel-safe:** with WP-C01, WP-N01, WP-T01

### WP-E02 — 8³ bricks + edits
- **Docs:** DATA, ENGINE  
- **Done when:** mask + palette roundtrip tests  
- **Parallel-safe:** with WP-E04, WP-S01

### WP-E03 — Height map
- **Depends on:** E02 · **Done when:** incremental max-Y correct  
- **Parallel-safe:** with E05 after E02

### WP-E04 — Window + threads
- **Docs:** [SETTINGS.md](ux/SETTINGS.md) thread model + boot; PERFORMANCE present budget; ENGINE "Window, threads and frame hooks"
- **Depends on:** E01
- **Owns:** OS window + wgpu surface; present path; thread / worker stubs that join clean on exit; fixed-step update loop (60 Hz); input (keyboard/mouse + capture); render/sim hooks; adapter selection that drops adapters failing surface support before NVIDIA-first ranking; unattended `--frames`/`--seconds`/`--capture`/`--stats`/`--demo-input`
- **Non-scope:** splash/main menu UI chrome (U01); ray marcher (E06); player controller (P00); F3 overlay chrome (E12)
- **Exposes / consumes:** consumes `GpuContext` / adapter policy from E01. Exposes `app::run`, `Simulation`, `Renderer`, `InputState`, `AppHandle` to E06, P00, E12, I01 — see ENGINE.md and rustdoc
- **Done when:** window presents clear colour; surface-supported adapter selected; workers join on close; input reachable from the update hook; CI smoke (`--frames`) does not hang
- **Parallel-safe:** with E02, E12, C06 authoring, N*

### WP-E05 — Budgeted GPU upload
- **Docs:** PERFORMANCE (VRAM)  
- **Done when:** capped bricks/MB/frame; HUD counts  
- **Parallel-safe:** no

### WP-E06 — Primary ray marcher
- **Done when:** fly cam + CPU hit tests  
- **Parallel-safe:** no

### WP-E07 — Skips + step heatmap
- **Docs:** PERFORMANCE  
- **Done when:** skips reduce steps; heatmap on  
- **Parallel-safe:** with E08 after E06

### WP-E08 — LOD ring 1
- **Done when:** 2× far / 1× near + hysteresis  
- **Parallel-safe:** with E07/E09

### WP-E09 — Leave-world entity cubes
- **Done when:** 1k airborne without per-frame brick dirty storm  
- **Parallel-safe:** with E07/E08

### WP-E10 — Cascade shadow default
- **Docs:** PERFORMANCE shadows, SETTINGS technique dropdown  
- **Done when:** Cascades default works; Ray taps/Off selectable stubs  
- **Parallel-safe:** after E06

### WP-E11 — 3060 acceptance scene
- **Docs:** PERFORMANCE targets  
- **Done when:** ≥60 FPS default on ref HW **or** gaps filed  
- **Parallel-safe:** N/A

---

## Tier 1b — Streaming

### WP-S01 — Chunk residency + hysteresis
- **Docs:** STREAMING · **Depends on:** E02  
- **Parallel-safe:** with E04+

### WP-S02 — Async stock I/O
- **Depends on:** S01, E04 · **Parallel-safe:** with E05+

### WP-S03 — Delta apply on mount
- **Docs:** WORLD_AND_SAVES · **Depends on:** S02, U03  
- **Parallel-safe:** coord with U03

### WP-S04 — Vehicle focus rings
- **Depends on:** S01, V01 · **Parallel-safe:** after V01

---

## Tier 1c — Content / tools

### WP-C01 — Blocks table export · **Parallel-safe:** yes  
### WP-T01 — Voxelize stub · **Parallel-safe:** yes  
### WP-T02 — Blender stub · **Depends on:** T01  
### WP-C02 — `homestead_01` stock fixture
- **Docs:** WORLD_AND_SAVES, FARMING_SIM_LOOP  
- **Scope:** house, grass field, lawnmower pad, **bunker silo**, within size envelope  
- **Done when:** loadable by id  
- **Parallel-safe:** with E04+  
### WP-C03 — (parked) extra maps — do not start until multi-map unlocked

---

## Tier 2 — UX / saves

### WP-U01 — Splash → Main Menu
- **Docs:** MENUS, SETTINGS · **Depends on:** E04  
- **Parallel-safe:** with E05+, N03 shell

### WP-U02 — Settings + graphics knobs (incl. shadow technique, liters display)
- **Parallel-safe:** with U03

### WP-U03 — Delta save/load (`homestead_01`)
- **Docs:** SAVES, WORLD_AND_SAVES  
- **Done when:** save ≪ stock; force-settle  
- **Parallel-safe:** coord S03

### WP-U04 — Pause overlay · **Depends on:** U02, U03, G01

### WP-U05 — Profile username create/change

### WP-U06 — Minimap + full map on `M`
- **Docs:** MAP_UI.md (FoW off v1; owned/unowned colours; whole **1280²** map; no atlas labels/fences/vehicles)  
- **Done when:** realtime minimap; `M` toggles full atlas map; player/vehicle/shop markers  
- **Depends on:** U01, C05 atlas stub (or flat colour fallback)  
- **Parallel-safe:** with G* after HUD shell exists

### WP-U07 — Map plot/shop side panel
- **Docs:** MAP_UI.md, PLOTS.md, SHOPS_AND_UPGRADES.md  
- **Done when:** click plot/POI → stats + Buy/Lease actions wired  
- **Depends on:** U06, G07/G08
- **Docs:** multiplayer/UX · **Parallel-safe:** with U02

---

## Tier 2 — A★ gameplay

### WP-G01 — New Game spawn (house + lawnmower)
- **Docs:** FARMING_SIM_LOOP, PHYSICS  
- **Depends on:** E06, C02, U01  
- **Done when:** drive free lawnmower on grass

### WP-G02 — Cut leave-world · **Depends on:** G01, E09, P01

### WP-G03 — Piles + tank liters + collect
- **Docs:** PHYSICS, FARMING_SIM_LOOP (liters UI)  
- **Done when:** piles + capacity liters update

### WP-G04 — Bunker silo dump + visual fill + £3000 objective
- **Docs:** FARMING_SIM_LOOP (80% field objective → **£3000 once**), WORLD_AND_SAVES  
- **Done when:** visual fill updates; dump counts toward objective; reward pays once and persists in save  
- **Parallel-safe:** after G03

### WP-G05 — Unlock / lease rake-collector attachment
- **Docs:** FARMING_SIM_LOOP, SHOPS_AND_UPGRADES  
- **Done when:** attachable; cut+collect into liters; lease stub acceptable before full shop  
- **Parallel-safe:** after G04 or parallel with shop UI stub

### WP-G06 — A★ SP acceptance
- **Done when:** house→mow→(piles|tank)→silo fill→**£3000 @ ≥80%**→save→continue

### WP-G07 — Plot ownership + purchase
- **Docs:** PLOTS.md, MAP_UI.md  
- **Done when:** for-sale plots purchasable; wallet debit; save deltas; map colours update  
- **Depends on:** G04 (wallet), U06, C02 plot data  
- **Parallel-safe:** with V* / N* after wallet exists

### WP-G08 — Vehicle + attachment store flows
- **Docs:** SHOPS_AND_UPGRADES.md  
- **Done when:** lease/buy from POIs; spawn on apron; catalog config-driven  
- **Depends on:** G05 stub, U06 markers  
- **Parallel-safe:** with G07

### WP-G09 — Mechanic config-only upgrades
- **Docs:** SHOPS_AND_UPGRADES.md  
- **Done when:** install speed/torque/fuel_capacity/efficiency (and collector liters); no mesh change; persist on instance  
- **Depends on:** G08  
- **Parallel-safe:** Stage 4

---

## Tier 2/3 — Physics

### WP-P01 — Debris CPU leave-world settle → piles  
### WP-P02 — GPU flight plans  
### WP-P03 — Mass-cut → piles (not inventory-primary)  
**Docs:** PHYSICS, PERFORMANCE · **Parallel-safe:** P02∥P03 after P01

---

## Tier 2b — Multiplayer (**parallel to late Stage 2**)

Docs lane: `docs/multiplayer/{PROTOCOL,PACKET_DESIGN,SECURITY,ARCHITECTURE,UX}.md`

### WP-N01 — Framing + Python Hello (cleartext)
- **Docs:** PACKET_DESIGN, PROTOCOL, `server/README.md`  
- **Scope:** TCP :43933, magic `VXMP`, LE frames, max sizes, Hello/Ack/Reject, username validate, max 4  
- **Done when:** two clients/netcats complete Hello; oversized frame rejected  
- **Parallel-safe:** **yes with all WP-E\***  

### WP-N01b — Session crypto handshake
- **Docs:** SECURITY (X25519 + ChaCha20-Poly1305 + seq replay)  
- **Depends on:** N01  
- **Done when:** CryptoReady; encrypted Ping works; replayed seq dropped  
- **Parallel-safe:** with E* / C*

### WP-N02 — Session relay (HostAnnounce / SessionInfo / peers)
- **Depends on:** N01b  
- **Done when:** host+1 peer listed encrypted  
- **Parallel-safe:** with E* / G* until world sync

### WP-N03 — Rust client net module
- **Docs:** PROTOCOL, PACKET_DESIGN, SECURITY  
- **Depends on:** U01, N01b  
- **Done when:** connect API; peer cannot inject world ops  
- **Parallel-safe:** with G* if feature-flagged

### WP-N04 — Chunked delta transfer + integrity
- **Docs:** PACKET_DESIGN Transfer*, SECURITY hashes  
- **Depends on:** N03, U03  
- **Scope:** TransferOffer/Chunk/Ack/Resume; zstd; BLAKE3 per-chunk + whole; backpressure; apply only after verify  
- **Done when:** join applies stock+delta; corrupt chunk detected; mid-disconnect resume path stubbed  
- **Parallel-safe:** after U03 delta format stable

### WP-N05 — Live DeltaLive + EntitySnapshot
- **Depends on:** N04, G01  
- **Done when:** 2 clients see shared piles/silo credit under host auth  
- **Parallel-safe:** with V* carefully

### WP-N06 — Multiplayer menu UX
- **Docs:** UX.md  
- **Depends on:** U05, N03  
- **Done when:** Host/Join; port 43933 default

### WP-N07 — Failure modes / abuse hardening
- **Depends on:** N04, N05  
- **Done when:** host leave ends session; flood/rate-limit; hash fail kicks; documented residual host-cheat  
- **Parallel-safe:** N/A integration

---

## Tier 3 — Vehicles depth

### WP-V01 — Lawnmower drive feel / collision  
### WP-V02 — Rake/collector implement depth  
### WP-V03 — (parked) deeper FS machines — after G06

---

## Tier 4–5

### WP-G10 skills  
### WP-G11 — (absorbed) field parcels → see **WP-G07** / PLOTS.md  
### WP-G12 one crop · WP-G13 seasons  
### WP-G14 fertilize/limestone — **PARKED**

### WP-C04 — Roads + campus + store voxel shells on `homestead_01`
- **Docs:** WORLD_AND_SAVES, SHOPS_AND_UPGRADES, ART_DIRECTION  
- **Done when:** asphalt spine, dirt tracks, house/barn/sheds/silo/stores present as stock  

### WP-C05 — Map atlas bake
- **Docs:** MAP_UI.md  
- **Done when:** top-down atlas for **1280²** feeds minimap/full map (align to map-v1)  

### WP-C02 note — plot polygons
Author ~10/15/4–5/3 tiers; use [art/MAP_IMAGE_GEN_PROMPT.md](art/MAP_IMAGE_GEN_PROMPT.md).

---

## Suggested first parallel wave after WP-D01

```
WP-E01 ─── WP-E02 ─── WP-E03
   └────── WP-E04 ─── WP-E05 ─── WP-E06 ─── E07/E08/E09/E10
WP-C01, WP-C02 (map)
WP-N01 ─── WP-N01b ─── WP-N02   ← server lane (crypto), no engine wait
WP-T01
```

Then: U01 + G01 + N03/N04/N06 when menus + saves exist.
