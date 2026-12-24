@echo off
setlocal EnableExtensions
REM Package the latest compiled game into a distributable zip.
REM Takes target\release\voxel_game.exe (build it first with build_release.bat),
REM stages it into a Voxel-Game folder and zips it as
REM releases\ALPHA V1.0.<BUILD>\Voxel-Game-ALPHA V1.0.<BUILD>.zip, where BUILD
REM comes from game\src\version.rs (the same number the main menu shows).
REM The zip contains the Voxel-Game folder with the .exe at its root, so
REM players just unzip and double-click it.
REM Nothing else is shipped: no source, docs, assets or AI files. The .exe has
REM shaders, fonts and UI baked in (include_bytes!/include_str!). All game data
REM (saves, settings, profile, world cache, map templates, multiplayer cache)
REM is written to a portable game_data/ folder created next to the .exe on
REM first run, so no data files are needed next to it. Players with an old
REM %APPDATA%\Voxel-Game folder must copy it to game_data/ once - see
REM docs/ux/SAVES.md (Migration).
REM Exit codes: 0 = packaged, 1 = missing exe or staging failure,
REM             2 = no Cargo.toml or version not found, 3 = zip failed.

set "REPO_ROOT=%~dp0..\.."
pushd "%REPO_ROOT%" || (
  echo ERROR: cannot cd to repo root: "%REPO_ROOT%"
  pause
  exit /b 1
)

echo === Voxel-Game package_release ===
echo Repo: %CD%

if not exist "Cargo.toml" (
  echo ERROR: no Cargo.toml at repo root. Run scripts\windows\pull_latest.bat first.
  popd
  pause
  exit /b 2
)

REM Game version = BUILD in game\src\version.rs ("pub const BUILD: u32 = N;"),
REM the same number the main menu shows as "ALPHA V1.0.N".
set "BUILD="
for /f "tokens=6" %%V in ('findstr /b /c:"pub const BUILD" "game\src\version.rs"') do if not defined BUILD set "BUILD=%%V"
if defined BUILD set "BUILD=%BUILD:;=%"
if not defined BUILD (
  echo ERROR: could not read BUILD from game\src\version.rs.
  popd
  pause
  exit /b 2
)
set "VERSION=ALPHA V1.0.%BUILD%"
echo Version: %VERSION%

REM Latest compiled game .exe (same lookup as build_release.bat).
set "TARGET_DIR=target"
if defined CARGO_TARGET_DIR set "TARGET_DIR=%CARGO_TARGET_DIR%"
for %%I in ("%TARGET_DIR%\release\voxel_game.exe") do set "GAME_EXE=%%~fI"
if not exist "%GAME_EXE%" (
  echo ERROR: no compiled game found at:
  echo   "%GAME_EXE%"
  echo Run scripts\windows\build_release.bat first.
  popd
  pause
  exit /b 1
)
for %%I in ("%GAME_EXE%") do echo Game .exe: %%~fI ^(built %%~tI^)

REM Stage only the game .exe, inside a Voxel-Game folder that becomes the zip root.
set "STAGE=%TEMP%\voxel_release_stage"
if exist "%STAGE%" rmdir /s /q "%STAGE%"
mkdir "%STAGE%\Voxel-Game" 2>nul
if errorlevel 1 (
  echo ERROR: cannot create staging folder: "%STAGE%"
  popd
  pause
  exit /b 1
)
copy /y "%GAME_EXE%" "%STAGE%\Voxel-Game\" >nul || (
  echo ERROR: failed to copy the game .exe into staging.
  rmdir /s /q "%STAGE%" 2>nul
  popd
  pause
  exit /b 1
)

REM Zip it: releases\<version>\Voxel-Game-<version>.zip (overwrite any old zip).
set "OUT_DIR=%CD%\releases\%VERSION%"
if not exist "%OUT_DIR%" mkdir "%OUT_DIR%"
set "ZIP=%OUT_DIR%\Voxel-Game-%VERSION%.zip"
if exist "%ZIP%" del /q "%ZIP%"

echo Zipping...
pushd "%STAGE%"
REM -ExecutionPolicy Bypass: the Archive module fails to autoload from cmd otherwise.
powershell -NoProfile -ExecutionPolicy Bypass -Command "Compress-Archive -Path 'Voxel-Game' -DestinationPath '%ZIP%' -Force"
set "ZIP_RC=%ERRORLEVEL%"
popd
if not "%ZIP_RC%"=="0" (
  echo ERROR: Compress-Archive failed.
  rmdir /s /q "%STAGE%" 2>nul
  popd
  pause
  exit /b 3
)
if not exist "%ZIP%" (
  echo ERROR: zip was not created at "%ZIP%".
  rmdir /s /q "%STAGE%" 2>nul
  popd
  pause
  exit /b 3
)

rmdir /s /q "%STAGE%" 2>nul

echo.
echo Release packaged: "%ZIP%"
for %%I in ("%ZIP%") do echo Size: %%~zI bytes
echo Zip contents: Voxel-Game\voxel_game.exe
echo Players unzip it and run Voxel-Game\voxel_game.exe.
popd
pause
exit /b 0