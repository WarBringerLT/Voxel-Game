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

## Main Menu

| Entry | Action |
|---|---|
| **New Game** | `homestead_01` → slot → in-game (house, field, lawnmower, bunker silo) |
| **Continue** | Newest valid save |
| **Load Save** | Slot browser |
| **Multiplayer** | Username gate → Host / Join ([../multiplayer/UX.md](../multiplayer/UX.md)) |
| **Settings** | [SETTINGS.md](SETTINGS.md) |
| **Quit** | Exit |

Continue vs Load: unchanged. Missing stock map → error.

## ESC pause

| Entry | Action |
|---|---|
| Continue | Resume |
| Save Game | Host/SP only; force-settle → deltas |
| Options | Settings stack |
| Quit to Main Menu | Confirm if unsaved; peers “Leave Session” |

## Related

- [SAVES.md](SAVES.md) · [SETTINGS.md](SETTINGS.md) · [../multiplayer/UX.md](../multiplayer/UX.md) · [../gameplay/FARMING_SIM_LOOP.md](../gameplay/FARMING_SIM_LOOP.md)
