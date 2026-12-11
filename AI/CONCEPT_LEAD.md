# Concept lead — analysis & recommendations

**Author role:** Lead design pass for agents after Stage 0 docs.  
**Status:** Recommendations — promote to VISION locks only after owner ack.  
**Date:** 2026-12-11 (Europe/London)

This document is deliberately opinionated. It explores alternatives, picks defaults, and sequences Stage 1 so parallel agents do not thrash.

---

## 1. What we’re actually building

Not “Minecraft with tractors” and not “FS 25 in voxels.”

**The product wedge:** a **feelable cut → pile → collect → silo → money** loop on a **fine-voxel outdoor farm**, with graphics that look like the reference brick/LOD video **without** inheriting its performance sins.

Everything else (lease shop depth, arable chains, ferment, livestock) is **oxygen for later stages**, not the first playable breath.

### Why this wedge wins

| Alternative fantasy | Rejected because |
|---|---|
| Full FS day-one (plow/sow/fert/lime) | Scope explosion; A★ never ships; agents collide |
| Creative voxel sandbox first | Dilutes farming fantasy; piles/silo lose meaning |
| Bevy/Unity “faster MVP” | Owner locked **custom Rust+wgpu**; ownership & agent packages favor explicit contracts |
| Meshed chunks only (no rays) | Loses the video’s cube-identity look; different art pipeline |

---

## 2. Engine philosophy (non-negotiable implications)

1. **Profile ray steps + dirty uploads**, never “cube count” dashboards as the north star.  
2. **World bricks are settled truth**; flying matter is **entities / GPU plans**.  
3. **Piles are bulk crop truth**; trailers/tanks are temporary.  
4. **VRAM is the hard wall** (6 GB). RAM 10–24 GB is the soft wall.  
5. **Cascades by default** — ray-tap shadows are a settings flex, not the ship path.

### Brick 8³ — why we stay locked

| Size | Pros | Cons | Verdict |
|---|---|---|---|
| **8³** | Thin grass skips; 512-bit mask; dirty uploads small; matches video-style LOD | More brick keys than 16³ | **Ship** |
| 16³ | Fewer bricks | Empty space poisons skips; dirtier edits | Rejected |
| 32³ | Even fewer keys | Catastrophic for sparse grass / shadows | Rejected |

---

## 3. A★ economy — tighten the contract

### Silo vs field objective (two meters)

Agents keep mixing these. Keep them separate:

| Meter | Meaning | UI |
|---|---|---|
| **Silo visual fill** | `silo_stored / silo_capacity` | Mesh fill on bunker |
| **Field objective %** | `dumped_objective / objective_grass` | Tutorial progress toward 80% |

Silo can be huge or small relative to the field — **do not** bind £3000 to silo fill %. Bind it to **field objective dumped**.

### Lead default: any grass liters dumped count (Stage 2)

Provenance tracking (“only grass from parcel X”) is correct long-term but easy to get wrong. Stage 2 default already in FARMING_SIM_LOOP: **any grass dumped to silo counts**. Abuse is rare in SP; tighten in Stage 3 if needed.

### Proposed lock A — keep fill after reward

After £3000 fires, **keep silo visual fill** as a trophy / capacity state. Wallet already paid; clearing fill feels like punishment and forces weird empty/dump loops.

**Owner ack needed** → then add **D20** to DECISIONS + VISION (D19 is art direction, already locked).

### Proposed lock B — lease fee placeholders (not balance)

Until economy pass:

| Item | Lease upfront | Periodic (per in-game day) | Buy outright (later) |
|---|---|---|---|
| Rake/collector | **£400** | **£25** | **£2,200** |
| Mid mower (Stage 3) | **£1,200** | **£80** | **£7,500** |

These are **placeholders** for UI wiring — mark `economy_placeholder = true` in data.

### Proposed lock C — homestead layout sketch

Place props so streaming rings and photo mode have readable landmarks. Coordinates in **meters**, origin = map center, +Z north, +X east. Envelope **±320 m** (640×640 playable — updated from ±160 m / 320² once plot/shop density required it). Prefer image-gen orthographic refs in `docs/art/MAP_IMAGE_GEN_PROMPT.md` over the ASCII sketch below for authorship.

```
                    N (+Z)
                    
         [bunker silo]           x=−40..−10, z=+70..+95
              || dump apron
              
    [grass FIELD OBJECTIVE]      x=−90..+40, z=−20..+60
         (primary cuttable)

              [HOUSE]            x=+50..+75, z=−40..−15
              [mower pad]        x=+45, z=−10

                    S
```

- Field objective ≈ **130 × 80 m** grass parcel (author `objective_grass_liters` from cuttable solids).  
- Silo south face open toward field (horizontal bunker axis east–west).  
- House southeast — tutorial camera can see field + silo in one establishing shot.  
- Keep **≥40 m** clear ring at map edge for LOD horizon (no critical gameplay).

