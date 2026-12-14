# User requirements (durable voice)

**Purpose:** Survive chat summarization. Agents must treat this as the owner’s stated needs. If this file and a doc disagree on a **LOCKED** item, fix the doc — do not quietly reinterpret the user.

**Source:** Owner prefs + Stage 0 locks captured 2026-12-11 (Europe/London). Update when the owner corrects you; never invent preferences.

---

## Product intent (in the owner’s words / gist)

- Build a **broad farming-sim style game** on a **custom cube-first voxel engine**, delivered in **stages**.
- **Design and documentation first** — Stage 0 docs are on `main`; Stage 1 coding follows [STAGE1_ASTAR_HANDOFF.md](STAGE1_ASTAR_HANDOFF.md) / [../docs/STAGE1_VERTICAL_SLICE.md](../docs/STAGE1_VERTICAL_SLICE.md) when owner starts implementation.
- Prefer **work packages** later agents can own independently that **stack**: foundation → engine → content → sim systems.
- Keep an **`AI/` cache** (changelog, handoff, decisions, notes, **this file**) so agents stay aligned across sessions.
- Local Windows workflow: **`pull_latest.bat`** + **`build_release.bat`** once the play PC has the toolchain.

## Fantasy & early UX

- Early UX: **launcher** (in-process splash, not a separate process), **Main Menu** (New / Continue / Load / Settings), **ESC pause** overlay.
- **UI language: English** for now.
- **Player scale: realistic.**
- Multi-threaded from day one; **NVIDIA GPU** from day one with **rich graphics settings**.
- **A★ intro:** spawn at **house + grass field**, free **low-tier lawnmower**, **rake/collector** attachment with **liter** capacity, dump at **bunker silo**. *(Amended 2026-12-14: starter **tractor + mower head**, grass collector + trailer, **sell per litre** — see "Story & economy decisions" below.)*
- Silo objective: **visual fill**; at **≥80%** of the **field objective** dumped → **one-shot £3000**; **lease** gear early, **buy** later (FS-like). *(Amended 2026-12-14: one-shot replaced by the **sell economy** + £250 first-delivery bonus.)*
- Broader **FS 25/26**-style field pipeline is a long-term goal, but **stage scope stays a lean A★ loop first**: harvest → piles → collect → sell/credit → unlock machines.
- **Mass-cut surplus** stays mainly as **ground piles** (FS-style), not inventory-primary.

## Story & economy decisions (owner, 2026-12-14)

Canonical contract: [`docs/gameplay/STORY_AND_PROGRESSION.md`](../docs/gameplay/STORY_AND_PROGRESSION.md). Owner's calls:

