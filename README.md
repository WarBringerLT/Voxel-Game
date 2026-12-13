# Voxel-Game

Farming sim on a custom cube-first voxel engine. The world is built from inch cubes in 8³ bricks and drawn with a wgpu ray marcher. The playable farm on `main` is `walkable_test_01` (about 304 × 203 m). Stock map `homestead_01` keeps the locked 1280 × 1280 m envelope and is not the map New Game loads yet.

## Stack

- Rust workspace, edition 2024, Rust 1.87 or newer
- Engine: custom wgpu marcher (Vulkan), 8³ bricks, LOD rings, cascaded shadows
- Game: `voxel_game` (menus, walkable farm, tractor, implements, map)
- Session server: Python, TCP port 43933, no login auth
- Reference machine: RTX 3060 6 GB laptop, Ryzen 5600H, 10–24 GB game RAM

## Build and run

```
cargo build --release
cargo test --workspace
```

The binary is `target/release/voxel_game` (`voxel_game.exe` on Windows). Needs a Vulkan driver. `--require-nvidia` fails unless a discrete NVIDIA GPU is selected.

```
voxel_game
voxel_game --walkable
```

Windows helpers: `scripts/windows/pull_latest.bat` and `scripts/windows/build_release.bat`. See `scripts/windows/README.md`.

Useful flags: `--frames`, `--seconds`, `--capture`, `--ui-screen`, `--play-shots`, `--test-map`, `--regen-map`, `--no-vsync`, `--width`, `--height`. Details are in `game/README.md`.

## Launcher, menu, settings

Startup stays in one process: a short splash, then the Main Menu. The menu photo is `assets/ui/main_menu.jpg`.

| Item | What it does now |
|---|---|
| New Game | Loads or generates the walkable farm and enters play |
| Continue | Loads the stored farm (delta saves are not written yet) |
| Load Save | Stub |
| Multiplayer | Stub. Host/Join and the rename prompt are not in the client yet |
| Settings | Video, Audio, Controls. Changes apply immediately. Sliders apply on release |
| Quit | Exit |

Video covers VSync, fullscreen, FOV, render distance, LOD distance, max FPS, shadow distance, HQ close shadow, shadow technique and quality, the F3 overlay, render scale, and the top compass. Audio volumes save even though playback is not wired. Controls lists every bind, rebinds after a listen prompt (Escape cancels), and has mouse sensitivity from −3 to +3.

Escape in play opens a pause overlay and frees the mouse. A second Escape resumes. Escape does not quit from play.

## Map

**M** opens the top-down farm map. Fields are numbered with size (ha, then a and m² when zoomed). Wheel zooms, drag pans, click selects a plot. The bottom-right minimap turns with the player. Fog of war is off.

The farm has asphalt roads, dirt tracks, a woodland belt, a south-east yard (house, barn, machine shed), a north-west silo pad, and a south-west mechanic garage whose shutter lifts and then slides back when you approach.

## Fields and crops

Each field plot gets one crop and a growing stage when the world is generated: carrots, wheat, potatoes, hay grass, sugarcane, or sunflowers.

Roadside shops sell seeds and fertilizer, tractors, and vehicle attachments. Walk up and press **F**, then confirm the purchase against the wallet. The tractor can hitch the plough, seed drill, and fertilizer sprayer in the yard. **H** attaches or detaches, **X** folds, **G** picks the drill seed. An unfolded tool works the strip it is pulled across: plough turns soil, the drill sows ploughed or cultivated ground, the sprayer fertilizes.

Inside the open spawn barn sit the tutorial grass set: a front mower on the tractor nose, a grass collector on the rear hitch, and a trailer the collector can load. The mower cuts growing hay into residue; the collector picks that residue up and the field overlay stamps collected stubble.

Standing on a field, or looking at one, shows the crop, growing stage as `n of m` (each crop has its own stage count), whether that column is fertilized, and an estimated time until grown. Nickname and money sit at the top left. The compass can be turned off in Settings → Video. It shows heading, small tick marks, and marks for the tractor and the three implements when they are ahead of you.

Crop meshes stay at the stage rolled for that plot. The grow timer is an estimate for the HUD; crops do not yet advance their voxel stage while you play.

## Saves

The generated farm is cached in `saves/cache/walkable_test_01.vxw` (git-ignored). Later starts load that cache. The cache rebuilds when the generator version or block table changes. `--regen-map` forces a new farm.

Player delta saves, Continue from a real slot, and the £3000 silo reward are designed and not implemented. Stock maps are not copied into saves.

## Multiplayer

The Python server accepts up to four players on TCP 43933, checks usernames (4–16 letters or digits), and rejects a name already in use. The Rust Hello client can connect. In-game Host/Join, world sync, and the name-taken prompt are not in the playable client yet.

```
python3 -m vxmp_server
```

See `server/README.md` and `docs/multiplayer/`.

## Not done yet

- Homestead New Game on `homestead_01`
- Lawnmower, rake/collector, grass piles, bunker fill, and the one-shot £3000 reward
- Selling, plot purchase, leases
- Live crop growth that changes the field mesh
- Audio playback
- Client multiplayer UI and world sync
- Delta save slots

## Docs

| Doc | Why |
|---|---|
| `game/README.md` | Controls, implements, cache, smoke commands |
| `docs/VISION.md` | Product locks |
| `docs/ROADMAP.md` | Stages |
| `docs/architecture/` | Engine, data, performance, saves |
| `docs/multiplayer/` | Coop protocol |
| `AI/` | Agent handoff and changelog |
| `CONTRIBUTING.md` | How to claim work |
