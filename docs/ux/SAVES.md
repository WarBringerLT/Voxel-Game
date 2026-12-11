# Saves contract

Versioned save format and slot behaviour. Stage 2 must implement this contract; Stage 1 may stub.

## Locations

| Context | Path |
|---|---|
| Shipping (Windows) | `%APPDATA%/Voxel-Game/saves/` |
| Shipping (Linux) | `~/.local/share/voxel-game/saves/` |
| Shipping (macOS) | `~/Library/Application Support/Voxel-Game/saves/` |
| Dev convenience | repo `saves/` (gitignored data; see folder README) |

Each slot is a directory: `saves/slot_<nn>/` or `saves/<uuid>/`.

**Recommended Stage 2:** `slot_01` … `slot_09` plus optional autosave slot `slot_00_autosave`.

## Slot metadata (menu listing)

File: `meta.json` (UTF-8 JSON)

```json
{
  "format_version": 1,
  "content_version": 1,
  "slot_name": "Starter Farm",
  "saved_at": "2026-12-11T14:00:00Z",
  "playtime_seconds": 3600,
  "seed": 12345,
  "player_summary": {
    "currency": 500,
    "has_tractor": false
  }
}
```

`Continue` uses the max `saved_at` among successfully validated slots.

## What is persisted

| Domain | Persist | Notes |
|---|---|---|
| World bricks | Yes | Sparse map; encoding per [DATA.md](../architecture/DATA.md) |
| Height / canopy maps | Yes or rebuild | Prefer rebuild on load if cheaper; document choice in WP |
| Player transform | Yes | Position, yaw/pitch |
| Inventory | Yes | Stack list `{block_id, count}` |
| Currency / economy | Yes | Wallet + unlock flags |
| Skills | Yes (Stage 4) | IDs + XP |
| Vehicles | Yes (Stage 3+) | Type, transform, fuel, hitch state |
| Settings | **No** (separate) | User settings live in `settings.json` outside slot |
| Flying debris | Stage 2: force-settle or inventory | Do not store thousands of particles |
| RNG seed | Yes | World gen + any ongoing sim RNG |

## Payload layout (slot directory)

```
slot_01/
  meta.json           # listing + versions
  world.bin           # or world/ bricks sharded
  player.json         # transform, inventory, wallet
  vehicles.json       # optional empty array
  sim.json            # season, time of day, skill state
```

Binary `world.bin` header:

```
magic: b"VXSV"
format_version: u32
brick_size: u32
brick_count: u32
# then brick records: coord + encoding + payload
```

Exact endianness: **little-endian**. JSON sidecars are UTF-8.

## Versioning and migration

- `format_version` = save schema.
- `content_version` = block/content table epoch.
- Loaders must refuse unknown **future** `format_version` with a clear error.
- Migrations: sequential functions `vN → vN+1` registered in game code (future). Document each in `docs/ux/save-migrations.md` when first code lands.

## Save Game behaviour

1. Pause or async snapshot world (Stage 2: sync on pause is fine).
2. Write to `*.tmp` then rename into slot (atomic replace).
3. Update `meta.json` last.
4. On failure: leave previous slot intact; surface error toast.

## New Game

1. Pick free slot or confirm overwrite.
2. Write fresh world from starter template/seed.
3. Set as most recent for Continue.

## Load validation

Before entering world:

- Check magic + versions
- Check required files present
- Optional checksum field in meta (Stage 6)

Corrupt slot: keep files, mark `meta.corrupt = true`, hide from Continue, show in Load Save as unusable with “Reveal folder”.

## Related

- Menu flows: [MENUS_AND_FLOW.md](MENUS_AND_FLOW.md)
- Block IDs: [../architecture/DATA.md](../architecture/DATA.md)
