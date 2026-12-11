# Work packages

Bite-sized packages for later agents. Claim one at a time per [CONTRIBUTING.md](../CONTRIBUTING.md). Respect **Depends on**; packages marked **parallel-safe** may run beside siblings if deps are met.

Legend: **WP-D** docs · **WP-E** engine · **WP-T** tools · **WP-C** content · **WP-U** UX/shell · **WP-G** gameplay/sim · **WP-P** physics/debris · **WP-V** vehicles

---

## Tier 0 — Foundation (docs)

### WP-D01 — Stage 0 docs acceptance
- **Scope:** User/reviewer accepts VISION, ROADMAP, architecture, UX, work packages; resolves open questions listed in the Stage 0 PR.
- **Depends on:** This docs PR merged or explicitly approved for implementation kickoff.
- **Inputs:** All files under `docs/`.
- **Outputs:** Decision notes (open questions answered) in a short follow-up docs commit if needed.
- **Done when:** Open questions have answers or deferred tickets; Stage 1 packages unblocked.
- **Parallel-safe:** N/A (gate).

---

## Tier 1 — Engine vertical slice

### WP-E01 — Project skeleton (engine crate)
- **Scope:** Create `engine` build skeleton only (no renderer yet): module layout matching REPO_LAYOUT, logging, unit-test harness.
- **Depends on:** WP-D01.
- **Inputs:** `docs/architecture/REPO_LAYOUT.md`, `engine/README.md`.
- **Outputs:** Compilable empty `engine` package; CI stub optional.
- **Done when:** `engine` builds empty lib; README updated with build command.
- **Parallel-safe:** With WP-T01, WP-C01, WP-U01.

### WP-E02 — Brick storage + edits
- **Scope:** CPU sparse brick map, 16³ payloads (dense local palette), set/get cube, dirty revisions, empty-brick GC.
- **Depends on:** WP-E01.
- **Inputs:** `docs/architecture/DATA.md`, `ENGINE.md`.
- **Outputs:** Brick API + tests for encode/decode roundtrip.
- **Done when:** Tests cover air omission, local palette, dirty flag; no GPU yet.
- **Parallel-safe:** With WP-E01 siblings that do not touch bricks.

### WP-E03 — Height map build
- **Scope:** Build/maintain max-Y height map from bricks; incremental update on edits.
- **Depends on:** WP-E02.
- **Inputs:** ENGINE.md height-map skip section.
- **Outputs:** HeightMap type + tests.
- **Done when:** Random fill + dig updates match brute-force max Y.
- **Parallel-safe:** With WP-E05 once E02 exists (coord on API).

### WP-E04 — Window + GPU device
- **Scope:** Window, device/swapchain, clear colour, frame loop timing HUD stub.
- **Depends on:** WP-E01.
- **Inputs:** ENGINE.md Stage 1 lighting minimum (clear/sky only OK).
- **Outputs:** Runnable engine example `brick_clear`.
- **Done when:** Window presents at stable refresh; exit clean.
- **Parallel-safe:** With WP-E02, WP-E03.

### WP-E05 — Brick GPU upload
- **Scope:** Page table + brick buffer upload; dirty-set budget per frame.
- **Depends on:** WP-E02, WP-E04.
- **Inputs:** ENGINE.md GPU upload strategy.
- **Outputs:** Upload path + debug count of bricks resident.
- **Done when:** Editing CPU bricks reflects in GPU-resident set within N frames.
- **Parallel-safe:** No (owns upload).

### WP-E06 — Primary ray marcher
- **Scope:** Camera brick/cube DDA; shade Lambert + palette; distance fog.
- **Depends on:** WP-E05.
- **Inputs:** ENGINE.md ray section; BLOCKS palette.
- **Outputs:** First-person fly camera through a test brick volume.
- **Done when:** Hits match CPU reference ray for sample pixels (test).
- **Parallel-safe:** No.

### WP-E07 — Height-map / empty-brick skips
- **Scope:** Wire skips into marcher; benchmark vs off.
- **Depends on:** WP-E03, WP-E06.
- **Inputs:** ENGINE.md acceleration.
- **Outputs:** Toggle + benchmark numbers in doc comment or `docs/` note.
- **Done when:** Sky-heavy camera shows measurable speedup.
- **Parallel-safe:** No.

### WP-E08 — LOD ring 1
- **Scope:** One coarser ring (2×) with hysteresis; debug tint.
- **Depends on:** WP-E06.
- **Inputs:** ENGINE.md LOD rings.
- **Outputs:** LOD bias setting stub; visual ring boundary.
- **Done when:** Far cubes show 2× representation; near stays 1×.
- **Parallel-safe:** With WP-E07 after E06.

