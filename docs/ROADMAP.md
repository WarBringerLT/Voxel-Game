# Roadmap

Staged delivery. **A★ loop** (cut → piles → collect → sell → buy machine) is the spine; deep FS systems wait until A★ + vehicles are solid.

```
Stage 0  Docs & contracts (incl. perf / streaming / delta saves)
   ↓
Stage 1  Engine vertical slice (+ perf hooks, thread skeleton)
   ↓
Stage 2  A★ farm loop + menus + delta saves on stock map
   ↓
Stage 3  Vehicles & implements (accelerate A★)
   ↓
Stage 4  Economy & skills (still A★)
   ↓
Stage 5  First FS depth (fields / one crop / seasons) — not full prep chain
   ↓
Stage 6  Polish, auto-quality, content feel
```

---

## Locked decisions

See [VISION.md](VISION.md): 8³ bricks; English UI; piles-first mass-cut; in-process splash + threads + NVIDIA settings; realistic player scale. Stack recommendation: Rust/wgpu.

## Remaining open questions

1. Confirm Rust + wgpu for implementation.  
2. Reference GPU/resolution for FPS budgets.  
3. First post-tractor collect implement.  
4. Stage 2 stock map list/bounds.  
5. Default shadow technique.

---

## Stage 0 — Documentation and repo contracts

**Goals:** Vision, roadmap, engine/data/physics/**performance**/**streaming**/world-saves, UX (menus, saves, settings), A★ gameplay, work packages, folder scaffold.

**Exit criteria**

- [x] Core docs present (this PR)  
- [ ] User accepts locked decisions + remaining opens  
- [ ] Work packages cover perf/streaming/delta saves  

**Dependencies:** None.

---

## Stage 1 — Engine vertical slice

**Goals**

- In-process splash → clear screen / debug world (menu shell may be stub).  
- Multi-thread skeleton (render/sim/stream stubs).  
- 8³ bricks; ray march; height skip; one LOD ring; dirty upload budget.  
- Profiling HUD: ray steps, upload, debris mode.  
- Entity cube separate from world (leave-world proof).

**Exit criteria**

- [ ] ≥60 FPS on reference NVIDIA for agreed test scene with LOD  
- [ ] Ray-step heatmap available  
- [ ] Dirty upload capped; no per-frame full-world sync  
- [ ] Height-map skip shows measurable step reduction  

**Dependencies:** Stage 0 acceptance; ENGINE + PERFORMANCE.

---

## Stage 2 — A★ farm loop

**Goals**

- Main menu: Settings, New Game (**stock map pick**), Continue, Load Save.  
- Cut → piles → collect → sell → buy tractor.  
- ESC pause flows; delta save/load; force-settle on save.  
- Settings knobs wired to at least render distance / fog / volumes.

**Exit criteria**

- [ ] A★ completable on starter stock map in one sitting  
- [ ] Save size ≪ stock map; reload applies deltas  
- [ ] Continue / Load behave per MENUS + SAVES  

**Dependencies:** Stage 1; WORLD_AND_SAVES; FARMING_SIM_LOOP.

---

## Stage 3 — Vehicles & implements

**Goals:** Driveable tractor; cutter and/or collector; mass-cut → piles; GPU flight plans under crowd; streaming residency around vehicle.

**Exit criteria**

- [ ] No tunneling; implement cut batched  
- [ ] Large cut stays within FPS budget via GPU plans + piles  
- [ ] Collector empties piles into trailer capacity  

**Dependencies:** Stage 2; PHYSICS; PERFORMANCE crowd path; STREAMING hot rings.

---

## Stage 4 — Economy & skills

**Goals:** Richer prices/catalog; one skill affecting A★; still **no** fertilize/limestone requirement.

**Exit criteria:** 3+ sellables; skill changes a measurable collect/cut number; economy in deltas.

**Dependencies:** Stage 2 (can overlap late Stage 3).

---

## Stage 5 — First FS depth (bounded)

**Goals:** Field parcels; one crop chain; seasons as growth + sky. **Defer** full cultivate/fertilize/limestone chains to follow-on packages after this ships.

**Exit criteria:** Prepare (minimal) → plant → grow → harvest → piles → collect → sell for one crop.

**Dependencies:** Stage 3–4; content pipeline.

---

## Stage 6 — Polish

Settings completeness, auto-quality, audio licenses, tutorial feel, budget revisit.

---

## Parallelism

- After Stage 0: content + tool packages beside engine.  
- Perf/streaming packages stack onto Stage 1 foundation.  
- Deep FS packages **blocked** on A★ acceptance (Stage 2–3).

See [WORK_PACKAGES.md](WORK_PACKAGES.md).
