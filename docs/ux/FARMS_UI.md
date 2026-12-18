# Farms UI, name tags, player markers, dev-menu access

Code: `game/src/{farms_ui,nametags,map_ui,hud,dev_menu,pause,theme,ui_fx}.rs`. Plan: `AI/FARMS_MP_PLAN.md`.

- **Farms panel** (`farms_ui`): fed a plain `FarmsView`, answers `FarmsOutcome::{None, Close, Command(voxel_farms::Command)}`. Tabs My Farm / All Farms / Invites (Tab key cycles, Esc closes the modal, then rename, then the panel). Visitors get a hero, create-farm form with live name validation (3–24 chars) and invitations. Permission tables are pure fns (`member_actions`, `leave_block`, `disband_block`). Disabled buttons show their reason in the footer on hover; every action is disabled while `view.pending`.
- **Name tags** (`nametags`): `project` inverts `CameraSnapshot::primary_ray_dir`; bold cyan on a 45 % black plate, sorted far to near, fade in the last 10 % of range.
- **Markers** (`map_ui::draw_player_markers`, `hud::draw_compass_players`): farm-coloured arrow with white outline and name; stale = grey "(last seen)"; minimap clamps to the rim. Land card: `draw_land_card` + `MapView::land_tick` → `LandAction`.
- **Dev menu access** (`dev_menu::DevAccess`): Host checkbox (default off), GuestLocked banner + disabled buttons + no actions, GuestAllowed banner. Guest actions travel as `encode_action` / `decode_action` bytes (engine kinds have no serde).
- **Screenshots**: `--ui-screen farms-visitor|farms-mine|farms-invites|farms-confirm|map-land|dev-locked|nametags` (painted by `ui_fx::draw_demo` from `UiDraw::encode`).
