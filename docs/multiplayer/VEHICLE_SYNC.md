# Vehicle sync notes (`game/src/vehicle_net.rs`)

- **Ids**: starter tractor 1, combine 2, starter implements 10 + `ImplementKind::ALL` index, headers 100 + `HEADERS` index (dev 500 +), everything spawned later from 1000 (host allocates; ids follow a tractor when it swaps with the active one).
- **Remote trains**: `apply_train` marks vehicles remote; `Machinery::tick` skips physics, towing, wear and field work for them and `tick_remote` glides them (snap > 8 m, 5 s timeout). Remote implements are not `attached` locally.
- **Entering**: `Tractor::enter` / `Combine::enter` refuse when blocked or remote and `tick` shows the reason as `machinery.notice`; `take_parked` does the same.
- **Field work**: bars are snapped, rights-gated per slice (cells without a field are never refused) and recorded once `take_field_ops` has been called. Host: use `replay_field_ops_checked` for guest ops.
- **One** combine and one header per model exist; `spawn_for_farm` returns `None` for a second.
- **Persistence**: `save_extras` / `load_extras` (`vehicles.json`).
