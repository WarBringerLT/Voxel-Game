# Towed implements

Starter machinery, parked east of the barn. All three hitch to the
tractor's drawbar (H), fold / unfold (X) and work the field only while
unfolded and pulled forward. The ground shows the last operation on it;
nothing is automatic.

| Implement | Real counterpart | Working width | Transport | Fold time | Mass | Cap folded / working |
|---|---|---|---|---|---|---|
| Plough | 6-furrow semi-mounted swing-beam plough on a headstock with castor tail wheel | 4.0 m | beam swings in line, lifted | 4.0 s | 1 650 kg | 25 / 12 km/h |
| Seed drill | Trailed pneumatic combination drill: disc harrow, tyre packer, double-disc coulters at 12.7 cm, hopper + distributor head | 4.0 m | 0.5 m wings flip over: 3.0 m | 3.5 s | 2 600 kg | 25 / 15 km/h |
| Fertilizer sprayer | Trailed sprayer, 2 500 L tank, folding truss boom with nozzles every 50 cm | 8.0 m | booms in side cradles | 5.0 s | 2 400 kg | 30 / 18 km/h |

## Field states

| Tool | Works on | Result |
|---|---|---|
| Plough | any field (standing crop, stubble, cultivated, mud, sown) | ploughed: furrow ridges across the driving line, clods on the crests |
| Seed drill | ploughed or cultivated | sown: fine seedbed, drill rows along the driving line |
| Sprayer | any field | fertilized flag: darker soil + granules (not over standing crop) |

Order like Farming Simulator: plough (or cultivate) → sow → fertilize.

The seed drill sows the crop chosen with **G**; each sown column stores
it, so a field can be split between crops. Stock fields are generated with
one crop, stage and row direction per physical field (layout keys that
touch inside a field are merged).

## Standing crop next to worked ground

Tall stock crops are hollow under their heads deep inside a field (ray
marching skips the empty bricks). When a column is worked or harvested,
its 16 × 16 tile and the 8 around it are queued; before the next stamps,
every standing column there gets its full stalk back, so a fresh edge
never shows the empty interior. Each tile is filled once.

## Collision

Implement collision is one yaw box per posed part (a swung plough beam
gets a diagonal box, unfolded wings their own), sized to the part's
cubes; the same boxes give the wall-check samples while towing.

## Towing model

- Implements are trailers: the axle is pulled toward the hitch at drawbar
  length, so they swing in behind on turns; jack-knife limited to ±75°.
- Load: acceleration × m_tractor / (m_tractor + m_implement), brakes
  scale with the share, speed caps ease in, working implements add draft.
- If an implement would push into a wall, the whole train stops.

## Code

- `voxel-vehicle::articulated` — multi-part models with staged motions.
- `voxel-vehicle::implements` — models, specs, `ImplementState` (towing,
  folding, ground settle, tool bar).
- `voxel-field::work::work_bar` — sweeps the tool bar between ticks.
- `game/src/machinery.rs` — H / X, hitching, field work, HUD data.

## Tutorial grass attachments

Parked on the barn bays the map already records. The current tractor exposes a rear
drawbar (`tractor_hitch` / `tractor_rear_hitch`) and a front nose pin
(`tractor_front_hitch`) so a later tractor pass can reuse the same points.

| Implement | Hitch | Work |
|---|---|---|
| Front mower | Front | Growing hay → harvested residue |
| Grass collector | Rear | Harvested hay → collected stubble; 800 L hopper |
| Grass trailer | Rear, or the collector's rear pin | Holds 3 500 L; the collector pours into it while both are hitched |

Mowing and collecting only change hay columns in `voxel-field`. Other crops stay as they were.
