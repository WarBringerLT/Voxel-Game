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

Host flow shows local IP hint when possible. Join shows connection errors plainly (timeout, full, bad user, version mismatch). Full, bad user and version mismatch come from `HelloReject` reason codes 2, 3 and 1 ([PACKET_DESIGN.md](PACKET_DESIGN.md#handshake-wire-format-proto-10-byte-exact)); any other reason, or a connection that closes without a reply, shows a generic connection error.

## In-session

- ESC pause on host: Save still host-only; “Stop server / return to menu” ends session for all.  
- Peers: ESC → Leave Session → Main Menu (world continues for others).  
- HUD: other player names; capacity liters on vehicles.

## Related

- [ARCHITECTURE.md](ARCHITECTURE.md) · [PROTOCOL.md](PROTOCOL.md)
