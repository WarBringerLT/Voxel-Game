@echo off
setlocal EnableExtensions
REM Build release .exe when the Rust workspace exists (Stage 1+).
REM Until then, fail clearly with next steps — do not invent a fake binary.

set "REPO_ROOT=%~dp0..\.."
pushd "%REPO_ROOT%" || (
  echo ERROR: cannot cd to repo root: "%REPO_ROOT%"
  exit /b 1
)

echo === Voxel-Game build_release ===
echo Repo: %CD%

where cargo >nul 2>&1 || (
  echo ERROR: cargo not found.
  echo Install Rust from https://rustup.rs/ then open a NEW terminal.
  echo Also install MSVC Build Tools ^(Desktop C++^) for Windows linking.
  echo See scripts\windows\README.md
  popd
  exit /b 1
)

if not exist "Cargo.toml" (
  echo.
  echo No Cargo.toml at repo root yet — Stage 1 engine/game code has not landed.
  echo.
  echo Next steps:
  echo   1. Read docs\WORK_PACKAGES.md ^(claim WP-E01 / WP-U01^)
  echo   2. Implement Rust workspace per docs\architecture\REPO_LAYOUT.md
  echo   3. Re-run this script to produce target\release\*.exe
  echo.
  echo Docs-only checkout is expected until Stage 1.
  popd
  exit /b 2
)

echo Building release ^(cargo build --release^)...
cargo build --release
if errorlevel 1 (
  echo ERROR: release build failed. Fix compile errors and retry.
  popd
  exit /b 1
)

echo.
echo Build OK. Look under target\release\ for the game .exe
echo ^(binary name follows the game package — see game/Cargo.toml when present^).
popd
exit /b 0
