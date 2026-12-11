# Worlds, stock maps, and delta saves

Saves must **never duplicate** an entire stock map. A save references a packaged level and stores **deltas only**. Player-facing slot behaviour lives in [../ux/SAVES.md](../ux/SAVES.md); this doc is the architecture contract.

## Stock maps

Shipped (and curated) levels under a content path such as `assets/maps/<stock_map_id>/` (future; placeholders only now).

| Asset | Role |
|---|---|
| `map.toml` / `map.json` | `stock_map_id`, display name, bounds, default spawn, content_version |
| Chunk blobs | Immutable brick data (or generators + baked chunks) |
| Heightfield | Optional coarse max-Y for far LOD / streaming |
| Locale | English display strings for now |

### New Game selection

Main Menu → New Game → **pick stock map** (at least: `blank_farm` open field, `starter_homestead` curated tutorial). Then pick/overwrite save slot.

```
Save.meta.stock_map_id = "starter_homestead"
Save.meta.stock_map_content_version = 1
```

If a save’s `stock_map_id` is missing from the install, show a clear error (do not invent terrain).

## What a save stores (deltas)

| Layer | In save? | Notes |
|---|---|---|
| Stock bricks | **No** | Loaded from package by id |
| Brick edits | **Yes** | Destroyed / replaced / grown voxels as sparse ops or dirty brick payloads |
| Ground piles | **Yes** | Settled bulk crop/soil piles (authoritative bulk storage) |
| Entities | **Yes** | Vehicles, placed props, sparse unique entities |
| Player / inventory / economy | **Yes** | Carry is temporary; piles are bulk truth |
| Sim clock / seasons | **Yes** when unlocked |
| Airborne debris | **No** | Force-settle into piles (or rare carry) on save |
| User settings | **No** | Global `settings.json` |

### Delta encodings (v1 sketch)

Prefer compact ops over full brick clones when possible:

```
EditOp =
  | SetCube { p, block_id }
  | FillBox { a, b, block_id }
  | ClearBrick { brick }
  | ReplaceBrick { brick, encoding, payload }   // when denser than ops
  | UpsertPile { cell, block_id, count }         // consolidated stack at cell
```

On load:

1. Locate stock map by `stock_map_id`.
2. Stream chunks as needed from stock.
3. Apply delta ops / replace bricks for resident chunks (lazy apply on chunk mount).
4. Spawn entities, player, vehicles.

## Force-settle on save

Before writing deltas:

1. Stop accepting new cuts briefly (paused menu already freezes sim).
2. Convert all airborne / GPU-planned debris into **pile upserts** (or stamp solids) using PHYSICS pile rules.
3. Clear flight-plan buffers.
4. Then serialize deltas.

This avoids multi-megabyte particle dumps and matches FS-style “stuff is on the ground.”

## Versioning & migration

- `format_version` — save schema (deltas, meta).
- `content_version` — block table epoch.
- `stock_map_content_version` — must be ≤ installed map; if map newer, run map-specific migration or refuse with message.
- Migrations: sequential; never mutate stock packages in place.

## Corruption / conflicts

- Atomic write: `*.tmp` → rename (see SAVES.md).
- Checksum optional (Stage 6) over delta blobs.
- Corrupt delta: keep stock playable? **No** for that slot — mark corrupt; user can start New Game on same map.
- Copying saves between machines: OK if same game build + stock map id present.

## Non-goals

- Per-save full world snapshots
- Diffing two saves into a patch tool (later)
- User-authored map editor in Stage 1–2 (map packs are curated)

## Related

- [../ux/SAVES.md](../ux/SAVES.md)
- [STREAMING.md](STREAMING.md)
- [../gameplay/FARMING_SIM_LOOP.md](../gameplay/FARMING_SIM_LOOP.md)
