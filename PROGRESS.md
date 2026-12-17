# PROGRESS

## Goal
Main menu redesign, save slots + Load Save panel, Multiplayer host/join menus, pause "Invite a player" with invite codes, and an in-game multiplayer session (embedded host + join client). Branch `feat/menus-saves-multiplayer`, build 133.

## Decisions
- Full requirement list, architecture and file ownership: `AI/MENUS_MP_PLAN.md`.
- Embedded host in the game (TCP 43933), VXMP frames, new opcodes 0x0070–0x0084; Python relay unchanged.
- Invite code = keyed Feistel over IPv4+port + check value, base-36, `XXXXX-XXXXX`.
- Per-world files live in `saves/slot_NN/`; joiners use `saves/guest/`.

## Key code
- `game/src/saves.rs`, `profile.rs` — slots, meta, migration, formatters.
- `game/src/menu.rs`, `menu_saves.rs`, `menu_mp.rs`, `invite_ui.rs`, `text_field.rs`, `clipboard.rs`, `pause.rs` — UI.
- `game/src/net/{mod,host,client,wire,public_ip}.rs`, `voxel-net/src/{game_msg,invite,io}.rs` — network.
- `game/src/session.rs`, `loading.rs` (`JoinPlan`), `overlay.rs` (`set_remote_players`) — integration.

## Done
- fmt, workspace clippy `-D warnings` clean; workspace tests green except pre-existing `voxel-vehicle` `drives_up_a_hill_instead_of_hitting_it`; server + voxelize Python tests pass.
- Menu screenshots checked under lavapipe (`/home/claude/shots/`).

## Failed
- Capturing the pause screen in real play under xvfb stalls in loading (lavapipe speed); invite shot renders over the menu scene instead.

## Next
- Owner play-test: new game/continue/load/delete, host + join on two PCs, invite code with port forwarding.
- Follow-ups: vehicles/field live sync, shared wallet, encryption, Python relay support for new opcodes.
