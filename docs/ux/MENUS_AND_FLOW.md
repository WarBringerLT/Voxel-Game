# Menus and player flow

Early product UX contract. Visual style is TBD; **structure and behaviour** are fixed for Stage 2 unless a docs PR changes them.

## High-level flow

```
[OS] → Launcher → Main Menu ⇄ In-Game
                      ↑           │
                      └─ Quit to Main Menu (from pause)
```

## Launcher

**Purpose:** process entry before the main menu (engine init, video mode, crash recovery notice).

**Behaviour**

1. Show brief splash / project name (no marketing wall).
2. Initialize renderer/audio with last-used settings (or safe defaults on first run).
3. If a previous session crashed mid-save, show a blocking notice: continue with last good save / open Load Save.
4. Hand off to **Main Menu** (do not auto-load into world except via explicit Continue later).

**Open question:** separate launcher executable vs in-process splash — default **in-process splash** until packaging needs a real launcher.

## Main Menu

Always available when not in a world (or after Quit to Main Menu).

| Entry | Visibility | Action |
|---|---|---|
| **New Game** | Always | Start new save flow (slot pick or auto slot) → load starter map → in-game |
| **Continue** | Only if ≥1 save exists **and** a “most recent” save is known | Load most recently written save → in-game |
| **Load Save** | Always (empty state if no saves) | Open save browser → load selected → in-game |
| **Settings** | Always | Open settings (same categories as in-game Options) |
| **Quit** | Always | Exit process (confirm if future “dirty settings” — default no confirm if nothing unsaved at menu) |

### Continue vs Load Save

- **Continue** = one-click resume of the newest `saved_at` slot (see [SAVES.md](SAVES.md)). Hidden when no saves.
- **Load Save** = explicit slot/file picker (shows name, timestamp, playtime, version). Use when the player wants an older slot.

If Continue’s target fails to load, show error and fall back to Load Save.

## In-game ESC pause overlay

Push a modal overlay; **freeze sim** (or step zero); audio duck optional.

| Entry | Action |
|---|---|
| **Continue** | Close overlay; resume |
| **Save Game** | Write current slot (or ask slot on first save) → toast success/fail; stay paused |
| **Options** | Open settings overlay (stack above pause or replace — default **stack**) |
| **Quit to Main Menu** | Confirm if unsaved changes since last save → unload world → Main Menu |

**Hard Quit to OS** is not on the pause root; available under Options → Quit Desktop, or Main Menu → Quit.

## Settings categories

Shared between Main Menu → Settings and Pause → Options:

| Category | Examples |
|---|---|
| **Video** | Resolution, fullscreen, VSync, render scale, LOD bias, shadow quality, FOV |
| **Audio** | Master / SFX / Music volumes |
| **Gameplay** | Invert Y, mouse sensitivity, gather magnet strength (if unlocked), units display |
| **Controls** | Rebind keyboard/gamepad; show current map |
| **Accessibility** | Subtitles (future), flash reduction, UI scale |
| **System** | Language (future), show FPS, Quit Desktop |

Apply video changes with **Apply** + confirmation timeout on resolution changes.

## Quit paths summary

| From | Path |
|---|---|
| Main Menu | Quit → exit process |
| Pause | Quit to Main Menu → unload → menu |
| Pause → Options → System | Quit Desktop → exit process (confirm) |
| In-game without pause | Not allowed for quit; must ESC first |

## Input

- ESC toggles pause when in-game and no higher modal is open.
- ESC closes the top settings layer first, then pause.
- Gamepad: Start/Options mirrors ESC; face button South confirms, East backs.

## Related

- Saves: [SAVES.md](SAVES.md)
- Stage 2 exit criteria: [../ROADMAP.md](../ROADMAP.md)
