# Saves contract (player-facing)

Architecture: [../architecture/WORLD_AND_SAVES.md](../architecture/WORLD_AND_SAVES.md).

## Locations

| Context | Path |
|---|---|
| All platforms | `<folder of voxel_game.exe>/game_data/saves/` |
| Override | `VOXEL_GAME_DATA=<dir>` env var (full layout created there) |
| Dev | same portable folder; tests redirect into a temp folder |

Since the 2026-12-24 portable-storage change **everything the game writes
lives in `game_data/` next to the executable** — saves, `settings.json`,
`profile.json`, the world cache, `map_templates/` and the multiplayer
cache. The old per-OS locations (`%APPDATA%/Voxel-Game`,
`~/.local/share/voxel-game`, `~/Library/Application Support/Voxel-Game`)
are no longer used; see *Migration* below.

Config root = the `game_data/` folder itself (a temp folder in tests).

```
<game_data>/
  settings.json           video/audio/controls, saved on change
  profile.json            username, character, mp skins per seed, recent servers (global)
  version.txt             build number acknowledgement
  saves/
    slot_01/ … slot_99/   one world each; "Save slot N" in the Load Save panel
      meta.json  clock.json  world_seed.txt  wallet.json  inventory.json
      progress.json  weather.json  fields.bin
    guest/                multiplayer joiner scratch, wiped on every join
  world_cache/            generated farm files, one per seed (VOXEL_WORLD_CACHE overrides)
  map_templates/
    Homestead/            reserved: the Homestead map definition moves here
                          from exe-embedded data later (README inside)
  multiplayer_cache/      seed-keyed chunk cache (multiplayer sync)
```

- New world / hosted new world: `saves::create_slot` takes the lowest free id.
- A slot is listed only when `slot_NN/meta.json` parses; the list is re-read
  from disk on every call, so hand-deleted slots vanish. Activating a vanished
  slot fails with "This world could not be found in the save folder!".
- The active slot cannot be deleted. Sorting: last played, newest first.
- Joiners never write a real slot (`saves/guest/`).

## Migration

### One-time manual move from the old per-OS folder (owner step)

The game no longer reads the old locations. To keep an existing world,
copy its contents into `game_data/` next to the exe **once**, before the
first launch of the new build (there is no automatic migration):

| Old (Windows) | New |
|---|---|
| `%APPDATA%\Voxel-Game\saves\` | `<exe dir>\game_data\saves\` |
| `%APPDATA%\Voxel-Game\settings.json` | `<exe dir>\game_data\settings.json` |
| `%APPDATA%\Voxel-Game\profile.json` | `<exe dir>\game_data\profile.json` |
| `%APPDATA%\Voxel-Game\version.txt` | `<exe dir>\game_data\version.txt` |
| `%APPDATA%\Voxel-Game\cache\*.vxw` | *(optional)* `<exe dir>\game_data\world_cache\` — or let it regenerate |
| repo checkout `saves\cache\*.vxw` (dev only) | *(optional)* `<exe dir>\game_data\world_cache\` — or let it regenerate |

On Linux/macOS the old roots were `~/.local/share/voxel-game/` and
`~/Library/Application Support/Voxel-Game/` — same mapping. Leave the old
folder in place as a backup until you have verified the copied save loads.

### Legacy loose-file migration (automatic, unchanged)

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
