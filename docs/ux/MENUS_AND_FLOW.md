# Menus and player flow

Early product UX contract. Visual style TBD; **structure and behaviour** fixed for Stage 2 unless a docs PR changes them. UI language: **English only** (**LOCKED**).

## High-level flow

```
[OS] → In-process splash → Main Menu ⇄ In-Game
                              ↑           │
                              └─ Quit to Main Menu (from pause)
```

## Splash / boot (**LOCKED**: in-process, not a separate launcher)

Same process as the game ([SETTINGS.md](SETTINGS.md)):

1. Splash / project name while device, threads, and settings init (NVIDIA GPU from day one).  
2. Crash-recovery notice if last session failed mid-save.  
3. Hand off to **Main Menu** (never auto-enter world except via Continue).

## Main Menu

| Entry | Visibility | Action |
|---|---|---|
| **New Game** | Always | Pick **stock map** → pick/overwrite slot → in-game |
| **Continue** | If ≥1 valid save | Load newest `saved_at` → in-game |
| **Load Save** | Always | Slot browser (name, map, time, playtime) → load |
| **Settings** | Always | Full settings ([SETTINGS.md](SETTINGS.md)) |
| **Quit** | Always | Exit process |

### Continue vs Load Save

- **Continue** = newest valid save; hidden if none; on failure → Load Save.  
- **Load Save** = explicit picker including `stock_map_id` display name.

### New Game map pick

At least two stock maps eventually: `blank_farm`, `starter_homestead` (ids TBD in content). Saves store `stock_map_id` only — [WORLD_AND_SAVES.md](../architecture/WORLD_AND_SAVES.md).

## In-game ESC pause overlay

Freeze sim; audio duck optional.

| Entry | Action |
|---|---|
| **Continue** | Resume |
| **Save Game** | Force-settle debris → write **delta** save → toast; stay paused |
| **Options** | Settings stacked above pause |
| **Quit to Main Menu** | Confirm if unsaved → unload → Main Menu |

Quit Desktop: Options → System, or Main Menu → Quit.

## Settings

Categories and engine knob mapping: **[SETTINGS.md](SETTINGS.md)** (render distance, fog, sunbeams, clouds, shadows, etc. as real sliders/dropdowns).

## Input

- ESC toggles pause; closes top settings layer first.  
- Gamepad: Start mirrors ESC; South confirm, East back.

## Related

- [SAVES.md](SAVES.md) · [SETTINGS.md](SETTINGS.md) · [../ROADMAP.md](../ROADMAP.md)
