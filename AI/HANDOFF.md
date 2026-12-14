# Handoff

## Current

- **`main`** tip includes wider sunflower heads and solid field stalks (#82). This branch tilts grown sunflower heads 45 degrees toward the sunrise, thickens the seed center, and makes the heads a little smaller. Barn size, farm envelope, shop buying, jump, and the compass stay as on `main`.
- **Memory rule:** the full farm needs several GB of RAM. Tests and captures still use `MapRegion` (`build_walkable_map_region`); `full_farm` stays `#[ignore]`. The 2.6 M brick GPU window streams; the larger farm does not stay fully resident on the RTX 3060.
- **World cache:** bump `voxel_walkable_map::GENERATOR_VERSION` whenever generation output changes, or players keep the old stored farm. Current generator version is **24** (grown sunflower heads tilt toward the sunrise, the seed center is three cubes thick, and the heads are a little smaller).

## Read first (new agents)

1. [STAGE1_ASTAR_HANDOFF.md](STAGE1_ASTAR_HANDOFF.md)  
2. [../docs/STAGE1_VERTICAL_SLICE.md](../docs/STAGE1_VERTICAL_SLICE.md)  
3. [USER_REQUIREMENTS.md](USER_REQUIREMENTS.md) · [DECISIONS.md](DECISIONS.md)  
4. Claim a WP in the table below before coding.

## Next

1. **WP-CH player characters:** crate P0–P2 done on branch
   `feat/wp-ch-player-characters` (`engine/crates/voxel-character`); next
   P3+ = game integration (select UI, persistence, first-person body).
1. FPS drops: streaming hitches optimised 2026-12-13; owner to re-check the F3 table. Known next: column-grid re-lay when driving into new ground (re-sends the whole grid + residue, `ColumnSkipGrid::ensure_contains`); world pass 23 ms at 2560×1369.
1. On the owner PC: first New Game (generate + store) and second (cache load) times; FPS while running / driving (no restream hitch expected); try Render Scale 75 %; drive the tractor round the farm (collisions, slopes, fuel); `voxel_game --play-shots shots/` for a quick visual check.
1. Re-verify 3060 farm FPS after #60/#61.  
2. **E11** 3060 acceptance.  
3. S02 after S01; MP: N01b session crypto (N03 Hello client is on `main`).

## Claims

| Agent / human | WP | Notes |
|---|---|---|
| OpenCode session `qwen4` | F3 gated collection | branch `perf/f3-gated-collection` — **PR #101** (`ecdddbe` + memory): timing collection (prof markers, GPU stamps, sampler, spike log) gated on F3 visibility; full suite green; owner in-game check pending |
| OpenCode session `qwen4` | WP-CH01..04 (crate P0–P2) | branch `feat/wp-ch-player-characters` — **Merged** via PR #99 (`140386b`): crate + P3 first-person body + P4 select screen; fix round was owner-tested |
| Cloud agent `0723` | VG-67 shop buying screens | branch `cursor/shop-buy-screens-0723` — buy catalogs at the three roadside shops; confirm spends the wallet |
| Cloud agent `5287` | VG-63 more tractor models | branch `cursor/more-tractor-models-5287` — utility, mower and field tractors in the current look; front and rear hitch points; map, barn and shops untouched |
| Cloud agent `0eaa` | VG-50 marcher skip wins | **Merged** #60 (`97eff82`) — up-facing heightfield early, off-map jump, far macro-AO skip |
| Cloud agent `6883` | birch redesign (#61) | **Merged** #61 (`681f203`) — junopii-style forks + cut-in clumps; SolidCrownSpec clippy |
| Cloud agent `6883` | birch/oak bubble fix | **Merged** #59 (`11c3564`) — original puffs ~12% tighter; spruce untouched |
| Cloud agent `6883` | VG-49 canopy + wheat hollow | **Merged** #58 (`204d74f`) |
| Claude session `018Y` | farm map v2 + atlas scale-up | branch `claude/bigger-farm-map` — designed 117 × 78 m farm, slope walking, 4× fine LOD, growable atlas; **needs 3060 perf + load-time check** |
| Claude session `018Y` | rendering overhaul ("looks flat") | **Merged** #51 |
| Cloud agent `56d0` | farm height / sawtooth fix | follow-up — peaks ≈1–1.4 m; dial back flatten/sun/fog |
| Cloud agent `56d0` | walkable farm look | **Merged** #49 (`616e0c3`) — VG-47 4× pad (peaks too short) |
| Cloud agent `0860` | marcher sky/height skips | **Merged** #48 (`6fb76c1`) — VG-46 XZ sky skips + LOD ring2 |
| Cloud agent `3ecf` | menu → walkable EventLoop | **Merged** #47 (`9894cf6`) — VG-45 single `app::run` |
| Cloud agent `bae9` / `f504` | horizon FP framing | **Merged** #46 (`98acdd3`) — VG-44 cam basis rays |
| Cloud agent `bae9` / `f504` | standing eye + grass look | **Merged** #45 (`9de3cf1`) — VG-43 |
| Cloud agent `cd6a` | WP-E03 | **Merged** #25 (`ea0b86f`) — height map in `voxel-bricks` |
| Cloud agent `ae43` | WP-C02 | **Merged** #29 (`686d93a`) — `voxel-homestead` / `homestead_01` SE campus fixture |
| Cloud agent `623a` / `ad98` | player ground collision | **Merged** #40 (`e267a5f`) — VG-41 fall-through fix |
| Cloud agent `e9c1` | WP-E09 | **Merged** #39 (`d762c2c`) — leave-world entity cubes; VG-34 |
| Cloud agent `7e6a` | WP-E10 | **Merged** #35 (`82a2f83`) — cascades default; Ray taps/Off stubs |
| Cloud agent `3439` | FP orientation / NDC Y | **Merged** #37 (`854c458`) — VG-40; march NDC Y only |
| Cloud agent `8acc` | WP-E08 | **Merged** #36 (`e5ecd03`) — LOD ring 1 (2×/1× + hysteresis) |
| Cloud agent `bad4` | WP-E05 (full) | **Merged** #32 (`e6c72bf`) — `engine/crates/voxel-upload` |
| Cloud agent `1af5` | walkable camera miss | **Merged** #34 (`232573f`) — demo off-map + look-down; VG-38 |
| Cloud agent `814b` | WP-E07 | **Merged** #28 |
| Cloud agent `a314` | blank walkable render | **Merged** #30 (`8ca7e9ef`) — page-table hash + far-plane fog |
| Cloud agent `9acf` | WP-S01 | **Merged** #24 (`6fea59b`, `voxel-stream`) |
| Cloud agent `6fba` | WP-U01 | **Merged** #26 (`0e6e772`) |
| Cloud agent `ae23` | WP-E12 (crate first) | `engine/crates/voxel-perf-hud`; PR #17. F3/window wire blocked on WP-E04 |
| Cloud agent `198d` | WP-E02 | **Merged** `ab00185` (`voxel-bricks`) |
| Cloud agent `d5f2` | WP-E01 | **Merged** `edc3cc5`; bring-up lock **merged** #11 |
| Cloud agent `a0ba` | WP-C01 | **Merged** `b1a0fa4` |
| Cloud agent `18b3` | WP-T01 | **Merged** `fac0f62` |
| Cloud agent `1fc1` | WP-N01 | **Merged** `8d31a9e`; next N01b |
| Cloud agent `6f8d` | WP-N03 | **Merged** #14 (`voxel-net` Hello client) |
| Cloud agent `8464` | CI | **Merged** `b87f2b4` |
| _(PR #12)_ | D27 unique usernames | **Merged** `a534597` |
| Cloud agent `7095` | WP-I01 | **Merged** #23 (`004907f`) |

## Do not

- Start G* before E06 + C02 + U01 (walkable I01 is allowed first without C02/U01)  
- Shrink `homestead_01` envelope below **1280²**  
- Introduce Bevy/Unity as the product stack  
- Edit `.github/` unless you own the CI package  
