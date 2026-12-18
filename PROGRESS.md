# PROGRESS

## Goal
Branch `feat/farms-mp-sync`: farms/economy + full multiplayer sync. Wave 2 (W4 integration) wired everything in `session.rs`. Plan: `AI/FARMS_MP_PLAN.md`.

## Decisions
- Glue lives in `game/src/world_net.rs` (child module of `session`, like `dev_menu`): pure fns + `MsgSink`/`dispatch` per role + `impl WalkablePlay` (world_tick, world_inbound, apply_guest_dev).
- Farms panel key K is hard-coded (not a rebindable BindAction).
- Host Vacate message reused H→G as "your seat was refused/ended".
- Guest F8: Local actions run locally, Remote ones go as DevCommand (ApplyTimeOf/ApplyDateOf carry the draft); host applies at the guest's pose (`dev_actor`).

## Key code
- `world_net.rs`: SeatTable, build_farms_view, build_land_info, rights_from, blocked_vehicles, dev_route/host_accepts_dev, name_tags/player_markers, clock/weather codecs.
- `session.rs`: net_tick (events → world_inbound), world_tick call in the play block, Farms panel block, land_tick, render of tags/markers/farms.
- `dev_menu.rs`: DevAction::ApplyTimeOf/ApplyDateOf, dev_actor in viewer/place_ahead; `economy.rs`: dev_add_money_for.

## Done
- fmt, clippy -D warnings clean; `cargo test -p voxel_game` (320), voxel-farms, voxel-net green; 20 world_net unit tests.

## Failed
- Nothing known. No two-machine play test done.

## Next
- Owner play-test host+guest; screenshots; changelog/bundle (coordinator).
- Gaps: second harvester/header for another farm is not placed (money spent); relayed guest FieldOps are not host-checked for other guests; open-world fields have no area so can't be bought.
