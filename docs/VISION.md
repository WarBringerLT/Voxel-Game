# Vision

## What it is

**Voxel-Game** is a broad **farming simulator** on a **custom cube-first** voxel engine we own — ~**one-inch** cubes, **8³** brick ray marching, LOD rings, leave-world debris, and ground piles as bulk crop truth. Plays solid in **single-player** and scales to **4-player coop**.

Tone: grounded rural competence. Early game is the **A★ lawnmower loop**; later game adds FS-like depth without requiring every FS 25/26 system on day one.

## A★ onboarding fantasy (**LOCKED**)

New game → spawn by a **house** beside a **decent grass field** → free slow **lawnmower** → cut grass into piles / capacity → later **rake/collector** attachment → dump at a **bunker silo** (flat concrete horizontal silo) → earn → unlock the next machine.

Capacity UI: **liters primary**, kg optional conversion. Deeper FS machines wait until this loop is solid — [gameplay/FARMING_SIM_LOOP.md](gameplay/FARMING_SIM_LOOP.md).

## Why a custom cube-first engine (Rust + wgpu)

| Need | Why we own the engine |
|---|---|
| Inch cubes + brick rays | Off-the-shelf engines fight this density |
| Leave-world debris + piles | Edit/sync must be designed in |
| LOD / streaming / delta saves | Farm scale without full-map copies |
| Agent-implementable contracts | Docs are the API; crates follow packages |

**Stack LOCKED: Rust + wgpu** (Vulkan), custom engine under `engine/`, game under `game/`, optional **Python** multiplayer server under `server/`. Agents implement against docs — not against reinvented architecture.

## Locked decisions (Stage 0)

| # | Decision | Status |
|---|---|---|
| 1 | Brick size **8³** | **LOCKED** |
| 2 | UI language **English** | **LOCKED** |
| 3 | Mass-cut surplus → **ground piles** | **LOCKED** |
| 4 | **In-process splash**; multi-threaded; NVIDIA day one; rich settings | **LOCKED** |
| 5 | Player scale **realistic** | **LOCKED** |
| 6 | Stack **Rust + wgpu** (custom engine) | **LOCKED** |
| 7 | Reference HW: **RTX 3060 6GB laptop + Ryzen 5600H + 64GB DDR4**; working set **10–24 GB RAM**; VRAM-conscious | **LOCKED** |
| 8 | A★: house spawn, free **lawnmower**, **rake/collector**, **bunker silo**, liters UI | **LOCKED** |
| 9 | **One** stock playable map for now (`homestead_01`) | **LOCKED** |
| 10 | Shadows: **cascaded heightfield/brick-mip maps** default; ray taps optional in Settings | **LOCKED** |
| 11 | Multiplayer: **≤4 coop**, host-authoritative v1, Python server **:43933**, no auth yet | **LOCKED** |

## Remaining true open questions

1. Exact **homestead_01** authored bounds within the documented size envelope (art pass).  
2. Whether bunker silo sell is instant currency vs stored silage tick (gameplay balance — default instant sell credit on dump for Stage 2).  
3. UDP vs TCP framing for the first Python server prototype (protocol allows either; default **TCP length-prefixed** for simplicity).

## Pillars

1. Cubes + piles are truth.  
2. A★ lawnmower loop first.  
3. Perf by **ray steps** and **edit sync** on the reference laptop.  
4. Stock map + **delta** saves (never full-map copies).  
5. Agent-stackable packages + **`AI/`** session cache.  
6. Coop is a first-class stage, not a bolt-on after ship.

## Non-goals (for now)

- Full FS 25/26 parity early  
- Auth / accounts / matchmaking  
- Host migration (v1 host-authoritative; host leave ends session)  
- Multi-map catalog  
- Film GI as a blocker  
- Separate launcher process  

## Related

- [ROADMAP.md](ROADMAP.md) · [architecture/PERFORMANCE.md](architecture/PERFORMANCE.md) · [multiplayer/README.md](multiplayer/README.md) · [../AI/README.md](../AI/README.md)
