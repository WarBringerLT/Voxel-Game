@echo off
setlocal EnableExtensions
REM Build the release game .exe from the Cargo workspace at the repo root.
REM Exit codes: 0 = built, 1 = toolchain or build failure, 2 = no Cargo.toml.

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
  echo ERROR: no Cargo.toml at repo root. Run scripts\windows\pull_latest.bat first.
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

REM Binary name = the game package name in game\Cargo.toml.
set "TARGET_DIR=target"
if defined CARGO_TARGET_DIR set "TARGET_DIR=%CARGO_TARGET_DIR%"
for %%I in ("%TARGET_DIR%\release\voxel_game.exe") do set "GAME_EXE=%%~fI"

if not exist "%GAME_EXE%" (
  echo ERROR: build succeeded but the game .exe was not found at:
  echo   "%GAME_EXE%"
  popd
  exit /b 1
)

echo.
echo Build OK: "%GAME_EXE%"
echo Run it from this terminal (a double-click closes the console too soon):
echo   "%GAME_EXE%" --require-nvidia
echo Walkable test map ^(WP-I01^): ray-marched voxels, WASD + mouse + jump, F3 overlay on.
echo Click to capture the mouse; Escape releases, Escape again exits.
echo Unattended smoke (no mouse grab):
echo   "%GAME_EXE%" --require-nvidia --seconds 3 --demo-input --capture out.ppm --stats stats.txt
popd
exit /b 0
pause
