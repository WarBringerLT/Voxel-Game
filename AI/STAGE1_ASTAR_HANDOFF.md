# Stage 1 → A★ handoff pack

> **Amended 2026-12-14:** the A★ reward changed — the one-shot **£3000** is replaced by
> the **sell economy** (per litre + £250 first-delivery bonus) and the starter is a
> **tractor + mower head**, not a free lawnmower. Current contract:
> [docs/gameplay/STORY_AND_PROGRESSION.md](../docs/gameplay/STORY_AND_PROGRESSION.md).
> £3000 mentions below are historical.

**Audience:** coding agents starting implementation after Stage 0 docs.  
**Status:** Docs gate cleared on `main` (PRs #1, #2, #4 merged). This pack is the **operating brief** — not a license to invent new locks.

**A★** = the farming onboarding fantasy (lawnmower → collector → bunker silo → £3000), **not** A* pathfinding.

---

## 0. Sixty-second brief

| Item | Fact |
|---|---|
| Stack | **Rust + wgpu**, custom cube-first — **not** Bevy/Unity/Unreal as product |
| Brick | **8³** |
| Ref HW | RTX **3060 6GB** + Ryzen **5600H**; RAM WS **10–24 GB** |
| Map | `homestead_01` **1280×1280 m**; layout ref `docs/art/refs/07-homestead-map-v1.png` |
| Stage 1 goal | Engine vertical slice → **WP-E11** 3060 acceptance |
| Stage 2 goal | **A★** SP loop (G01–G06) on that engine |
| Cost driver | **Ray steps** + edit/GPU sync — not total cube count |
| Forbidden | Per-frame brick rewrites for debris; shadow-ray default; duplicating stock maps in saves |

When torn between “more FS realism” and “ship the slice,” **choose the slice / A★**.

---

## 1. Read order (do this before coding)

1. [USER_REQUIREMENTS.md](USER_REQUIREMENTS.md) — owner voice  
2. [DECISIONS.md](DECISIONS.md) — D01–D26 checklist  
3. [../docs/VISION.md](../docs/VISION.md) · [../docs/ROADMAP.md](../docs/ROADMAP.md)  
4. [../docs/STAGE1_VERTICAL_SLICE.md](../docs/STAGE1_VERTICAL_SLICE.md) — Stage 1 contract (this pack’s sibling)  
5. [../docs/architecture/ENGINE.md](../docs/architecture/ENGINE.md) · [PERFORMANCE.md](../docs/architecture/PERFORMANCE.md) · [DATA.md](../docs/architecture/DATA.md)  
6. [../docs/gameplay/FARMING_SIM_LOOP.md](../docs/gameplay/FARMING_SIM_LOOP.md) — A★ (Stage 2; shape fixtures toward it)  
7. [../docs/art/ART_DIRECTION.md](../docs/art/ART_DIRECTION.md) + refs **01–07**  
8. [../docs/WORK_PACKAGES.md](../docs/WORK_PACKAGES.md) — claim a WP  
9. [HANDOFF.md](HANDOFF.md) — claim lane; avoid collisions  

Optional deep: PHYSICS, STREAMING, WORLD_AND_SAVES, SETTINGS, multiplayer/* (N* can parallel E* but not required for Stage 1 exit).

---

## 2. Stage boundary (critical)

| Stage | Ships | Does **not** ship |
|---|---|---|
| **1 — Engine** | wgpu window, 8³ bricks, marcher, skips, LOD, leave-world debris API, cascade shadows, 3060 HUD, loadable `homestead_01` **fixture** (can be reduced residency) | Full A★ economy, shop UI, plot purchase, MP join, dense full-map foliage at shipping quality |
| **2 — A★** | New Game → house → mow → piles/liters → bunker silo visual fill → **£3000 @ ≥80%** → delta save | Cultivate/sow/fertilize/lime/ferment; full plot market |
| **3+** | Map `M` polish, plot buy, stores, leases | — |

**Do not start WP-G\* until E06 + C02 + U01 exist.** Gameplay on an empty window wastes agents.

Stage 1 **may** stub splash→blank fly-cam; full Main Menu can land late Stage 1 / early Stage 2 (U01) — prefer early enough that C02 loads through a real entrypoint.

---

## 3. Stage 1 execution waves

Dependency waves (not calendar). Claim in HANDOFF.

```
Wave A (done on main)
  WP-E01  engine skeleton + wgpu NVIDIA path
  WP-C01  blocks table
  WP-N01  Python TCP hello
  WP-T01  voxelize stub
  CI      GitHub Actions

Walkable wave (owner "where's the game?" — ship before full Stage 1 exit)
  WP-E02  8³ bricks + edits
  WP-E04  window + threads + frame/input hooks
  WP-E12  F3 debug overlay (FPS / CPU / GPU / RAM)
  WP-E05  upload — **minimum** needed to show C06 bricks (full caps after)
  WP-E06  primary ray marcher (adds wgpu `wgsl`)
  WP-P00  player capsule + gravity + FP camera
  WP-C06  procedural walkable test map (not homestead_01)
  WP-I01  voxel_game integration (frames-and-exit + 3060 screenshots)

Shorter path to pixels: E02∥E04 first; E06 can show a fly-cam over C06 before P00 polish;
I01 is the integration gate. Real deps: E06 needs E02+E04+E05-min; P00 needs E02+E04;
I01 needs all of the above. Do **not** wait on E03/S01/C02/U01/E07–E10 for walkable.

Post-walkable Stage 1 exit spine
  WP-E03  height map
  WP-S01  chunk residency (stub OK)
  WP-E05  full budgeted upload
  WP-E07 / E08 / E09 / E10
  WP-C02  homestead_01 fixture
  WP-U01  splash → main menu shell (before G*)
  WP-E11  3060 acceptance scene  ← Stage 1 EXIT GATE
```

### Stage 1 exit criteria

On ref HW, default settings, 1080p:

1. Fly cam through `homestead_01` fixture with LOD + **cascades**.  
2. HUD: **primary ray steps**, dirty bricks, upload MB.  
3. **≥60 FPS** typical farm view **or** filed budget gaps with owners.  
4. `cargo build --release` works; `scripts/windows/build_release.bat` succeeds on play PC.

Durable copy: [../docs/STAGE1_VERTICAL_SLICE.md](../docs/STAGE1_VERTICAL_SLICE.md).

---

## 4. Fixture guidance (toward A★)

Even in Stage 1, author C02 so Stage 2 does not redo layout:

| Must exist in fixture | Why |
|---|---|
| Compact SE **house + one barn** | A★ spawn |
| Flat **grass/gold field objective** N of campus | Mow target |
| **Bunker silo** with dump apron | A★ dump |
| Lawnmower pad | Free starter vehicle (mesh can be placeholder) |
| Asphalt stub toward SW | Future stores (shells optional Stage 1) |
| Gentle height variation away from starter | Art / LOD; keep beginners flat |

**Primary image:** `docs/art/refs/07-homestead-map-v1.png`.  
Envelope: **1280×1280 m** — Stage 1 may **fully resident only a SE+N campus window** (e.g. 256–384 m) while streaming APIs stub; do not silently shrink the stock map id contract.

Dense carpet foliage: Stage 1 can use thinner grass for perf; Stage 2 raises density with leave-world cuts. Never animate cut via brick rewrite.

---

## 5. A★ acceptance preview (Stage 2 — do not implement yet)

```
New Game → house + field + free lawnmower
  → cut (leave-world → piles and/or tank liters)
  → rake/collector (stub unlock OK)
  → dump bunker silo → visual fill
  → ≥80% field objective dumped → £3000 once (persist reward_paid)
  → save deltas → Continue
```

Canonical: FARMING_SIM_LOOP.md. WPs: G01–G06, P01–P03, V01–V02, U03.

---

## 6. Hard anti-patterns

| Don’t | Do instead |
|---|---|
| Add Bevy/Unity “just to prototype” | Rust + wgpu per lock |
| Default shadow = per-stalk rays | Cascades (E10) |
| Rewrite world bricks every frame for debris | Leave-world → piles / GPU plans |
| Copy stock map into each save | Stock id + deltas |
| Start G* before marcher + fixture + menu shell | E06 + C02 + U01 first |
| Pull ferment/lime/plot shop into Stage 1 | ROADMAP deferrals |
| Invent UDP / auth | TCP :43933, no login auth |
| Fence every plot / burn ha labels into atlas | PLOTS + MAP_UI locks |

---

## 7. Lane ownership (paths)

| Lane | Paths | First WPs |
|---|---|---|
| Engine | `engine/` | E01–E11 |
| Game | `game/` | U01, later G*/V* |
| Content | `assets/` (+ content crates under `engine/crates/`) | C01–C02, C06 |
| Server | `server/` | N01+ (parallel optional) |
| Tools | `tools/` | T01–T02 |
| Docs / AI | `docs/`, `AI/` | update CHANGELOG/HANDOFF each session |

`game` → `engine`. `engine` ↛ `game`. `server` ↛ voxel crates.

---

## 8. Windows play PC

- Clone: `D:\Programming\Voxel-Game`  
- Bats: `scripts\windows\pull_latest.bat`, `build_release.bat`  
- Until Cargo workspace exists, build bat **fails clearly** — keep that behaviour until E01 lands  
- After E01: bat must find release exe  

---

## 9. First PRs (suggested)

1. **E01** — Cargo workspace + wgpu NVIDIA device + README build (**done**; no window — present is **E04**)  
2. **C01** / **T01** / **N01** — done in parallel  
3. **E02 ∥ E04 ∥ E12** — bricks + window/threads + F3 overlay  
4. **E05-min + E06 + C06 + P00 → I01** — walkable test build (pixels + WASD)  
5. Then C02 / E07–E10 / U01 / E11 for Stage 1 exit  

One WP per PR when possible; note claim in HANDOFF.

---

## 10. Open owner items (do not block Stage 1)

- D20: keep silo fill after £3000 (lead: **keep**)  
- D21: lease / £/m² placeholders  
- D22: exact plot polygons traced from map-v1  

Engine work proceeds; economy numbers stay `economy_placeholder`.

---

## Related

[HANDOFF.md](HANDOFF.md) · [CONCEPT_LEAD.md](CONCEPT_LEAD.md) · [../docs/STAGE1_VERTICAL_SLICE.md](../docs/STAGE1_VERTICAL_SLICE.md) · [../docs/WORK_PACKAGES.md](../docs/WORK_PACKAGES.md)
