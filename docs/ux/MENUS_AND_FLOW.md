# Menus and player flow

English UI (**LOCKED**). Structure for Stage 2 / 2b.

## Flow

```
[OS] → In-process splash → Main Menu ⇄ In-Game (SP or Host)
                              ↕
                         Multiplayer gate
```

## Splash (**LOCKED**)

Same process: wgpu/NVIDIA init, threads, settings, profile username load → Main Menu.

**One winit EventLoop per process:** splash → Main Menu → in-game (and later ESC pause → Quit to Main Menu) must stay inside a single `app::run`. Recreating the loop after the menu panics (`EventLoop can't be recreated`). See `game/src/session.rs` and [ENGINE.md](../architecture/ENGINE.md).

## Main Menu

| Entry | Action |
|---|---|
| **New Game** | `homestead_01` → slot → in-game (house, fields, starter tractor, silo/depot) |
| **Continue** | Newest valid save |
| **Load Save** | Slot browser |
| **Multiplayer** | Username gate → Host / Join ([../multiplayer/UX.md](../multiplayer/UX.md)) |
| **Settings** | [SETTINGS.md](SETTINGS.md) |
| **Changelog** | Update list panel — [INGAME_CHANGELOG.md](INGAME_CHANGELOG.md) |
| **Quit** | Exit |

Continue vs Load: unchanged. Missing stock map → error. The bottom-right corner
shows `Game Version: ALPHA V1.0.<build>`.

## Changelog panel

Opens from the **Changelog** entry, and **auto-opens once per update** (when the
`version.txt` acknowledgement file is missing or older than the build). Rows are
collapsible; the latest release starts expanded. Close with **X**, **Okay** or
**Esc** — closing acknowledges the update (writes the build to `version.txt`).
Full contract + the agent workflow that compiles the data:
[INGAME_CHANGELOG.md](INGAME_CHANGELOG.md).

## In-game map

| Input | Action |
|---|---|
| **`M`** | Toggle **full map** (whole stock map) — [MAP_UI.md](MAP_UI.md) |
| HUD | Realtime **minimap** always on (default) |

ESC closes full map first if open, then pause.

## ESC pause

| Entry | Action |
|---|---|
| Continue | Resume |
| Save Game | Host/SP only; force-settle → deltas |
| Options | Settings stack |
| Quit to Main Menu | Confirm if unsaved; peers “Leave Session” |

## Related

- [MAP_UI.md](MAP_UI.md) · [SAVES.md](SAVES.md) · [SETTINGS.md](SETTINGS.md) · [../multiplayer/UX.md](../multiplayer/UX.md) · [../gameplay/FARMING_SIM_LOOP.md](../gameplay/FARMING_SIM_LOOP.md)