- **Reward model = sell economy.** Grass/wheat sell **per litre** at the depot; the one-shot £3000 is dropped; keep a one-time **first-delivery bonus** (default £250).
- **Starter fields enlarged to ~0.2 ha** (the documented 0.15–0.4 ha beginner tier) — the current ~148 m² test-farm fields are stand-ins; map regeneration needed.
- **Leasable starter harvester** (~£12k buy / ~£2.4k lease upfront) — "own or rent" kept.
- **FS-style lease:** ~20% of buy price upfront + ~1.5%/game-day, returnable anytime.
- **Quest chain** (owner's words, honoured): alpha welcome dialog ("in development / ALPHA testing") with OK → get in tractor + attach mower head from barn → mow grandpa's first field (free plot) → mow second owned field (95% = complete) → return attachment → lease grass collector + grass trailer → collect grass, empty into trailer until full → haul to silo/depot, **sell for money** → repeat → rent trailer, buy full trailer of wheat seeds → lease/buy plough, plough both fields (**independent per-field progress**) → sow with seed drill → fertilize 2nd field (buy solid fertilizer, drive trailer near field, refill fertilizer sprayer from trailer) → wait for growth → harvester with 5 m cutter (spins at front, own storage, nozzle/straw to open/close and dump into trailer — "all like farming simulator") → harvest and sell.
- **Endgame = open-ended sandbox** with loose guidance (buy bigger plots, own as many as you can; business/farm/harvest management). No hard win.
- **Grandpa = ambient NPC** near the house; no forced interaction. Quests progress **automatically in a quest HUD** and dismiss on completion, loading the next.
- **Fuel realistic:** full tank ≈ **40 min** runtime on a good tractor, **≈ 30 min** on the free starter tractor; fuel tank capacity + fuel efficiency upgrades affect burn.
- **Grass regrows:** mowing doesn't destroy roots — regrows after a couple of days, except in winter; re-growable until ploughed/harrowed for the next crop.
- **Time-skip** works like Farming Simulator (sleep / fast-forward).
- **Multiplayer = joint coop:** shared quest-progression state + shared wallet; any coop player can contribute and complete quests.
- **Harvester naming:** real machine names — the wheat machine is a **harvester** (combine); "cultivator" stays a tillage tool.
- Exact fertilizer/seed amounts: **owner will tweak later** — placeholders acceptable.

## Art look (**LOCKED** — owner refs 2026-12-11)

Canonical analysis: [`docs/art/ART_DIRECTION.md`](../docs/art/ART_DIRECTION.md). Ref stills: [`docs/art/refs/`](../docs/art/refs/) (Project store originals under `media/art-refs/` stay intact).

- **Inch-scale** voxels; **dense** cuttable wheat / flowers / pumpkins (carpet density).
- **Golden-hour** warmth: long shadows, volumetric warm haze (`#D6C78F` class), optional godrays.
- Palette: saturated **golds / greens / reds**; cream **house** + brown **barn** + **red tractor**; dirt double-tracks.
- Cameras: aerial scout, immersive crop, **third-person tractor**, first-person path.
- Dense foliage is a **perf stress case** — leave-world cuts, cascade shadows, haze LOD (not per-frame brick rewrites).

## Engine & hardware

- Stack: **Rust + wgpu**, custom cube-first (not Unity/Unreal/Bevy-as-product).
- Brick / LOD visual quality should match the **reference video author’s layout**; brick size follows that approach → **LOCKED 8³**.
- Reference play target: **RTX 3060 Laptop 6 GB** + **Ryzen 5600H**; game **RAM working set 10–24 GB** (machine may have 64 GB — that is headroom for IDE/agents, not a license to bloat).
- Cost driver = **ray steps** + **edit/GPU sync**, not total cube count.
- Never animate debris by rewriting world bricks every frame (**leave-world** debris → piles / GPU flight plans).
- Shadows default: **cascaded heightfield / brick-mip** (not uncapped grass shadow rays).
- **Perf overlay (owner, 2026-12-11):** “see FPS, low avg., high avg. metrics, GPU Usage %, Cpu usage %, RAM Usage MB (%) and stuff in a little overlay panel that should be toggled off or on (on by default) with pressing F3.” Used to judge every build on the 3060 laptop. Wrong/misleading numbers are worse than missing ones (`n/a` when a source is absent). Canonical crate: `engine/crates/voxel-perf-hud`.

## World & saves

- Saves **reference a stock map** and store **player deltas only**; **never duplicate** stock maps per save.
- One Stage 2 map: **`homestead_01`**, default envelope **1280 × 1280 m** (map-v1 ~2× prior 640 plan).
- **Primary layout image:** `docs/art/refs/07-homestead-map-v1.png`.
- Capacity UI = **liters** first (kg optional later via settings).
- **Bunker / collection:** grass bunker silos + wheat/beet/other hubs on asphalt.
- **Map UI:** realtime minimap + full map on **`M`**; FoW **off**; map art: **no** fences, labels/ha, vehicles, or bottom legend.
- **Plots:** purchasable irregular fields; price by **size** and **rectangularity**; ~10 / ~15 / ~4–5 / ~3; sheds on some mid + all large (in purchase); compact SE starter (house + one barn).
- **Terrain:** smooth hills/dips; flat starter fields; no cliffs/holes.
- **Shops:** vehicle store, attachment store, mechanic; lease early → buy later.
- **Upgrades:** config-only under-hood (speed, torque, fuel capacity, efficiency) — **no mesh change** in v1.

## Multiplayer

- Up to **4-player coop**.
- Main-menu **Host / Join**.
- Usernames **4–16 alphanumeric**.
- Usernames are **unique on a server**. Owner, 2026-12-11: "Usernames if they collide on the server reject the join and prompt the client to rename as that name in this server is already taken and "Disconnect" or "Change & Connect" will be the only available buttons that will attempt reconnect with the new username". Not said by the owner, so still readings: collision ignores letter case (owner told); the accepted new name replaces the saved username. Spec: `docs/multiplayer/UX.md` "Name already taken".
- **Python** session server on port **43933**, **no auth** for now.
- Networking: **TCP only**.
- Host-authoritative; Python server is a **relay** in v1; **voxel truth stays on host Rust sim**.

## Process / agent expectations

- Agents update `AI/` when they make meaningful progress.
- Parallel lanes from `docs/WORK_PACKAGES.md` — do not collide ownership.
- Windows PC (DESKTOP-6D5VA75): clone at `D:\Programming\Voxel-Game`; Rust stable MSVC installed; bats smoke-tested on docs PR branch.

---

## Locked checklist (mirror of VISION — keep in sync)

| # | Lock |
|---|---|
| 1 | Brick **8³** |
| 2 | UI **English** |
| 3 | Mass-cut → **ground piles** |
| 4 | In-process splash; threads; NVIDIA settings |
| 5 | Realistic player scale |
| 6 | **Rust + wgpu** |
| 7 | Ref HW **3060 6GB + 5600H**; WS **10–24 GB** |
| 8 | A★ lawnmower / rake / bunker silo / liters |
| 9 | Map **`homestead_01` only** (Stage 2) |
| 10 | Shadows **cascades** default |
| 11 | MP ≤4, host-auth, Python **:43933**, no auth |
| 12 | Silo/depot visual fill; **sell economy** (per litre) + £250 first-delivery bonus (amended 2026-12-14; was £3000 once at ≥80%) |
| 13 | Net **TCP only** |
| 14 | Envelope **1280×1280 m** default |
| 15 | Lease early → buy later (document now) |
| 16 | Art: golden-hour dense pastoral; house+barn+red tractor — `docs/art/` |
| 17 | Minimap + full map **`M`**; FoW off v1 |
| 18 | Plots: size × rectangularity; tiers ~10/15/4–5/3; no fences; shed rules |
| 19 | Vehicle + attachment stores + mechanic; config-only upgrades |
| 20 | Layout ref map-v1; hills; collection hubs; map-art cleanliness |
| 21 | Story & progression: quest chain, sell economy, lease 20%+1.5%/day, ~0.2 ha starter fields, combine harvester, realistic fuel, shared coop quest state — `docs/gameplay/STORY_AND_PROGRESSION.md` |

## Still open (owner must confirm lead proposals)

See [CONCEPT_LEAD.md](CONCEPT_LEAD.md) §Proposed locks + art/plot open questions. Summarized:

1. Exact plot polygons / POI coords (use `docs/art/MAP_IMAGE_GEN_PROMPT.md`).  
2. Stage 2 field: green scrub vs early gold wheat carpet.  
3. Sunflower vs canola Stage 5 ID; trees as props vs world voxels.  
4. ~~Keep silo visual fill after £3000 vs reset~~ — moot 2026-12-14 (sell economy keeps the fill).  
5. Lease fee / £/m² placeholder balance pass (lease **model** locked 2026-12-14: 20% + 1.5%/day; numbers still placeholders).  
6. Trespass-cut on unowned plots (docs default: allow cut, no ownership).

---

## Anti-requirements (do not “helpfully” add)

- No full FS ferment / lime / cultivate chains in Stage 2.
- No UDP “just in case.”
- No second stock map until multi-map is unlocked.
- No separate launcher process.
- No inventing asset licenses or fake release binaries.
- No forcing PR merges; docs acceptance is WP-D01.
