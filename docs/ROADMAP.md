# Roadmap

Spine: **A★ lawnmower → bunker silo** loop, then machines, then bounded FS depth. Coop packages can parallel engine after protocol exists.

```
Stage 0  Docs (locks, perf, streaming, deltas, MP, AI/)
   ↓
Stage 1  Engine vertical slice (Rust/wgpu, 3060 budgets)
   ↓
Stage 2  A★ SP loop + menus + delta saves
   ↓
Stage 2b Multiplayer vertical (≤4, host auth, :43933)  ← can overlap late Stage 2
   ↓
Stage 3  Vehicles / rake-collector depth
   ↓
Stage 4  Economy & skills
   ↓
Stage 5  First FS depth (one crop) — prep chain still parked
   ↓
Stage 6  Polish
```

## Locked decisions

See [VISION.md](VISION.md) table (bricks, English, piles, splash/threads, scale, **Rust+wgpu**, **RTX 3060 / 10–24 GB**, A★ lawnmower/silo, **one map**, cascade shadows, **4p host-auth MP**).

## Remaining opens

1. Authored `homestead_01` bounds inside envelope.  
2. Silo dump = instant currency vs stored silage (default instant).  
3. TCP vs UDP for first server prototype (default TCP).

---

## Stage 0 — Docs

**Exit:** Contracts + `AI/` cache + MP docs + work packages. **This PR.**

## Stage 1 — Engine slice

Rust+wgpu window; 8³ bricks; ray march; height skip; LOD ring; cascade shadow stub; leave-world entity cube; profiling HUD; thread stubs. Meet 3060 budgets on a stress scene or file gaps.

## Stage 2 — A★ single-player

Splash → menu; New Game on `homestead_01` (house + grass + free lawnmower + bunker silo); cut/piles/capacity liters; dump → currency; delta save/load; settings knobs.

## Stage 2b — Multiplayer vertical

Username gate; Host/Join :43933; Python server relay; host-auth deltas; 2–4 players on A★ field. Can start once PROTOCOL + host sim exist.

## Stage 3 — Machine depth

Rake/collector attachment; better cut/collect; streaming around vehicles; GPU plans under load.

## Stage 4 — Economy / skills

Catalog + one skill; still no fertilize/limestone requirement.

## Stage 5 — First FS depth

One crop chain; seasons light; **park** full cultivate/fertilize/limestone.

## Stage 6 — Polish

Auto-quality, audio licenses, MP robustness, map detail pass.

See [WORK_PACKAGES.md](WORK_PACKAGES.md).
