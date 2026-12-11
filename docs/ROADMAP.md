# Roadmap

Staged delivery from docs to a broad farming sim. Each stage lists **goals**, **exit criteria**, and **dependencies**. Do not start a stage’s implementation packages until its dependencies’ exit criteria are met (docs stages can run ahead as contracts).

```
Stage 0  Docs & contracts
   ↓
Stage 1  Engine vertical slice
   ↓
Stage 2  Farm loop (cut / gather / sell / buy tractor)
   ↓
Stage 3  Vehicles & implements
   ↓
Stage 4  Economy & skills
   ↓
Stage 5  Content depth (fields, seasons, crops)
   ↓
Stage 6  Polish & feel
```

---

## Stage 0 — Documentation and repo contracts

**Goals**

- Agree vision, layout, engine/data/physics contracts, UX flows, save format, and stacked work packages.
- Scaffold folders so later agents have ownership paths.

**Exit criteria**

- [ ] `docs/` complete enough that another agent can implement without re-deciding core contracts
- [ ] Root README states docs-only status and navigation
- [ ] Work packages listed with deps and “done when”
- [ ] Open design questions listed for user review

**Dependencies**

- None (this stage)

**Notes**

- No game/engine source. This PR is Stage 0.

---

## Stage 1 — Engine vertical slice

**Goals**

- Boot a windowed app from a future launcher entrypoint.
- Load a small brick world; ray-march cubes; camera fly/walk.
- One LOD ring transition visible; basic sky/fog; upload bricks to GPU.
- Place/remove a few palette blocks; prove entity-vs-world voxel split for a single flying cube.

**Exit criteria**

- [ ] Stable 60 Hz on a reference mid-range GPU for a ~256³ filled region with LOD (exact budget TBD in package WP-E04)
- [ ] Brick edit → GPU refresh path documented and working for dirty bricks
- [ ] Height-map skip accelerates empty sky rays in a benchmark scene
- [ ] No game economy yet — debug HUD allowed

**Dependencies**

- Stage 0 contracts accepted (especially ENGINE, DATA, REPO_LAYOUT)

---

## Stage 2 — Farm loop vertical slice

**Goals**

- Main menu: Settings, New Game, Continue (if saves), Load Save.
- In-world: cut soft blocks → debris → gather → sell at a depot → earn currency → buy a basic tractor unlock.
- ESC pause overlay: Continue, Save Game, Options, Quit to Main Menu.
- Persist/load one save slot end-to-end.

**Exit criteria**

- [ ] New → play → save → quit → continue restores position, inventory, currency, and world edits for the starter map
- [ ] Cut/gather/sell/buy path completable in under ~15 minutes by a new player on the tutorial plot
- [ ] Pause and main-menu flows match [ux/MENUS_AND_FLOW.md](ux/MENUS_AND_FLOW.md)

**Dependencies**

- Stage 1 exit criteria
- Save contract [ux/SAVES.md](ux/SAVES.md)
- Loop design [gameplay/FARMING_SIM_LOOP.md](gameplay/FARMING_SIM_LOOP.md)

---

## Stage 3 — Vehicles and implements

**Goals**

- Driveable tractor with simple chassis collision against voxel terrain.
- At least one implement (e.g. cutter or trailer) that modifies the world or carries cubes.
- Debris / mass-cut path when the implement removes many cubes in one sweep.

**Exit criteria**

- [ ] Tractor mounts/dismounts; controllable; does not tunnel through solid bricks
- [ ] Implement applies a defined cut volume and produces debris per PHYSICS contract
- [ ] Performance holds under “crowd debris” threshold with GPU-planned flight path engaged

**Dependencies**

- Stage 2
- [architecture/PHYSICS.md](architecture/PHYSICS.md)

---

## Stage 4 — Economy and skills

**Goals**

- Sell prices, buy catalog (fuel/tools/implements), and a simple skill track that gates tools or efficiency.
- Depot UI and wallet as first-class save fields.

**Exit criteria**

- [ ] At least 3 sellable materials with distinct prices
- [ ] Skill unlock changes a measurable gameplay number (e.g. cut radius or gather magnet)
- [ ] Economy state survives save/load

**Dependencies**

- Stage 2 (Stage 3 may proceed in parallel for vehicle feel, but economy UI can ship without all implements)

---

## Stage 5 — Content depth (fields, seasons, crops)

**Goals**

- Field parcels, soil state, plantable crops with growth stages as voxel models.
- Seasons as a staged sim clock affecting growth and visuals (fog/sky first; full FS weather later).

**Exit criteria**

- [ ] Player can prepare → plant → grow → harvest one crop type on a marked field
- [ ] Season change is visible and affects growth tick rate
- [ ] Crop voxels use the DATA pipeline (Blender → voxelize → palette indices)

**Dependencies**

- Stage 3–4 foundations
- [content/BLOCKS.md](content/BLOCKS.md) and DATA pipeline

---

## Stage 6 — Polish and feel

**Goals**

- Audio stubs replaced with real SFX (licenses recorded), menu/gamepad polish, tutorials, options completeness, profiling and LOD tuning.
- Content pass on starter map readability.

**Exit criteria**

- [ ] Settings categories from MENUS_AND_FLOW all wired
- [ ] No debug-only paths required for the Stage 2 loop
- [ ] Performance budgets revisited and documented

**Dependencies**

- Stages 2–5 feature-complete for the “vertical farm” fantasy

---

## Parallelism notes

- After Stage 0: content palette docs and tool pipeline packages can advance beside engine packages that do not need final art.
- After Stage 1: UX shell (menus) can proceed beside world gen for the starter plot.
- Vehicles (Stage 3) and economy (Stage 4) can partially overlap once save/inventory exist.

See [WORK_PACKAGES.md](WORK_PACKAGES.md) for the bite-sized breakdown.
