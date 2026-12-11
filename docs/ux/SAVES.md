# Saves contract (player-facing)

Versioned slots, Continue vs Load, and what the user sees. Architecture of stock maps + **delta-only** payloads: [../architecture/WORLD_AND_SAVES.md](../architecture/WORLD_AND_SAVES.md).

## Locations

| Context | Path |
|---|---|
| Shipping (Windows) | `%APPDATA%/Voxel-Game/saves/` |
| Shipping (Linux) | `~/.local/share/voxel-game/saves/` |
| Shipping (macOS) | `~/Library/Application Support/Voxel-Game/saves/` |
| Dev convenience | repo `saves/` (gitignored data) |

Slots: `slot_01` … `slot_09` + optional `slot_00_autosave`.

## Slot metadata

`meta.json`:

```json
{
  "format_version": 1,
  "content_version": 1,
  "stock_map_id": "starter_homestead",
  "stock_map_content_version": 1,
  "slot_name": "My Farm",
  "saved_at": "2026-12-11T14:00:00Z",
  "playtime_seconds": 3600,
  "player_summary": {
    "currency": 500,
    "has_tractor": false
  }
}
```

`Continue` = newest valid `saved_at`. Missing stock map on disk → error, hide from Continue.

## What is persisted

| Domain | Persist | Notes |
|---|---|---|
| Stock map voxels | **No** | Reference `stock_map_id` only |
| World **deltas** | Yes | Edits, grown/destroyed voxels, piles |
| Player transform | Yes | |
| Inventory / trailer carry | Yes | Temporary carry — piles are bulk truth |
| Currency / unlocks | Yes | |
| Vehicles | Yes (Stage 3+) | |
| Skills / seasons | When unlocked | |
| Settings | **No** | `settings.json` global |
| Airborne debris | **No** | Force-settle to piles on save |

## Payload layout

```
slot_01/
  meta.json
  deltas.bin          # edit ops + piles (see WORLD_AND_SAVES)
  player.json
  vehicles.json
  sim.json
```

Magic for `deltas.bin`: `VXDL` (little-endian), then `format_version`, op count, records. **Never** embed a full stock copy.

## New Game

1. Choose **stock map** (blank / curated).  
2. Choose slot (overwrite confirm).  
3. Create meta + empty deltas; spawn at map default.

## Save Game

1. Force-settle airborne → piles.  
2. Write deltas to `*.tmp` → rename.  
3. Update `meta.json` last.  
4. On failure, previous slot remains intact.

## Load

1. Validate meta + versions.  
2. Resolve stock map package.  
3. Enter world; stream chunks; apply deltas on mount ([STREAMING.md](../architecture/STREAMING.md)).

Corrupt: mark `meta.corrupt`, hide Continue, offer Reveal folder.

## Related

- [MENUS_AND_FLOW.md](MENUS_AND_FLOW.md) · [WORLD_AND_SAVES.md](../architecture/WORLD_AND_SAVES.md) · [SETTINGS.md](SETTINGS.md)
