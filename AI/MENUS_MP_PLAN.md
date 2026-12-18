# Menus, save slots and multiplayer session — plan and contracts

Branch `feat/menus-saves-multiplayer`. Scaffold commit holds every shared
signature as a stub (`todo!("agent X")`). Coordinator: Opus. Workers: A–D.

## Owner requirements (all must be met)

| # | Requirement | Owner |
|---|---|---|
| R1 | Main menu redesigned: beautiful, custom, coherent with `theme.rs` (premium, colourful icons, tasteful animation) | B |
| R2 | **Load Save** panel: list of saves; each row has an empty placeholder picture slot, title `Save slot {n}`, created date, total play time, last played as relative text (`x mins / hours / days / months / years ago`) | B (+A formatters) |
| R3 | Double-click a row loads it. Single click selects. Bottom buttons: `Load`, `Delete`, `Go Back` | B |
| R4 | Delete → modal overlay `Are you sure you want to delete this world? This can not be undone!` with red `Confirm`, green `Cancel` | B |
| R5 | Zero saves → main menu `Load Save` (and `Continue`) disabled / greyed, not clickable | B |
| R6 | Deleting the last save inside Load Save closes it, back to main menu, button greyed | B |
| R7 | Saves deleted by hand while menus are open: list rescans (open + every 1 s); loading a vanished slot shows `This world could not be found in the save folder!` (menu side and boot-session side) | A, B, D |
| R8 | `Multiplayer` → choice `Host a game` / `Join a game` | B |
| R9 | Join: invite code **or** server IP + port (port prefilled `43933`); recent servers list for quick re-join ("add a server") | B (+A recent list) |
| R10 | Host: box `Start a New Game` / `Continue` / `Load Save`. New → character select → world generation (as today). Continue → most recently played slot. Load Save → the same Load Save panel, loading with `host: true` | B, D |
| R11 | In play, ESC pause has `Invite a player` → designed popup with the invite code in a read-only box (Ctrl+A selects all, Ctrl+C copies), copy-to-clipboard icon button, toast `Invite code copied!` on any copy | B (+D feeds code) |
| R12 | Invite code: IPv4 + port obfuscated with a game-only key, `A-Z0-9`, 10 chars as `XXXXX-XXXXX`, covers every IPv4 + port, has a check value | A |
| R13 | Client fetches its own public IPv4 from an HTTP API (no deps) for the invite code | A |
| R14 | Join: handshake → version check both ways (`Host/Server is outdated!` / `Your client is outdated! Please update and try again!`) → seed → generate/load cached world for that seed → load diffs (`WorldStatus`) → if no skin chosen for this seed, character select; default skin 1 sent at once so others render the joiner immediately | C, D |
| R15 | "Magic packets": compact binary gameplay packets, peer ids instead of names after join, quantised poses, batching | C |

## Architecture decisions

- **Embedded host.** The game itself listens on TCP `0.0.0.0:43933` when
  hosting (`net::NetHandle::host`). Guests connect straight to it. Same
  VXMP frame + `Hello`/`HelloAck` + world sync opcodes as the Python
  server, plus new gameplay opcodes (`voxel_net::game_msg`). The Python
  relay is untouched (it does not know the new opcodes yet — follow-up).
- Single player = no sockets. `Invite a player` in an offline session
  starts the host listener on the fly (the world becomes joinable).
- No encryption yet (cleartext, as WP-N01). The invite code is
  obfuscation, not security.
- Map image is **not** downloaded: the joiner renders it from the seed
  (deterministic), so `MapImageRequest` is never sent.
- Save slots: `<config>/saves/slot_NN/` holds every per-world file
  (clock, seed, wallet, inventory, progress, weather, fields, meta).
  `profile.json` (username, character, mp skins, recent servers) stays
  global. Joiners write into `<config>/saves/guest/`, wiped on each join.
- Pause does not freeze the clock while a net session is active.

## File ownership (never edit another worker's files)

