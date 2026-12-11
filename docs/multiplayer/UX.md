# Multiplayer UX

English UI. Extends [../ux/MENUS_AND_FLOW.md](../ux/MENUS_AND_FLOW.md).

## Main Menu addition

| Entry | Action |
|---|---|
| **Multiplayer** | Enter multiplayer gate (below) |

Order suggestion: New Game, Continue, Load Save, **Multiplayer**, Settings, Quit.

## Username gate

First time entering Multiplayer (or if no username stored):

1. Prompt: choose username.  
2. Rules: **4–16** characters, charset `^[A-Za-z0-9]+$` only.  
3. Persist in local config (`settings.json` or `profile.json`).  
4. Later: **Change username** from Main Menu (e.g. under Multiplayer or Settings → Profile).

Invalid input: inline error, do not proceed.

## Multiplayer submenu

After username OK:

| Entry | Action |
|---|---|
| **Host a server** | Start/ensure Python server (or attach); host announces session with `homestead_01` (+ optional save); wait for peers; **Start** when ready (host can play alone) |
| **Join a server** | Fields: **IP**, **Port** (default **43933** prefilled) → Connect |
| **Back** | Main Menu |

Host flow shows local IP hint when possible. Join shows connection errors plainly (timeout, full, bad user, version mismatch). Full, bad user and version mismatch come from `HelloReject` reason codes 2, 3 and 1 ([PACKET_DESIGN.md](PACKET_DESIGN.md#handshake-wire-format-proto-10-byte-exact)); reason 7 opens the rename prompt below instead of an error line; any other reason, or a connection that closes without a reply, shows a generic connection error.

## Name already taken

**LOCKED (owner, D27).** Two players on one server cannot share a username. The server side is built (WP-N01); this section is the whole contract for the client side (WP-U05).

### When it appears

A connection attempt gets `HelloReject` with reason **7** (`USERNAME_TAKEN`). This can happen on **Join a server**, and on **Host a server** when it attaches to a server that already has players. The server has refused the join and closes the connection; the client closes its socket and shows the prompt below instead of an error line.

Names collide without regard to letter case: `Bob1` is taken if `bob1` is connected.

### Prompt

A modal over the multiplayer menu. Nothing behind it can be used while it is open.

| Element | Content |
|---|---|
| Message | `The name "<name>" is already taken on this server.` where `<name>` is the username the client just sent |
| Text field | Label `New name`. Prefilled with the refused name, focused, text selected. At most 16 characters |
| Button | `Disconnect` |
| Button | `Change & Connect` |

These two buttons are the only ones: no Back, Cancel, Retry or close box. Enter does what `Change & Connect` does; Esc does what `Disconnect` does.

### Disconnect

Gives up this join. The prompt closes and the player is back on the screen the attempt started from (the Join screen with IP and Port still filled in, or the Multiplayer submenu for Host). No new connection is made. The saved username does not change.

### Change & Connect

1. Check the field with the username gate rule: 4–16 characters, `^[A-Za-z0-9]+$`. If it fails, show the same inline error as the username gate on the prompt, keep the prompt open, connect to nothing and save nothing.  
2. If it passes, open a **new** TCP connection to the **same IP and port** as the refused attempt and send `Hello` with the new name. Until the attempt ends, the field and both buttons are disabled and the prompt shows `Connecting…`. The attempt uses the same timeout as a normal Join.  
3. Then, by result:

| Result | What the client does | Saved username |
|---|---|---|
| `HelloAck` | Closes the prompt and carries on exactly as after a normal successful connect | **Replaced** by the new name |
| `HelloReject` reason 7 again | Keeps the prompt open with the message now naming the new name; the field keeps that name, selected | Unchanged |
| Anything else: full, bad user, version mismatch, timeout, generic error | Closes the prompt and shows that error where a normal Join would | Unchanged |

Typing the refused name again is allowed and simply tries again; its holder may have left. The client does not compare the new name with the old one.

### Saved username

The profile has one saved username (username gate above). It changes in this flow only at the `HelloAck` row: once a server has accepted the new name, that name is written to the same place the username gate writes it, and it is the name sent on every later Host and Join until the player changes it again. `Disconnect`, a failed check, and a failed attempt all leave it as it was.

The owner's wording says "rename" and "Change", and the profile has no per-server names, so the rename is permanent. If the owner wants the new name to apply to this one session only, this row and this paragraph are the only things that change.

## In-session

- ESC pause on host: Save still host-only; “Stop server / return to menu” ends session for all.  
- Peers: ESC → Leave Session → Main Menu (world continues for others).  
- HUD: other player names; capacity liters on vehicles.

## Related

- [ARCHITECTURE.md](ARCHITECTURE.md) · [PROTOCOL.md](PROTOCOL.md)
