# Story, progression & economy

**Status:** Owner-approved **2026-12-14** (build mode). This doc is the contract for the
game's story, quest chain, chapter pacing and placeholder economy. It **amends** the
locked A★ items in [VISION.md](../VISION.md) (lock 8/12: the one-shot £3000 is replaced
by a per-litre **sell economy**) and re-frames the deferred arable systems in
[FARMING_SIM_LOOP.md](FARMING_SIM_LOOP.md) as quest-driven chapter content.

Deep dives: [FARMING_SIM_LOOP.md](FARMING_SIM_LOOP.md) · [PLOTS.md](PLOTS.md) ·
[SHOPS_AND_UPGRADES.md](SHOPS_AND_UPGRADES.md) · [IMPLEMENTS.md](IMPLEMENTS.md) ·
[../architecture/CROPS_AND_SEASONS.md](../architecture/CROPS_AND_SEASONS.md) ·
[../architecture/GAME_TIME.md](../architecture/GAME_TIME.md) ·
[../research/FS_ECONOMY_AND_SILO.md](../research/FS_ECONOMY_AND_SILO.md).

---

## 1. The story

**Meta layer (out of story).** On first launch of a new game, a modal:

> *"Welcome to Voxel Farm! This build is an **ALPHA test**. Things are rough, features
> are missing, and your save may break. Thanks for helping us grow the farm!"* → **OK**.

Shown once per new game (flag in the profile). Not a quest; it never blocks play.

**In-story frame.** Your grandfather is getting too old to work the land. He hands over
everything he has — **two small fields, his tractor, and a mower head** — and asks you to
keep the family farm alive. The fantasy is a **rags-to-thriving-farm arc**: you start with
almost nothing, earn your first money cutting grass, run your first full wheat cycle, then
expand — buying neighbouring plots, adding crops and machines — until the old farm is the
pride of the valley.

The story is told **lightly** through quest text and milestone lines. It is a sim, not an
RPG. **Grandpa is an ambient NPC** near the house — you never have to meet him to progress;
the quest HUD advances on its own.

## 2. Quest system (contract)

- **Quest HUD:** a persistent panel shows the current quest, its objective and live
  progress (e.g. "Mow field 2 — 63 %").
- **Auto-driving:** quests complete on their condition (no talk-to-NPC gates), **dismiss
  themselves**, and load the next automatically.
- **State:** one quest-progression state per save. **Coop: shared** — host-authoritative,
  any co-op player can contribute and complete quests; wallet is shared (matches
  [../multiplayer/](../multiplayer/)).
- **Persistence:** quest id + progress flags in save deltas (like the old `reward_paid`).
- **No quest engine exists yet** — only a hardcoded `mow_tutorial_field` debug helper in
  `game/src/session.rs`. This is a new system (WP below).

## 3. Chapters

| Chapter | Theme | Unlocks | Feel |
|---|---|---|---|
| **0. Welcome** | Alpha modal + grandpa's handover | Tractor, mower head, 2 fields | Orientation |
| **1. Grass** | Learn controls, first money | Mowing, collector, trailer, selling | Grind, ~4–6 trailer loads |
| **2. Wheat** | The full arable cycle | Plough, drill, sprayer, harvester, grain selling | The big first "real farm" payoff |
| **3+. Expansion** | Open-ended business management | Plot buying, new crops, bigger tractors, upgrades | Session-based, no hard win |

**Endgame = open-ended sandbox** (owner, 2026-12-14): loose guidance to buy bigger plots
and own as many as you can; farm & harvest management; no win state. **Workers** (AI that
mows/sows/fertilizes/harvests for you, fills trailers, moves grain to private silos) are a
**much-later** layer once the base game is stable — see §9.

## 4. The quest chain

### Chapter 0–1 — Grass

| # | Quest | Complete when | Reward |
|---|---|---|---|
| Q01 | Welcome (alpha modal) | OK pressed | — |
| Q02 | Get in grandpa's tractor | Seated | — |
| Q03 | Attach the mower head parked by the tractor | Front mower hitched | — |
| Q04 | Mow grandpa's field (field 1, free practice plot) | ≥95 % cut | — (grandpa's proud nod) |
| Q05 | Mow field 2 (the owned field with growing grass) | ≥95 % cut | — |
| Q06 | Park the mower head back beside the barn | Detached, parked | — |
| Q07 | Lease a grass collector + grass trailer at the attachment store | Both leased | Teaches leasing |
| Q08 | Collect grass: mow + collect into the 800 L hopper, empty into the 3 500 L trailer | Trailer full | — |
| Q09 | Haul the trailer to the silo/depot and dump | Dumped | **Sell per litre** + first-delivery bonus **£250** |
| Q10 | Bank enough for the wheat chapter | Wallet ≥ ~£2 500–3 500 | Chapter 2 opens |

