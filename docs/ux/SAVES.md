# Saves contract (player-facing)

Architecture: [../architecture/WORLD_AND_SAVES.md](../architecture/WORLD_AND_SAVES.md).

## Locations

| Context | Path |
|---|---|
| Windows | `%APPDATA%/Voxel-Game/saves/` |
| Linux | `~/.local/share/voxel-game/saves/` |
| macOS | `~/Library/Application Support/Voxel-Game/saves/` |
| Dev | repo `saves/` (gitignored data) |

Config root = the folder holding `settings.json` / `profile.json` (a temp
folder in tests).

```
<config>/
  profile.json            username, character, mp skins per seed, recent servers (global)
  saves/
    slot_01/ … slot_99/   one world each; "Save slot N" in the Load Save panel
      meta.json  clock.json  world_seed.txt  wallet.json  inventory.json
      progress.json  weather.json  fields.bin
    guest/                multiplayer joiner scratch, wiped on every join
```

- New world / hosted new world: `saves::create_slot` takes the lowest free id.
- A slot is listed only when `slot_NN/meta.json` parses; the list is re-read
  from disk on every call, so hand-deleted slots vanish. Activating a vanished
  slot fails with "This world could not be found in the save folder!".
- The active slot cannot be deleted. Sorting: last played, newest first.
- Joiners never write a real slot (`saves/guest/`).

## Migration

At boot `saves::migrate_legacy` moves loose per-world files from the config
root (`clock.json`, `world_seed.txt`, `wallet.json`, `inventory.json`,
`progress.json`, `weather.json`, `fields.bin`) and the old `saves/meta.json`
into a new slot (lowest free, normally `slot_01`). Created / last played =
file mtime. Idempotent: nothing loose means nothing happens.

## meta.json

```json
{
  "format_version": 1,
  "content_version": 1,
  "stock_map_id": "homestead_01",
  "stock_map_content_version": 1,
  "created_unix": 1797400000,
  "last_played_unix": 1797465600,
  "playtime_seconds": 3600,
  "seed": 1311768467294899695,
  "player_summary": {
    "character": 1,
    "currency": 500,
    "first_delivery_bonus_paid": false,
    "quest_id": 0
  }
}
```

`player_summary.character` is the selected character id (CHARACTERS.md P4);
written on New World, read on Continue. The build writes `format_version`, `content_version`, `stock_map_id`,
`created_unix`, `last_played_unix` (UTC seconds), `playtime_seconds` (flushed
on save/exit), `seed` and `player_summary.character`; every field defaults so partial files parse.
*(Amended 2026-12-14: the one-shot £3000 fields (`has_lawnmower`,
`has_rake_collector`, `silo_reward_paid`, `field_objective_pct`) are replaced by
the sell economy + quest state — see
[gameplay/STORY_AND_PROGRESSION.md](../gameplay/STORY_AND_PROGRESSION.md).)*

## Persisted

Deltas + player/vehicles (incl. **tank liters**) + economy. **Not** stock voxels, settings, or airborne debris.

## New Game

Always `homestead_01` for now (no multi-map picker required). Create empty deltas; spawn house; grant the starter tractor + mower head (grandpa's). Alpha welcome modal shows once per new game ([gameplay/STORY_AND_PROGRESSION.md](../gameplay/STORY_AND_PROGRESSION.md)).

## Save / Load

Force-settle → atomic `deltas.bin` write → update meta. Continue = the slot with the newest `last_played_unix`.

## Coop

Only **host** writes the slot. Peers Leave without saving canonical world.

## Related

- [MENUS_AND_FLOW.md](MENUS_AND_FLOW.md) · [WORLD_AND_SAVES.md](../architecture/WORLD_AND_SAVES.md)
