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
    "character": 1,
    "currency": 500,
    "first_delivery_bonus_paid": false,
    "quest_id": 0
  }
}
```

`player_summary.character` is the selected character id (CHARACTERS.md P4);
written on New World, read on Continue. The current build writes only a
minimal subset (`format_version`, `content_version`, `stock_map_id`,
`player_summary.character`); every field defaults so partial files parse.
*(Amended 2026-12-14: the one-shot £3000 fields (`has_lawnmower`,
`has_rake_collector`, `silo_reward_paid`, `field_objective_pct`) are replaced by
the sell economy + quest state — see
[gameplay/STORY_AND_PROGRESSION.md](../gameplay/STORY_AND_PROGRESSION.md).)*

## Persisted

Deltas + player/vehicles (incl. **tank liters**) + economy. **Not** stock voxels, settings, or airborne debris.

## New Game

Always `homestead_01` for now (no multi-map picker required). Create empty deltas; spawn house; grant the starter tractor + mower head (grandpa's). Alpha welcome modal shows once per new game ([gameplay/STORY_AND_PROGRESSION.md](../gameplay/STORY_AND_PROGRESSION.md)).

## Save / Load

Force-settle → atomic `deltas.bin` write → update meta. Continue = newest valid `saved_at`.

## Coop

Only **host** writes the slot. Peers Leave without saving canonical world.

## Related

- [MENUS_AND_FLOW.md](MENUS_AND_FLOW.md) · [WORLD_AND_SAVES.md](../architecture/WORLD_AND_SAVES.md)