### WP-E09 — Entity cube render path
- **Scope:** Render N flying single-cube entities separate from world bricks.
- **Depends on:** WP-E06.
- **Inputs:** ENGINE.md entity vs world.
- **Outputs:** Instance buffer path; debug spawn.
- **Done when:** 1k cubes animate without stomping world buffer.
- **Parallel-safe:** With WP-E07/E08.

---

## Tier 1b — Tools & content (parallel with engine)

### WP-T01 — Voxelize tool stub
- **Scope:** CLI stub under `tools/` that reads a trivial JSON voxel list and writes `.vmodel` v1.
- **Depends on:** WP-D01.
- **Inputs:** DATA.md model format.
- **Outputs:** Tool README with usage; sample under `assets/models/` (tiny text fixture OK).
- **Done when:** Roundtrip fixture test green.
- **Parallel-safe:** Yes with all WP-E*.

### WP-T02 — Blender export notes / script stub
- **Scope:** Document operator steps; optional Python stub that exports cube centres (no binary `.blend` required).
- **Depends on:** WP-T01.
- **Inputs:** `tools/blender/README.md`, DATA.md pipeline.
- **Outputs:** Script stub + docs.
- **Done when:** Another agent can export a 8³ prop following the README.
- **Parallel-safe:** Yes.

### WP-C01 — Blocks table export
- **Scope:** Generate machine-readable `blocks` table from [content/BLOCKS.md](content/BLOCKS.md) (toml/json).
- **Depends on:** WP-D01.
- **Inputs:** BLOCKS.md, DATA.md.
- **Outputs:** Content file path agreed in REPO_LAYOUT; lint that IDs unique.
- **Done when:** Engine/game can parse table (consumer may be stub).
- **Parallel-safe:** Yes.

### WP-C02 — Starter heightmap / scrub plot (data only)
- **Scope:** Author a small starter region description (noise params or baked sparse bricks as text fixture).
- **Depends on:** WP-C01, WP-E02 (for format).
- **Inputs:** FARMING_SIM_LOOP.md tutorial plot needs.
- **Outputs:** Fixture loadable by engine tests / future game.
- **Done when:** Plot contains dirt, grass, scrub, depot pad markers.
- **Parallel-safe:** With WP-E04+.

---

## Tier 2 — UX shell & saves

### WP-U01 — Game crate + app entry
- **Scope:** `game` binary depends on `engine`; shows Main Menu placeholder UI (text/immediate mode OK).
- **Depends on:** WP-E04.
- **Inputs:** MENUS_AND_FLOW.md.
- **Outputs:** Runnable `game` with menu stub states.
- **Done when:** Can navigate New/Settings/Quit stubs without world.
- **Parallel-safe:** With WP-E05+ if using only E04 APIs.

### WP-U02 — Settings store
- **Scope:** `settings.json` load/save; Video/Audio/Gameplay categories wired to stubs.
- **Depends on:** WP-U01.
- **Inputs:** MENUS_AND_FLOW.md settings table.
- **Outputs:** Persistent settings across runs.
- **Done when:** Change volume, restart, value persists.
- **Parallel-safe:** With WP-U03.

### WP-U03 — Save / load slot I/O
- **Scope:** Implement slot dirs, `meta.json`, atomic write, Continue vs Load listing.
- **Depends on:** WP-U01; world serialize needs WP-E02 (+ game world wrapper).
- **Inputs:** SAVES.md.
- **Outputs:** Save/load API; corrupt-slot handling.
- **Done when:** Roundtrip meta+player+empty world; Continue hidden when empty.
- **Parallel-safe:** Partially — coordinate world blob with WP-G01.

### WP-U04 — Pause overlay
- **Scope:** ESC pause with Continue / Save / Options / Quit to Main Menu + unsaved confirm.
- **Depends on:** WP-U02, WP-U03, in-world enter from WP-G01.
- **Inputs:** MENUS_AND_FLOW.md.
- **Outputs:** Overlay states stacked correctly.
- **Done when:** Flow matches docs; Quit unloads to Main Menu.
- **Parallel-safe:** No once in-world exists.

---

## Tier 2 — Farm loop

### WP-G01 — Enter world from New Game
- **Scope:** New Game loads starter fixture; spawn player capsule; basic walk.
- **Depends on:** WP-E06, WP-C02, WP-U01.
- **Inputs:** PHYSICS.md player; FARMING_SIM_LOOP.md.
- **Outputs:** In-world state machine.
- **Done when:** New Game → walk on dirt; ESC returns via WP-U04 when ready.
- **Parallel-safe:** No with competing world owners.

### WP-G02 — Cut tool + debris spawn
- **Scope:** Primary action cuts CUTTABLE cubes; spawns debris entities.
- **Depends on:** WP-G01, WP-E09, WP-P01.
- **Inputs:** PHYSICS.md cutting; BLOCKS flags.
- **Outputs:** CutQuery usage in game.
- **Done when:** Scrub removed; debris visible.
- **Parallel-safe:** No.

