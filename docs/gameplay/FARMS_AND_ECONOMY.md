# Farms and economy

**Status:** implemented (branch `feat/farms-mp-sync`). Code: `engine/crates/voxel-farms` (rules, pure),
`game/src/economy.rs` (facade, per-farm assets, persistence), `game/src/shop.rs`, `game/src/story.rs`.
Plan and requirements: `AI/FARMS_MP_PLAN.md`.

## Model

- Every player is in **at most one farm**. A farm has a name, money, open-join flag, members with ranks, owned fields,
  leases and pending invites. Identity is the network name, compared case-insensitively; membership persists by name.
- Farm 1 is the **homestead** ("{host}'s Farm", host Leader, colour 0). It owns the permanent starter fields, can't be
  disbanded and always keeps a Leader (its sole Leader can't leave). Old saves migrate wallet, `inventory.json` and the
  story's leases into it. A host who changes nickname keeps the seat (the old name is renamed).
- New farms start with **£10,000**, no equipment, no land. Names: 3–24 letters/digits/space/`'`/`-`/`.`/`&`, trimmed,
  inner spaces collapsed, unique case-insensitively. Colours 0–7 are handed out unused-first, then cycle.
- Visitors (no farm) can only walk and create / join / accept / decline. Shops answer "Join or create a farm first."

## Ranks × actions

| Action | Member | Supervisor | Leader |
|---|:-:|:-:|:-:|
| Seeds, fertilizer, fuel, repairs, sales (earn) | yes | yes | yes |
| Lease equipment (cap per player) | 5 | 20 | 100 |
| End own lease | yes | yes | yes |
| End someone else's lease / return it | – | yes | yes |
| Buy / sell vehicles, equipment, headers | – | yes | yes |
| Buy / sell land | – | yes | yes |
| Invite, cancel invites | – | yes | yes |
| Kick | – | Members only | anyone but self |
| Promote / demote (Member ⇄ Supervisor) | – | – | yes |
| Rename farm, open-join toggle | – | – | yes |
| Transfer leadership (old Leader → Supervisor) | – | – | yes |
| Disband (never the homestead) | – | – | yes |
| Leave | yes | yes | only when alone (deletes the farm; homestead: never) |

Joining: `JoinFarm` only if the farm is open; otherwise accept an invite. One pending invite per (farm, player);
accepting or creating a farm drops the player's other invites. Disbanding frees the members, fields and drops leases
and invites; the event lists members and fields so the world can clean up. A leaving / kicked member's leases stay with
the farm, held by its Leader.

## Money flows

- Money is per farm (`Farm::money_pence`); the shop shows my farm's balance. Nothing goes below zero except **rent**,
  which the ledger only bills up to the balance anyway.
- Buy (Supervisor+): `BuyEquipment` debits the catalog price. Buying a leased machine settles the rent, ends the lease
  and unlocks the unit. Lease (any member): `StartLease` debits 20 % upfront and registers a lease tag (the cap counts
  tags per player); rent is 1.5 % of the price per game day, billed by `Economy::daily_tick` as `Spend Rent` per farm.
  Unpaid rent blocks new leases (existing `LeaseLedger` rules).
- Consumables (seeds, fertilizer) go to the farm inventory; sales credit `voxel_economy::sale_payout_pence`;
  fuel and repairs are `Spend` (any member). The first-delivery quest bonus is an `Earn` on the host's farm.
- Prices always come from the authority's catalog (`shop::catalog_item(tab, index)`); guests send references only.
- Equipment keys: `economy::grant_key` (`implement:plough`, `harvester`, `header:<id>`, `tractor:<id>`, `seed:<crop>`).

## Land

Price = `area_ha × £24,000`, rounded to £100 (`LAND_PENCE_PER_HA`); selling returns 90 %. Permanent (homestead) fields
can't be sold; a field with unknown area can't be traded. Work rights (FS style): only members of the owning farm work
a field (`FarmRegistry::can_work_field`), only members use their farm's equipment (`can_use_equipment`).

## Authority and persistence

- Single player and host own `Economy` (`Authority::Local`): `request` applies at once and records `EconEffect`s
  (spawn / unlock / toasts). Guests queue encoded commands (`take_outbox`), the host answers (`handle_remote`),
  `handle_reply` resolves, snapshots (`take_snapshot_if_changed`, postcard) replace the guest's state.
- Saved in the active slot as `farms.json` (serde_json `EconomyState`: registry + per-farm inventory and lease ledger),
  written after every applied command. `farms.json` wins over `wallet.json` / `inventory.json` / `progress.json` leases,
  which are read only when it is missing (migration).

## Quests

One host-authoritative `QuestLog`. Guests don't step it: their events (welcome OK, sales, plots) go to the host
(`take_guest_events` → `apply_remote_event`) and the log comes back as `quest_snapshot`. The welcome OK from any player
closes it for everyone; a guest sees it only after the host's log arrived and only while it is still open.
