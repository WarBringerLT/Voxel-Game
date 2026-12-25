# Windows local workflow

Helpers for developing on the reference PC (**RTX 3060 laptop**): pull the latest `main` and build the release game `.exe`.

## Prerequisites (install once)

1. **Git for Windows** — https://git-scm.com/download/win  
2. **Rust toolchain** — https://rustup.rs/  
   - In a new `cmd` or PowerShell: `rustup default stable`  
   - Confirm: `rustc -V` and `cargo -V`  
3. **Visual Studio Build Tools** (MSVC) with “Desktop development with C++” — required by many native deps / wgpu on Windows  
4. **Vulkan-capable NVIDIA driver** (Game Ready or Studio) for the 3060  

Optional: GitHub CLI (`gh`) — not required for the bat scripts.

Clone (once):

```bat
git clone https://github.com/WarBringerLT/Voxel-Game.git
cd Voxel-Game
```

## Scripts

| Script | Purpose |
|---|---|
| [pull_latest.bat](pull_latest.bat) | `fetch` + fast-forward `main`; skip work if already at latest; print status |
| [build_release.bat](build_release.bat) | `cargo build --release` for the workspace; checks that `voxel_game.exe` exists and prints its full path. Exit 0 built, 1 toolchain or build failure, 2 no `Cargo.toml` |
| [package_release.bat](package_release.bat) | Zip the latest `voxel_game.exe` into `releases\ALPHA V1.0.<BUILD>\Voxel-Game-ALPHA V1.0.<BUILD>.zip` (version from `BUILD` in `game\src\version.rs`, the number the main menu shows). The zip contains a `Voxel-Game\` folder with the `.exe` at its root — nothing else (no source/docs/AI files; shaders, fonts and UI are baked into the exe, all game data is written to a portable `game_data\` folder next to the exe — see `docs/ux/SAVES.md`). Exit 0 packaged, 1 missing exe (run `build_release.bat` first), 2 no `Cargo.toml`/version, 3 zip failed |
| [package_release_production.bat](package_release_production.bat) | Same, but a PRODUCTION-MODE package: stages a `PRODUCTION.mode` marker next to the `.exe` (the game then starts in production mode — dev args ignored, F8/dev menu gated off; an explicit `--production-mode` argument still overrides) and writes `releases\ALPHA V1.0.<BUILD>\Voxel-Game-ALPHA V1.0.<BUILD>_production.zip`. Optional arg 1 = release-notes `.md` file: publishes GitHub release `v1.0.<BUILD>` (tag pinned to `main`, both zips attached, notes as body) via `gh`. `/nopause` skips the final pause (agents/CI). Exit 4 = publish failed. Full workflow: [docs/RELEASING.md](../../docs/RELEASING.md) |

Run from anywhere; scripts `cd` to the repo root (two levels up from `scripts/windows`).

## Layout the build uses

```
Voxel-Game/
  Cargo.toml          # workspace
  game/               # binary crate → target\release\voxel_game.exe
  engine/
```

## After the build

Run the game from a terminal (a double-click closes the console before you can read it):

```bat
target\release\voxel_game.exe --require-nvidia
```

A window opens (WP-E04). It lists Vulkan adapters, selects one that can present (discrete NVIDIA first on the hybrid 3060 laptop), presents a pulsing clear colour, and shows FPS in the title bar. Click to capture the mouse; Escape releases capture, Escape again exits.

Unattended check (does not grab the owner's mouse/keyboard):

```bat
target\release\voxel_game.exe --require-nvidia --seconds 3 --demo-input --capture out.ppm --stats stats.txt
```

`--require-nvidia` exits with code 1 if the selected adapter is not a discrete NVIDIA GPU. If `CARGO_TARGET_DIR` is set, the `.exe` is under that directory instead of `target\`.

## Docs

- Stack: `docs/ux/SETTINGS.md`  
- Perf target: `docs/architecture/PERFORMANCE.md`  
- Packages: `docs/WORK_PACKAGES.md`