**Owner ack** → promote sketch into `assets/maps/README` + WP-C02 acceptance criteria.

---

## 4. Multiplayer — what to build first (and what not to)

| Build now (parallel) | Defer hard |
|---|---|
| WP-N01 TCP Hello/Ack + username | Host migration |
| Relay snapshots | Sim-on-server |
| One mower **per player** (default) | Interest management beyond host delta |
| Shared farm wallet | Auth / dedicated matchmaking |

**Why Python relay + host Rust sim:** lets WP-N* start **the same day** as WP-E01 without waiting for voxel formats. Do not “simplify” by putting brick authority in Python — that forks the truth forever.

**TCP-only:** owner lock. No stealth UDP for “latency.” If 3060 LAN coop feels fine on TCP, ship TCP.

---

## 5. Stage 1 critical path (lead sequence)

Docs acceptance (WP-D01) unblocks. Recommended **execution order** for the first coding wave:

```
Week-shaped waves (not calendar — dependency waves):

Wave A (parallel day-1)
  WP-E01  engine skeleton + wgpu NVIDIA path
  WP-C01  blocks table
  WP-N01  Python TCP hello
  WP-T01  voxelize stub

Wave B
  WP-E02  8³ bricks + edits
  WP-E04  window + threads
  WP-C02  homestead_01 fixture (layout per §3C)

Wave C
  WP-E03  height map
  WP-E05  budgeted GPU upload
  WP-S01  chunk residency

Wave D
  WP-E06  primary ray marcher
  WP-E07  skips + step heatmap
  WP-E08  LOD ring 1

Wave E
  WP-E09  leave-world debris
  WP-E10  cascade shadows default
  WP-E11  3060 acceptance scene  ← Stage 1 exit gate
```

**Do not start WP-G\* until E06 + C02 + U01 exist.** Gameplay on an empty window wastes agents.

### Stage 1 exit criteria (lead)

On ref HW, default settings, 1080p:

1. Fly cam through `homestead_01` stock (or fixture) with LOD + cascades.  
2. HUD shows **primary ray steps**, dirty bricks, upload MB.  
3. **≥60 FPS** typical farm view **or** filed budget gaps with owners.  
4. `cargo build --release` produces a real exe; `build_release.bat` succeeds.

---

## 6. Risk register (lead)

| Risk | Likelihood | Mitigation |
|---|---|---|
| Agents implement Bevy/Unity “just for prototype” | Med | USER_REQUIREMENTS + reject PRs |
| Shadow rays sneak back as default | Med | SETTINGS enum; E10 acceptance = Cascades default |
| Debris rewritten into bricks “temporarily” | High | PHYSICS forbidden list; E09 tests |
| Save duplicates stock map | Med | U03 acceptance: save ≪ stock bytes |
| MP peers mutate voxels | Med | N03: thin client; host-only edits |
| Scope creep ferment/lime in Stage 2 | High | ROADMAP deferrals; WP-G14 parked |
| 3060 VRAM blowout from warm residency | High | E05 caps; PERFORMANCE pool table |
| Docs PR unmerged → bats missing on main | Med | Windows handoff: stay on PR branch until merge |

---

## 7. Ideas explored — parked (good, not now)

| Idea | Why parked |
|---|---|
| Soft-body grass blades | Cost; piles + brick grass enough for A★ |
| Dedicated physics engine (Rapier full scene) | Capsule + OBB vs grid first |
| Multiple stock maps + New Game picker | One map lock |
| Separate launcher .exe | In-process splash lock |
| Steam networking / relay | Python :43933 enough for friends/LAN |
| Nanite-like mesh clusters | Wrong look; cube identity is the brand |
| Server-authoritative voxel DB | Host sim is the parallel-friendly path |

---

## 8. Agent operating rules (lead)

1. Read [USER_REQUIREMENTS.md](USER_REQUIREMENTS.md) + [DECISIONS.md](DECISIONS.md) before coding.  
2. Claim a WP in [HANDOFF.md](HANDOFF.md); don’t touch other lanes’ paths.  
3. Prefer **clear failure** (like `build_release.bat` exit 2) over fake success.  
4. When uncertain between “more FS realism” and “A★ ships,” **choose A★**.  
5. Update CHANGELOG + HANDOFF every meaningful session.

---

## 9. Immediate asks for the owner

Reply with ack/edits on:

1. **Keep silo fill after £3000?** (Lead: yes / keep)  
2. **Lease placeholders** in §3B OK to wire as `economy_placeholder`?  
3. **Homestead layout sketch** §3C OK as WP-C02 target, or redraw?

Once acked, promote to VISION + DECISIONS (**D20–D22**; D19 = art direction locked; D16–D18 = MP framing/crypto) in a tiny docs PR.