The grass loop (Q08–Q09) is the deliberate early **grind**: each trip banks real money.
Q04/Q05 use **95 %** as the completion threshold (owner's number), not the old 80 % silo
objective.

### Chapter 2 — Wheat

| # | Quest | Complete when | Reward |
|---|---|---|---|
| Q11 | Rent/buy a trailer; buy a full trailer of wheat seed at the seed shop | Seed aboard | — |
| Q12 | Lease/buy a plough; **plough both fields** | Both fields ploughed (independent per-field progress) | — |
| Q13 | Lease/buy a seed drill; **sow** the ploughed fields | Both sown | — |
| Q14 | Buy solid fertilizer; trailer it to the field; **refill the fertilizer sprayer from the trailer**; fertilize field 2 | Field 2 fertilized | — |
| Q15 | Wait for growth (sleep / fast-forward / "wait until ripe") | Crop ripe | Field HUD shows "stage n of 4" |
| Q16 | Lease the starter **harvester**; harvest the wheat | Tank full | — |
| Q17 | Open the unloading auger and **dump into the trailer** | Trailer loaded | — |
| Q18 | Sell the wheat at the grain depot | Sold | **The big payday** (~£2 300 net) → expansion unlocked |

### Chapter 3+ — Expansion (open-ended)

Buy neighbouring plots (priced by size × rectangularity per [PLOTS.md](PLOTS.md)); add
carrot / potato / sunflower / sugarcane (all exist as crops + shop rows); bigger tractors;
mechanic config upgrades. Loose guidance via quest hints, never a hard goal.

## 5. Per-field progress tracking

Each field keeps its own ledger — independent tracks so the player is never confused
(owner ask). Derived from the existing per-tile field state in `voxel-field`
(cover / crop / stage / worked flags), shown in a **Farm panel** and/or field signposts:

- **Mowed** % (grass)
- **Ploughed** %
- **Sown** (yes/no + crop)
- **Growth** stage *n* of *m* (+ month ready)
- **Harvested** %

## 6. Economy (placeholders — owner will tweak)

Grounded in FS22 easy-difficulty numbers + the existing shop catalog
(`game/src/shop.rs`, prices in pence, £ display). **Assumes ~0.2 ha starter fields**
(§7), not the current 148 m² test-farm fields.

### 6.1 Sell economy (replaces the one-shot £3000)

- Grass and wheat **sell per litre** at the depot/silo. No one-shot tutorial payout.
- **First-delivery bonus:** one-time **£250** on the first silo sale (quest reward,
  persists in save deltas; never re-awarded).
- Silo **visual fill** stays as a progress prop (owner default: keep).
- Coop: host pays into the **shared wallet**.

### 6.2 Lease model (LOCKED)

**Upfront ≈ 20 % of buy price + ~1.5 % of buy price per game day**, returnable anytime
(1 game day = 40 real min, so a 3-day rental ≈ 2 real hours). Upgrades are stripped on
return (default, per [SHOPS_AND_UPGRADES.md](SHOPS_AND_UPGRADES.md)). Prefer **lease**
early, **buy** later (FS-like, lock 15).

### 6.3 Equipment (buy = current catalog; lease = 20 % + 1.5 %/day)

| Item | Buy | Lease upfront | Lease /day |
|---|---:|---:|---:|
| Front mower | £1,600 | £320 | £24 |
| Plough (6-furrow, 4 m) | £1,800 | £360 | £27 |
| Grass trailer (3,500 L) | £1,900 | £380 | £28 |
| Fertilizer sprayer (8 m, 2,500 L) | £2,100 | £420 | £32 |
| Grass collector (800 L) | £2,200 | £440 | £33 |
| Seed drill (4 m) | £2,400 | £480 | £36 |
| **Starter harvester** (combine, 5 m header, ~5,000 L tank) | **~£12,000** | **~£2,400** | **~£180** |
| Tractors: Classic 65 Open / **Mid (default-owned)** / Mid Compact 95 / Mid Pro 180 / Titan 4WD 320 | £7,800 / £9,500 / £12,000 / £18,500 / £34,000 | — | — |

Seeds & fertilizer (seed shop, per bag): wheat £45, carrot £55, potato £50, grass £40,
sugarcane £60, sunflower £58, fertilizer £35.

### 6.4 Crops — per field cycle (~0.2 ha field)

| | Grass | Wheat |
|---|---:|---:|
| Yield / field / cut | ~2,000 L | ~1,800 L |
| Sell price / L | ~£0.30 | ~£0.80 |
| **Gross / field** | **~£600** | **~£1,440** |
| Seed cost | — | ~£200 (≈4–5 bags) |
| Fertilizer cost | — | ~£100 (field 2 only) |
| **Net / field** | **~£600** | **~£1,140** |
| Cycle time | regrows ~2 game days after mow (§8) | ~1 in-game season (sow Sep/Oct or Mar → ripe Jul/Aug) |

### 6.5 Progression gates (does the math work?)

- **Ch 1 → 2:** ~4–6 grass trailer loads ≈ **£2,500–3,500**. Covers Ch 2's leased inputs
  (plough + drill + sprayer leases ≈ £1,300) + seed/fertilizer (~£300) **and** the
  harvester lease upfront (~£2,400) — tight but reachable, which is the point.
- **Ch 2 payoff:** 2 wheat fields ≈ **£2,300 net** → buy the plough outright, or seed the
  first plot purchase.
- **Ratio:** wheat ≈ **2× grass** per field, but costs more capital and a full season.
  Grass is the repeatable "now" money; wheat is the milestone "later" money — the healthy
  FS curve.

### 6.6 Fuel (realistic, owner 2026-12-14)

- Fuel is **charged** (placeholder **£1.50/L**, refuel at the farm/shops) and is a real
  logistics constraint: a **full tank ≈ 30 min of runtime on the free starter tractor,
  ≈ 40 min on a good tractor** (owner's numbers).
- Upgrades `fuel_capacity` (bigger tank) and `fuel_efficiency` (slower burn) change burn —
  both already exist as config-only upgrade stats.
- **Rebalance flag:** the current catalog is far too generous (e.g. Mid 160 L @ 22 L/h ≈
  7 h of full load; Classic 85 L @ 11 L/h ≈ 7.7 h). Hitting 30–40 min needs ~15× the burn
  rate or much smaller tanks — owner to settle in the balance pass.
- Fuel burn is already simulated (`fuel_l`, `fuel_idle_lph`, `fuel_full_lph`, HUD gauge);
  cost + rebalance are the open parts.

### 6.7 Balance knobs (owner tweak pass)

1. **Field size** (m²) — drives every yield number.
2. **Sell price / L** for grass and wheat — drives income speed.
3. **Seed / fertilizer bags per field** — drives input cost.
4. **Lease upfront + /day %** — drives lease-vs-buy pressure.
5. **Harvester tank size + price** — the chapter-2 gate.
6. **Fuel £/L + burn rates** — the running-cost layer.

## 7. Field scale

The economy only "clicks" on proper-sized fields. Owner decision (2026-12-14):
**enlarge the starter fields to ~0.2 ha each** (the documented beginner tier, 0.15–0.4 ha,
matches `homestead_01` and the existing equipment capacities — collector 800 L, trailer
3,500 L). The current test-farm tutorial fields (520×440 cubes ≈ **148 m²** each,
`TUTORIAL_FIELDS` in `engine/crates/voxel-walkable-map/src/generate.rs`) are stand-ins and
must be regenerated at the new scale (bump `GENERATOR_VERSION`).

## 8. Grass regrowth & the grass↔arable tension

- Mowing **does not destroy grass roots**: mown grass **re-grows after a couple of game
  days** (placeholder: 2), **except in winter** (dormant Nov–Mar, matching the weather
  system), and stays re-growable **until the field is ploughed or harrowed** for the next
  crop.
- This makes chapter 1's grind repeatable **and** creates a real decision: keep mowing
  grass for quick cash, or plough for the bigger wheat payoff? Once ploughed, a field
  stops being grass.
- Long-term grass income continues by **sowing grass ley** on bought plots — the `hay`
  crop already has sow months (Mar/Apr/Aug, first cut two months later) in
  `assets/crops.toml`. No new systems needed.

## 9. Time skip & workers

**Time skip (needed for wheat).** Growth is driven by elapsed game days
([GAME_TIME.md](../architecture/GAME_TIME.md), D42/D43: skips count as played). Without a
player-facing **sleep / fast-forward / "wait until ripe"**, wheat ≈ 20 real hours. FS-style
sleep is close to mandatory. Note: new saves start **1 Jun 2026**; the wheat sow window is
Sep/Oct (winter) or Mar (spring), so a June-start player either waits/skips to September or
sows spring wheat in March.

**Workers (future, much later).** Owner vision: AI workers that autonomously mow, sow,
fertilize, harvest, move harvested stuff to private silos, or fill a nearby trailer and
continue on their own. **Design principle to bake in now:** keep the field & machine
simulation **player-agnostic** — the sim runs whether or not the player is driving — so
workers can later take over the same controls without a rewrite.

## 10. Harvester — real names

The chapter-2 machine is a **combine harvester**: a **self-propelled** machine with a
spinning **header** (front cutter), a **grain tank**, and an **unloading auger/chute** that
opens to dump into a trailer — exactly the owner's "spins at front, own storage, nozzle to
open/close and dump into trailer" description. UI/catalog name: **harvester**.

Naming note: in real farming (and FS), a *cultivator* is a **tillage tool** (breaks soil
before sowing) — it does not cut wheat. Calling the combine a "cultivator" would confuse
FS-literate players, so the catalog uses **harvester**. (The plough/cultivate step already
exists as the towed Plough in [IMPLEMENTS.md](IMPLEMENTS.md).)

## 11. What exists vs what's missing

**Exists (build on these):** tractor + towed Plough / Seed drill / Fertilizer sprayer
(IMPLEMENTS.md); Front mower / Grass collector / Grass trailer tutorial attachments; crop
calendar + growth stages (`assets/crops.toml`, `voxel-field`); fuel simulation (gauge +
burn); three shops with buy catalogs (`game/src/shop.rs`); silo pad; two tutorial hay
fields; weather; dev-only time skip (F8).

**Missing (this plan needs):**

| System | Notes |
|---|---|
| Quest / dialog engine | Welcome modal + the chain above + auto-advance HUD |
| Lease system | Lease-vs-buy at shops; upfront + /day; return |
| Selling | Depot/silo pays per litre; first-delivery bonus; grain intake for wheat |
| Harvester (combine) | New self-propelled machine: header + tank + unloading auger |
| Sleep / time-skip | Player-facing FS-style sleep + "wait until ripe" |
| Per-field progress panel | Mowed / ploughed / sown / growth / harvested % |
| Grass regrowth | Re-grow mown grass after ~2 game days (not in winter; until ploughed) |
| Fuel cost | £/L + refuel stops; rebalance burn to the 30/40-min spec |
| Fertilizer trailer refill | Buy bags → trailer → refill sprayer at the field |
| Enlarged starter fields | ~0.2 ha each; regenerate map (bump `GENERATOR_VERSION`) |

## 12. Roadmap mapping

The story defines **content**; stage numbers stay **implementation staging**
([../ROADMAP.md](../ROADMAP.md)):

| Story piece | Implementation stage |
|---|---|
| Ch 0–1 grass + sell economy + first-delivery bonus | Stage 2 (A★ re-framed) |
| Lease system | Stage 3 (with stores) |
| Fuel cost + upgrades | Stage 4 (mechanic upgrades) |
| Ch 2 wheat (plough/sow/fertilize/harvest) | The Stage 5 arable slice, pulled forward as quest-driven chapter content |
| Ch 3+ plots / crops / expansion | Stage 3+ (plot buying) and beyond |

## 13. Defaults & open tweaks

| Item | Default here | Owner to confirm |
|---|---|---|
| First-delivery bonus | £250 | amount |
| Starter field size | ~0.2 ha each | target |
| Fuel price | £1.50/L | price + burn rebalance |
| Grass regrow time | 2 game days | value |
| Sell prices | grass £0.30/L, wheat £0.80/L | values |
| Seed/fert bags per field | 4–5 / 2 | values |
| Harvester | ~£12,000 buy, 5 m header, ~5,000 L tank | price/tank |

## Related

[VISION.md](../VISION.md) · [FARMING_SIM_LOOP.md](FARMING_SIM_LOOP.md) ·
[PLOTS.md](PLOTS.md) · [SHOPS_AND_UPGRADES.md](SHOPS_AND_UPGRADES.md) ·
[IMPLEMENTS.md](IMPLEMENTS.md) · [../ROADMAP.md](../ROADMAP.md) ·
[../architecture/CROPS_AND_SEASONS.md](../architecture/CROPS_AND_SEASONS.md) ·
[../research/FS_ECONOMY_AND_SILO.md](../research/FS_ECONOMY_AND_SILO.md)
