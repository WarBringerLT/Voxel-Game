# Machine condition

Every machine wears out. Condition is a 0–100 % stat. Work it down, fix it at a garage.

## Scope

| Machine | Has condition |
|---|---|
| Tractor | Yes |
| Harvester | Yes |
| Implement (front / rear / towed) | Yes |
| Harvester header | Yes |

New or spawned machines start at **100 %**.

## Wear

| Source | Rate |
|---|---|
| Vehicle driven | 0.4 % per km |
| Vehicle engine running | 3 % per real hour |
| Attachment doing field work | 100 % over 5 real hours (≈ 0.0056 % per second) |
| Attachment towed | 0.2 % per km |
| Harvester header | Wears while cutting |

A new attachment takes about 5 h of field work to reach scrap.

## Impact damage

- A hit above **1.5 m/s** (≈ 5 km/h) costs **3 %** per m/s over that limit.
- One hit caps at **30 %**.
- Cooldown between hits: **0.6 s**.
- Implement hits a wall: the implement takes the damage, the tractor takes 30 % of it.
- Harvester header hits a wall: the header takes **50 %** of it.

## Yield

| Attachment type | Output |
|---|---|
| Grass collector, harvester header | Litres collected or harvested × yield |
| Plough, seed drill, sprayer, mower | Working width × yield |

Yield follows condition: 100 % condition gives full output. It never drops below **20 %**.

## Thresholds

| Condition | Effect |
|---|---|
| Below 20 % | HUD shows a red "badly worn" alert |
| Below 10 % | Attachment will not lower or unfold, turn on, or unload |
| Below 10 % mid-work | Attachment raises itself |
| Below 10 % | Still hitches, unhitches and tows |

## Repair

1. Stand or park within **~9 m** of the mechanic garage door or bay.
2. Press **F**. The prompt shows `repair N machines for £X`.
3. Confirm. Everything standing there is repaired:
   - the driven vehicle
   - its attachments
   - parked machines
   - harvester headers

Cost = **15 % of the buy price × missing condition**, minimum **£5**.

## Saving

Condition is stored in `progress.json` under `condition`.

| Key | Machine |
|---|---|
| `tractor:<id>` | Tractor |
| `implement:<name>` | Implement |
| `harvester` | Harvester |
| `header:<id>` | Harvester header |

Old saves load with every machine at 100 %.

## Developer menu

F8 → Vehicles → Condition sets all machines to:

- 100 %
- 50 %
- 15 %
- 5 %

## Grass collector

The model is rebuilt. No floating voxels.

| Part | Detail |
|---|---|
| Drawbar | Gooseneck |
| Pickup | Gauge wheels |
| Hopper | Sits over the wheels |
| Discharge | Rear elevator |

Controls:

| Key | Action |
|---|---|
| X | Raise / lower the pickup (mower uses the same wording) |
| U | Swing the rear elevator out over a trailer and pour 120 L/s. Press again to stow it. |

The trailer can be chained on the rear pin, or parked under the mouth.

U is shared with the harvester dump.

The collector picks up while reversing too.

## HUD

| Box | Position | Shows |
|---|---|---|
| Vehicle status | Bottom-right, every driven vehicle | Condition bar, fuel, other stats, available keys as chips |
| Attachment box | Stacked above the vehicle box, one per attachment | Condition, yield, only the keys usable right now |

Attachments that get a box:

- front or rear implement
- chained trailer
- harvester header
- trailer under the auger
