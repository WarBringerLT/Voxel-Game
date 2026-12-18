# Farms (companies), shared economy and full multiplayer sync — plan

Branch `feat/farms-mp-sync` (base main 801b332, PR #134 merged). Coordinator:
Opus. Wave 1 workers W1–W3 run in parallel; wave 2 worker W4 integrates.
Prior plan: `AI/MENUS_MP_PLAN.md`.

## Owner requirements

| # | Requirement | Owner |
|---|---|---|
| F1 | Joining by invite code never shows the IP (connecting text "Attempting to establish connection...", recent servers show the code) | done (coordinator) |
| F2 | Refused: "If you're guaranteed that this is a correct code the host needs to port forward port 43933 as connection was refused!" | done (coordinator) |
| F3 | Name tags over players **and NPCs**, Minecraft-like: **bold cyan** text on a dark rounded plate slightly wider than the text, always facing the camera, `"[Farm Name] name"`; shown up to *render distance − 2 chunks* (see decisions) | W3 draw, W4 data |
| F4 | Other players on **minimap, full map and compass**: icon + name at the live / last reported position | W3 draw, W4 data |
| F5 | Quests shared: one host-authoritative quest log, any player can progress it; guests never stuck on the welcome step | W1 helpers, W4 wiring |
| F6 | Farms: create (own name), rename any time (Leader), open join vs invite only, send / receive / accept / decline / cancel invites (Supervisor+ send), ranks Leader / Supervisor / Member, promote/demote (Leader only), kick (Leader: anyone; Supervisor: Members), transfer leadership, leave, disband (Leader; never the homestead farm) | W1 logic, W3 UI |
| F7 | Money per farm. New farm starts with **£10,000**. Members spend only on consumables/services and **leases** (cap per player: Member 5, Supervisor 20, Leader 100); Supervisor+ buy/sell vehicles, equipment and land | W1 |
| F8 | Land per farm, bought/sold on the map; FS work rights: tools do nothing on land your farm doesn't own; homestead fields permanent (never sold) | W1 logic, W2 gate, W3 map UI, W4 wiring |
| F9 | Vehicles per farm (FS): only members of the owning farm drive/use them; one driver per vehicle (host-arbitrated seats); live driving sync incl. towed implements, headers, fills; field work replicated on every client | W2, W4 |
| F10 | Visitors: a player without a farm can walk only (no driving, buying, field work); the Farms panel opens on first join | W3, W4 |
| F11 | Weather (rain/snow/wetness) and the clock come from the host; host F8 weather/time changes appear for everyone | W4 (W2 transport) |
| F12 | Host F8 checkbox "Allow other players to use the developer menu", **off by default**. Guests may open F8; while off every action is disabled and refused by the host; when on, guest actions are applied by the host | W3 UI, W4 logic |
| F13 | Magic packets: compact binary for every new message; names/strings never repeated per tick | W2 |
| F14 | Robust: host validates everything (permissions, money, prices from its own catalog), guests never trusted; reconnects keep membership (by name); all state saved in the host slot | all |

## Decisions

- **Authority**: host (or single player) owns `economy::Economy` (farm registry + per-farm assets), the quest log, clock, weather, vehicle roster and seats. Guests send requests, receive snapshots. Single player runs the same code with a local authority — one path.
- **Identity** = network username (unique per session, case-insensitive). Membership persists by name in the host's save.
- **Homestead farm** (id 1) is created with the world, named "{host}'s Farm", host Leader, owns the permanent starter fields and all starter equipment, starts with today's starting wallet (old saves migrate wallet/inventory/leases into it).
- **Name tag range**: view-distance build radius (`ViewDistance::params().load_m`) minus 2 open-world chunks (2 × 32 m), at least 24 m. Tags drawn on the HUD layer (always on top), hidden for the local player and for players driving (tag sits over the cab instead: use the train position).
- **Vehicles**: stable `VehicleId`s (starter set fixed ids, later spawns from 1000 up, assigned by the host). Driver's client simulates its train and streams `TrainState` at 20 Hz; other clients show it kinematically. Field work is replicated by replaying the driver's `voxel_field` calls (`FieldOp`). Extra vehicles of non-homestead farms are spawned at the shop apron and saved by the host (`vehicles.json`).
- **One harvester per world** if generalising `Machinery::combine` is too large (W2 decides; the shop then refuses a second one with a clear message).
- **Prices**: host computes from its catalogs; guests send item references.
- **Persistence (host slot)**: `farms.json` (EconomyState), `vehicles.json` (roster extras + owners), existing files otherwise.

## File ownership

| Worker | Files |
|---|---|
| W1 economy | `engine/crates/voxel-farms/**`, `game/src/economy.rs`, `game/src/shop.rs`, `game/src/story.rs`, `game/src/profile.rs` (wallet/migration only), `game/src/farm.rs`, `docs/gameplay/FARMS_AND_ECONOMY.md` (new) — and in `game/src/session.rs` **only** the call sites that stop compiling because of W1 signature changes plus creating `Economy` in `WalkablePlay` |
| W2 sync | `engine/crates/voxel-net/**`, `game/src/net/**` (not `public_ip.rs`), `game/src/vehicle_net.rs`, `game/src/machinery.rs`, `game/src/combine.rs`, `game/src/drive.rs`, `docs/multiplayer/**` |
| W3 UI | `game/src/farms_ui.rs`, `game/src/nametags.rs`, `game/src/map_ui.rs`, `game/src/hud.rs`, `game/src/dev_menu.rs`, `game/src/pause.rs`, `game/src/theme.rs`, `game/src/ui_fx.rs`, `game/src/ui_draw.rs` (additions), `game/src/main.rs` (`UiScreen` only), `docs/ux/FARMS_UI.md` (new) |
| W4 integration (wave 2) | `game/src/session.rs`, new `game/src/world_net.rs`, `weather.rs`, `clock.rs`, `overlay.rs`, `loading.rs`, `world_sync.rs`, `field_hud.rs`, `character*.rs` |

Rules: never edit another worker's files; no `git`; no `cargo fmt --all` (use `rustfmt --edition 2024 <files>`); fixed contract signatures stay (you may add). Build `cargo check -p voxel_game --tests`; another worker's `todo!()` stub may panic in tests — test your own code with your own fixtures.

## Contracts (in the tree as stubs)

- `voxel_farms::*` (W1) — `engine/crates/voxel-farms/src/lib.rs`.
- `economy::*` (W1) — `game/src/economy.rs`.
- `net::GameMsg`, `NetEvent::Msg { from, msg }`, `NetHandle::{send, send_to, my_id, names}` (W2) — `game/src/net/mod.rs`; `voxel_net::game_msg::{TrainState, TrainPart, FieldOp}`.
- `vehicle_net::*` (W2) — `game/src/vehicle_net.rs`.
- W3 adds (exact names, used by W4):
  - `farms_ui::{FarmsView, FarmsUi, FarmsOutcome}`: `FarmsUi::new()`, `open(&mut self)`, `close`, `is_open`, `tick(&mut self, step, surface, &FarmsView) -> FarmsOutcome` (`None | Close | Command(voxel_farms::Command)`), `set_status(text, ok)`, `draw_farms(ui, w, h, &FarmsUi, &FarmsView, time)`. `FarmsView` is plain data W3 defines (me, is_host, my farm card with members/ranks/online/leases-of-cap, outgoing invites, all farms, incoming invites, online players, pending flag).
  - `nametags::{NameTag, draw_name_tags}`: `NameTag { head: [f32; 3], text: String }`; `draw_name_tags(ui, screen, camera: &CameraSnapshot, fov_y_deg: f32, tags: &[NameTag], max_dist_cubes: f32)`.
  - `map_ui::{PlayerMarker, draw_player_markers}`: `PlayerMarker { pos: [f32; 3], yaw: f32, name: String, colour: theme::Color, stale: bool }`; `draw_player_markers(ui, t: &MapTransform, markers, minimap: bool)`.
  - `hud::draw_compass_players(ui, screen, yaw, me: [f32; 3], markers: &[map_ui::PlayerMarker])`.
  - `map_ui::{LandInfo, LandAction}` + `MapView::land_tick(&mut self, input, screen, info: Option<&LandInfo>) -> Option<LandAction>` and `draw_land_card(ui, screen, info, &MapView)`; `LandInfo { field, area_ha, owner: Option<String>, owner_colour, mine, permanent, price_pence, sell_pence, can_buy, can_sell, reason: Option<String> }`, `LandAction::{Buy(u16), Sell(u16)}`.
  - `dev_menu::DevAccess { Full, Host { allow_guests: bool }, GuestAllowed, GuestLocked }`, `DevMenu::set_access(DevAccess)`, new `DevAction::AllowGuestDev(bool)`; `DevAction` gets serde derives where its fields allow.
  - `pause::PauseOutcome::OpenFarms` (new "Farms" item).

## Messages (W2 wire, compact)

`GameMsg` variants and routing are documented on the enum. Hot path: `Train` (quantised, ~40 B + 28 B per part) and `FieldOps` (batched per tick) — no strings. Snapshots (`EconState`, `QuestState`, `VehicleRoster`, `Clock`, `Weather`) are postcard bodies, sent on change (+ slow refresh).

## Status

- [x] W1 · [x] W2 · [x] W3 · [x] W4 · [x] fmt, workspace clippy, workspace tests (except pre-existing voxel-vehicle hill test), Python tests, boot smoke, build 135. Not play-tested; two-machine sync untested.
- Limits: one harvester and one header per model per world; parked-vehicle roster refresh every 10 s; K for Farms is hard-coded.
