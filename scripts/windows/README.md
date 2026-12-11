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

At WP-E01 it has no window. It lists the Vulkan adapters, logs `Selected adapter [...]`, runs a GPU self-test and exits. On the reference laptop the selected adapter should be the RTX 3060, not the integrated Radeon. `--require-nvidia` makes it exit with code 1 if it is not. If `CARGO_TARGET_DIR` is set, the `.exe` is under that directory instead of `target\`.

## Docs

- Stack: `docs/ux/SETTINGS.md`  
- Perf target: `docs/architecture/PERFORMANCE.md`  
- Packages: `docs/WORK_PACKAGES.md`
