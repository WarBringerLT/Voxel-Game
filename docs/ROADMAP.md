# Roadmap

Spine: **A★ grass → mower → collector → bunker silo (£3000 @ 80%)**, then lease/buy machines, then bounded arable FS chains.

```
Stage 0   Docs (locks, research, Windows scripts, AI/)
Stage 1   Engine vertical slice (Rust/wgpu, 3060 budgets)
Stage 2   A★ SP + silo visual fill + £3000 one-shot + delta saves
Stage 2b  Multiplayer ≤4 (TCP :43933) — overlap late Stage 2
Stage 3   Lease-friendly shop + rake/collector depth
Stage 4   Economy/skills; buy vs lease
Stage 5   First arable slice (cultivate/sow/… carefully)
Stage 6   Polish; optional ferment/compact depth
```

## Locked decisions

See [VISION.md](VISION.md). Includes silo **£3000 @ ≥80%** one-shot, **TCP-only** net, **homestead_01** default envelope **320×320 m**.

## Remaining opens

1. Exact art placement of house / field / silo inside the 320 m envelope.  
2. Whether Stage 2 silo auto-clears stored liters after reward or keeps fill as trophy (default: **keep visual fill**, wallet already paid).  
3. Lease fee numbers (placeholder until balance pass).

---

## Stage 0 — Docs

Contracts, `docs/research/`, `scripts/windows/`, `AI/` cache. **This PR.**

## Stage 1 — Engine

Rust+wgpu; 8³; march; skips; LOD; cascade shadows; leave-world debris; profiling on 3060.

## Stage 2 — A★ single-player

`homestead_01`; free lawnmower; piles/liters; **bunker silo visual fill**; field objective; **£3000 once at ≥80% dumped**; settings; delta saves.

## Stage 2b — Multiplayer

TCP-only Python server :43933; host-auth; shared wallet/objective.

## Stage 3 — Machines / lease

Rake-collector depth; **lease** offerings before full purchase prices; streaming around vehicles.

## Stage 4 — Economy / skills

Buy vs lease clarity; skills; still **no** fertilize/lime requirement.

## Stage 5 — First arable FS slice

Introduce **cultivate → sow → (light fertilize?) → harvest** for **one** crop.  
**Lime / heavy fertilize / full silage ferment** remain optional follow-ons (see research note).

## Stage 6 — Polish

Auto-quality, audio licenses, map detail, MP robustness, optional bunker compact/ferment.

## Explicit deferrals

Do not schedule fertilize/lime/ferment into Stage 2 packages. See WP-G14 parked + [gameplay/FARMING_SIM_LOOP.md](gameplay/FARMING_SIM_LOOP.md).

[WORK_PACKAGES.md](WORK_PACKAGES.md) · [research/](research/)