| Worker | Files |
|---|---|
| A saves/invite/IP | `game/src/saves.rs`, `game/src/profile.rs`, `game/src/world_seed.rs`, `game/src/story.rs` (only `reset_for_new_game` if needed), `game/src/net/public_ip.rs`, `engine/crates/voxel-net/src/invite.rs`, `docs/ux/SAVES.md` |
| B menus UI | `game/src/menu.rs`, `game/src/pause.rs`, `game/src/menu_saves.rs`, `game/src/menu_mp.rs`, `game/src/invite_ui.rs`, `game/src/text_field.rs`, `game/src/clipboard.rs`, `game/src/theme.rs`, `game/src/ui_fx.rs`, `game/src/ui_draw.rs` (additions only), `game/Cargo.toml` (arboard), `game/src/main.rs` (only `UiScreen` / `--ui-screen` parsing and its `MenuShot` mapping), `docs/ux/MENUS_AND_FLOW.md` |
| C network | `engine/crates/voxel-net/**` except `invite.rs`, `game/src/net/mod.rs`, `game/src/net/host.rs`, `game/src/net/client.rs` (+ new files under `game/src/net/` except `public_ip.rs`), `docs/multiplayer/**` |
| D integration | `game/src/session.rs`, `game/src/loading.rs`, `game/src/overlay.rs`, `game/src/world_sync.rs`, `game/src/character_select.rs`, `game/src/clock.rs`, `game/src/weather.rs`, `game/src/crop_growth.rs` |
| Coordinator | `AI/*`, `PROGRESS.md`, changelog, merge fixes |

Rules: no `git` commands, no `cargo fmt --all` (run `rustfmt --edition 2024 <your files>`),
build with `cargo check -p voxel_game --tests` / `cargo test -p <crate> <filter>`,
`cargo clippy -p voxel_game --all-targets -- -D warnings` before finishing
(warnings from another worker's stub are not yours). Keep fixed
signatures; you may **add** items. Need a contract change → stop and report.

## Contracts (already in the tree as stubs)

- `menu::MenuAction { Quit, NewGame{host}, Continue{host}, LoadSlot{slot,host}, Join{addr} }` +
  `enters_play / is_new_world / loads_save / hosts / is_join`.
- `MenuSim::show_error(msg)`, `MenuSim::set_connecting(Option<String>)`,
  `MenuSim::take_cancel_join() -> bool` (B implements; D calls).
- `pause::PauseState { net_role: PauseNetRole, invite: InviteState, .. }`,
  `PauseOutcome::InviteRequested` (B emits once when the popup opens; D
  fills `invite`). `menu::draw_pause_overlay(ui, w, h, &PauseState, settings)`.
- `saves::*` (A) — see `game/src/saves.rs`.
- `profile::save_username`, `mp_skin(seed)`, `set_mp_skin(seed, id)` (A).
  A also adds `profile::recent_servers() -> Vec<SocketAddrV4>` and
  `profile::remember_server(SocketAddrV4)` (newest first, max 6).
- `voxel_net::{encode_invite, decode_invite, InviteError}` (A).
- `net::public_ip::{PublicIpLookup, LookupState, local_lan_ipv4}` (A).
- `net::{NetHandle, NetEvent, Pose, HostConfig, JoinError, NetRole, PeerId}` (C) — see `game/src/net/mod.rs`.

## Invite code (A)

48-bit payload `ip << 16 | port` → 4-round keyed Feistel over two 24-bit
halves (key compiled in) → `N = obf * 12 + check` where
`check = mix(payload) % 12` → base-36, 10 digits (`12·2^48 < 36^10`) →
`XXXXX-XXXXX`. Decode: uppercase, strip spaces/dashes, 10 chars, range,
check, un-Feistel.

## Gameplay packets (C) — new opcodes, little-endian

| Op | Name | Dir | Body |
|---|---|---|---|
| 0x0070 | ClientVersion | G→H | build u32 |
| 0x0071 | VersionVerdict | H→G | host_build u32, ok u8 (host closes after ok=0) |
| 0x0080 | PlayerJoined | H→G | id u8, character u8, name_len u8, name |
| 0x0081 | PlayerLeft | H→G | id u8 |
| 0x0082 | SkinChange | G→H: character u8 · H→G: id u8, character u8 |
| 0x0083 | PoseUpdate | G→H | x,y,z i32 (1/16 cube), yaw u16, flags u8 |
| 0x0084 | PoseBatch | H→G | count u8, then per player id u8 + PoseUpdate body (16 B) |
| 0x0051 | SessionEnd | H→G | reason u8 |

Poses 20 Hz, batched; names travel once (PlayerJoined), then ids only.

## Status

- [x] A · [x] B · [x] C · [x] D · [x] fmt/clippy/workspace tests, shots, changelog (build 133). Not play-tested; two-machine join untested.
