# Windows local workflow

Helpers for developing on the reference PC (**RTX 3060 laptop**). These scripts do **not** implement the game; they prepare pull/build habits for when Stage 1 Rust code exists.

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
| [build_release.bat](build_release.bat) | `cargo build --release` for the game binary when a Cargo workspace exists; **clear error** with next steps if Stage 1 code is not present yet |

Run from anywhere; scripts `cd` to the repo root (two levels up from `scripts/windows`).

## Expected layout after Stage 1 (future)

```
Voxel-Game/
  Cargo.toml          # workspace
  game/               # binary crate → target/release/voxel_game.exe (name TBD)
  engine/
```

Until that exists, `build_release.bat` exits with a message pointing at Stage 1 / WP-E01–U01 — that is intentional.

## Docs

- Stack: `docs/ux/SETTINGS.md`  
- Perf target: `docs/architecture/PERFORMANCE.md`  
- Packages: `docs/WORK_PACKAGES.md`
