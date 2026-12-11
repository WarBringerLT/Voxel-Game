# Saves contract (player-facing)

Architecture: [../architecture/WORLD_AND_SAVES.md](../architecture/WORLD_AND_SAVES.md).

## Locations

| Context | Path |
|---|---|
| Windows | `%APPDATA%/Voxel-Game/saves/` |
| Linux | `~/.local/share/voxel-game/saves/` |
| macOS | `~/Library/Application Support/Voxel-Game/saves/` |
| Dev | repo `saves/` (gitignored data) |

Slots `slot_01`…`slot_09` + optional autosave.

## meta.json

```json
{
  "format_version": 1,
  "content_version": 1,
  "stock_map_id": "homestead_01",
  "stock_map_content_version": 1,
  "slot_name": "My Homestead",
  "saved_at": "2026-12-11T14:00:00Z",
  "playtime_seconds": 3600,
  "player_summary": {
    "currency": 500,
    "has_lawnmower": true,
    "has_rake_collector": false,
    "silo_reward_paid": false,
    "field_objective_pct": 0
  }
}
```

## Persisted

Deltas + player/vehicles (incl. **tank liters**) + economy. **Not** stock voxels, settings, or airborne debris.

## New Game

Always `homestead_01` for now (no multi-map picker required). Create empty deltas; spawn house; grant free lawnmower.

## Save / Load

Force-settle → atomic `deltas.bin` write → update meta. Continue = newest valid `saved_at`.

## Coop

Only **host** writes the slot. Peers Leave without saving canonical world.

## Related

- [MENUS_AND_FLOW.md](MENUS_AND_FLOW.md) · [WORLD_AND_SAVES.md](../architecture/WORLD_AND_SAVES.md)