### WP-G03 — Gather + inventory
- **Scope:** Magnet gather into stacks; capacity limit; HUD counts.
- **Depends on:** WP-G02.
- **Inputs:** FARMING_SIM_LOOP.md.
- **Outputs:** Inventory in player save blob.
- **Done when:** Gather empties debris into inventory; full blocks gather.
- **Parallel-safe:** No.

### WP-G04 — Depot sell + currency
- **Scope:** Depot volume UI; sell gatherables; wallet.
- **Depends on:** WP-G03, WP-C01 prices.
- **Inputs:** FARMING_SIM_LOOP.md; BLOCKS sell column.
- **Outputs:** Currency in save.
- **Done when:** Sell increases wallet; stacks decrease.
- **Parallel-safe:** With WP-U04.

### WP-G05 — Buy basic tractor unlock
- **Scope:** Catalog entry; purchase spawns tractor pad entity (static OK if WP-V01 not done).
- **Depends on:** WP-G04.
- **Inputs:** FARMING_SIM_LOOP.md buy step.
- **Outputs:** `has_tractor` flag + spawn.
- **Done when:** Afford → buy → flag set; cannot double-buy.
- **Parallel-safe:** No.

### WP-G06 — Stage 2 loop acceptance
- **Scope:** Checklist pass of Stage 2 exit criteria; fix glue gaps.
- **Depends on:** WP-G05, WP-U04, WP-U03.
- **Inputs:** ROADMAP Stage 2.
- **Outputs:** Short test notes / checklist in PR.
- **Done when:** New → cut → gather → sell → buy → save → continue works.
- **Parallel-safe:** N/A (integration).

---

## Tier 2/3 — Physics & debris

### WP-P01 — Debris CPU integration
- **Scope:** Flying cubes collide vs world; settle stamp / neighbour resolve.
- **Depends on:** WP-E02, WP-E09.
- **Inputs:** PHYSICS.md debris.
- **Outputs:** Debris world module (engine or game — prefer engine query + game policy).
- **Done when:** Ballistic cube comes to rest and re-enters brick.
- **Parallel-safe:** With WP-G01 before cut wires in.

### WP-P02 — Crowd GPU-planned flight
- **Scope:** When count ≥ threshold, switch to compute planned trajectories.
- **Depends on:** WP-P01, WP-E05.
- **Inputs:** PHYSICS.md tiers; ENGINE.md crowd threshold.
- **Outputs:** Mode switch + visual acceptable chaos.
- **Done when:** 8k cut does not tank CPU integrate path.
- **Parallel-safe:** After P01.

### WP-P03 — Mass-cut fallback
- **Scope:** Cap entities; inventory credit / pile stamp policy.
- **Depends on:** WP-P01, WP-G03.
- **Inputs:** PHYSICS.md mass-cut; open question resolution.
- **Outputs:** Policy + tests.
- **Done when:** Huge cut respects frame budget and resources accounted.
- **Parallel-safe:** With WP-P02.

---

## Tier 3 — Vehicles

### WP-V01 — Driveable tractor
- **Scope:** Mount/dismount; simple move; collision vs voxels.
- **Depends on:** WP-G05, WP-E06.
- **Inputs:** PHYSICS.md vehicles.
- **Outputs:** Tractor controller.
- **Done when:** Drive across starter plot without tunneling.
- **Parallel-safe:** With WP-G06 polish.

### WP-V02 — First implement (cutter or trailer)
- **Scope:** Hitch; cut volume or cargo capacity.
- **Depends on:** WP-V01, WP-P03.
- **Inputs:** ROADMAP Stage 3.
- **Outputs:** One implement usable in loop.
- **Done when:** Stage 3 exit criteria for implement met.
- **Parallel-safe:** No.

---

## Tier 4–5 — Economy, skills, fields (sketches)

### WP-G10 — Skills track stub
- **Depends on:** WP-G06. **Done when:** One skill changes gather radius. **Parallel-safe:** With WP-V*.

### WP-G11 — Field parcels + tilled soil
- **Depends on:** WP-G06, WP-C01. **Done when:** Marked field can be tilled to `soil_tilled`.

### WP-G12 — One crop growth chain
- **Depends on:** WP-G11, WP-T01. **Done when:** Plant → grow stages → harvest ripe wheat cubes.

### WP-G13 — Season clock
- **Depends on:** WP-G12. **Done when:** Season changes growth rate + sky tint.

---

## Suggested first claims after WP-D01

1. WP-E01 + WP-C01 + WP-T01 (parallel)
2. WP-E02 → WP-E03 and WP-E04 → WP-E05 → WP-E06
3. WP-U01 beside WP-E05+
4. WP-G01 once E06 + C02 ready

Do not start Tier 3+ until Stage 2 acceptance (WP-G06) unless explicitly reprioritized.
