# Menus and player flow

English UI (**LOCKED**). Structure for Stage 2 / 2b.

## Flow

```
[OS] → In-process splash → Main Menu ⇄ In-Game (SP or Host)
                              ↕
          Load Save · Multiplayer (Host / Join)
```

## Splash (**LOCKED**)

Same process: wgpu/NVIDIA init, threads, settings, profile username load → Main Menu.

**One winit EventLoop per process:** splash → Main Menu → in-game (and later ESC pause → Quit to Main Menu) must stay inside a single `app::run`. Recreating the loop after the menu panics (`EventLoop can't be recreated`). See `game/src/session.rs` and [ENGINE.md](../architecture/ENGINE.md).

## Main Menu

Left-aligned glass panel over the photo background: animated wheat title,
`F A R M S T E A D` subtitle, icon buttons with hover glow, key hints
(`↑ ↓ Enter Esc`), a swaying wheat field and drifting pollen along the bottom,
version badge bottom-right (`Game Version: ALPHA V1.0.<build>`).

| Entry | Action |
|---|---|
| **New Game** | New world in a fresh save slot (character select → generate) |
| **Continue** | Most recently played slot; subtitle `Save slot N · 2 hours ago`. **Greyed out with no saves** |
| **Load Save** | [Load Save panel](#load-save-panel). **Greyed out with no saves** |
| **Multiplayer** | [Host / Join](#multiplayer) |
| **Settings** | [SETTINGS.md](SETTINGS.md) |
| **Changelog** | Update list panel — [INGAME_CHANGELOG.md](INGAME_CHANGELOG.md) |
| **Quit** | Exit |

Disabled entries are skipped by Up/Down, ignore hover and clicks, and show
`No saved worlds yet`. The save folder is rescanned every second and whenever
the main menu is shown again, so deleting a world (in the panel or by hand in
the file manager) greys the buttons out without restarting.

## Load Save panel

Rows come from `saves::list_slots()` (newest played first). Each row: an empty
picture frame (placeholder landscape glyph), **Save slot N**, `Created 17 Dec 2026`,
`Played for 3 hrs 12 mins`, `Last played 2 hours ago`.

| Input | Action |
|---|---|
| Click | Select the row |
| Double-click (same row within 0.4 s) / **Enter** | Load it |
| **Load** / **Delete** | Act on the selection (greyed with no selection) |
| **Delete** (or `Del` key) | Overlay `Are you sure you want to delete this world? This can not be undone!` — red **Confirm**, green **Cancel** (Esc and the default focus = Cancel) |
| **Go Back** / **Esc** | Back to the previous menu |

Robustness: the list is re-read on open and every second (selection kept by slot
id). Before every load `saves::slot_exists` is checked; a world removed behind
the menu's back shows the popup `This world could not be found in the save folder!`
and the list refreshes. Deleting the last world closes the panel and returns to the
previous menu (Main Menu with Continue / Load Save greyed). From the Host box the
panel loads with `host: true`.

## Multiplayer

`Multiplayer` → **Host a game** / **Join a game** cards.

- **Host a game** → **Start a New Game** (`NewGame{host:true}`), **Continue**
  (`Continue{host:true}`, greyed with no saves), **Load Save** (the panel above,
  host mode).
- **Join a game** → tabs **Invite code** (`XXXXX-XXXXX`, auto-uppercase, live
  validation via `voxel_net::decode_invite`) and **Server IP** (IP + port, port
  prefilled `43933`; pasting `ip:port` fills both). A **Your name** field
  (prefilled from the profile, 4–16 letters/digits) is saved on connect.
  **Recent servers** (max 3 shown) join with one click. Connect →
  `profile::remember_server` + `MenuAction::Join{addr}`. Errors show inline in red.
- While a join runs the session calls `MenuSim::set_connecting(Some(..))`: a
  spinner popup with **Cancel** (`take_cancel_join`). `MenuSim::show_error` opens an
  OK popup (outdated host/client, unreachable host, vanished save, …).

Keyboard: Tab cycles fields, Enter connects, Esc goes back. Text fields support
Ctrl+A / C / V and caret/selection editing (`text_field.rs`).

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
| Resume | Close pause |
| **Invite a player** | Opens the invite popup (hosting starts on demand in single player) |
| Settings | Settings stack |
| Main Menu / **Leave Game** (guests) | Back to the main menu |
| Quit | Exit |

**Invite popup:** title, a read-only box with the code (`XXXXX-XXXXX`; Ctrl+A /
Ctrl+C work), a copy button (tick for a moment after copying), the LAN hint
`Same network? Use IP 192.168.x.x:43933`, the note that outside friends need TCP
port 43933 forwarded, and **Close**. While the public address is being looked up
the box shows an animated `Finding your public address…`; a failure shows the
reason in red. Every successful copy shows the toast `Invite code copied!`
(fades out). Esc closes the popup only.

Screenshots: `--ui-screen load-saves | load-saves-delete | mp-choice | mp-host |
mp-join | pause-invite` (fake data, no disk access except `pause-invite`'s sample code).

## Related

- [MAP_UI.md](MAP_UI.md) · [SAVES.md](SAVES.md) · [SETTINGS.md](SETTINGS.md) · [../multiplayer/UX.md](../multiplayer/UX.md) · [../gameplay/FARMING_SIM_LOOP.md](../gameplay/FARMING_SIM_LOOP.md)
