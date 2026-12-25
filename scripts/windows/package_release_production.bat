@echo off
setlocal EnableExtensions
REM Package the latest compiled game into a PRODUCTION-MODE distributable zip.
REM Identical to package_release.bat except:
REM  - a PRODUCTION.mode marker file is staged next to the .exe. The game
REM    (game/src/build_mode.rs) reads it at startup and defaults to
REM    --production-mode production when no explicit argument is given, so
REM    F8 / dev args / the dev menu stay locked even when the player
REM    double-clicks the .exe directly. An explicit --production-mode
REM    argument still wins; deleting the marker reverts the folder to
REM    devbuild.
REM  - the zip is named Voxel-Game-ALPHA V1.0.<BUILD>_production.zip
REM    (BUILD from game\src\version.rs, same as package_release.bat).
REM Optional arg 1: path to a release-notes .md file. When given (and the gh
REM CLI is installed + authenticated), after packaging this script publishes
REM a GitHub release v1.0.<BUILD> (tag pinned to main, title "Alpha Release
REM v1.0.<BUILD>") with the production zip as the first asset and the
REM package_release.bat zip as a second asset when it exists, and uses the
REM notes file as the release body. Release notes must aggregate every PR
REM since the previous release - see docs/RELEASING.md (the workflow prompt).
REM Optional flag: /nopause - skip the final pause (for agents/CI).
REM Full release workflow: docs/RELEASING.md.
REM Exit codes: 0 = packaged (and published when notes given),
REM             1 = missing exe or staging failure,
REM             2 = no Cargo.toml or version not found,
REM             3 = zip failed,
REM             4 = gh release publish failed.

set "REPO_ROOT=%~dp0..\.."
pushd "%REPO_ROOT%" || (
  echo ERROR: cannot cd to repo root: "%REPO_ROOT%"
  pause
  exit /b 1
)

REM --- Args: /nopause flag; first other arg = release-notes file. ---
set "NOPAUSE="
set "NOTES="
:argloop
if "%~1"=="" goto argsdone
if /i "%~1"=="/nopause" (
  set "NOPAUSE=1"
) else (
  if not defined NOTES set "NOTES=%~1"
)
shift
goto argloop
:argsdone

echo === Voxel-Game package_release_production ===
echo Repo: %CD%

if not exist "Cargo.toml" (
  echo ERROR: no Cargo.toml at repo root. Run scripts\windows\pull_latest.bat first.
  popd
  if not defined NOPAUSE pause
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
  if not defined NOPAUSE pause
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
  if not defined NOPAUSE pause
  exit /b 1
)
for %%I in ("%GAME_EXE%") do echo Game .exe: %%~fI ^(built %%~tI^)

REM Stage the game .exe + the PRODUCTION.mode marker inside a Voxel-Game
REM folder that becomes the zip root.
set "STAGE=%TEMP%\voxel_release_stage_production"
if exist "%STAGE%" rmdir /s /q "%STAGE%"
mkdir "%STAGE%\Voxel-Game" 2>nul
if errorlevel 1 (
  echo ERROR: cannot create staging folder: "%STAGE%"
  popd
  if not defined NOPAUSE pause
  exit /b 1
)
copy /y "%GAME_EXE%" "%STAGE%\Voxel-Game\" >nul || (
  echo ERROR: failed to copy the game .exe into staging.
  rmdir /s /q "%STAGE%" 2>nul
  popd
  if not defined NOPAUSE pause
  exit /b 1
)
type nul > "%STAGE%\Voxel-Game\PRODUCTION.mode" || (
  echo ERROR: failed to create the PRODUCTION.mode marker in staging.
  rmdir /s /q "%STAGE%" 2>nul
  popd
  if not defined NOPAUSE pause
  exit /b 1
)

REM Zip it: releases\<version>\Voxel-Game-<version>_production.zip.
set "OUT_DIR=%CD%\releases\%VERSION%"
if not exist "%OUT_DIR%" mkdir "%OUT_DIR%"
set "ZIP=%OUT_DIR%\Voxel-Game-%VERSION%_production.zip"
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
  if not defined NOPAUSE pause
  exit /b 3
)
if not exist "%ZIP%" (
  echo ERROR: zip was not created at "%ZIP%".
  rmdir /s /q "%STAGE%" 2>nul
  popd
  if not defined NOPAUSE pause
  exit /b 3
)

rmdir /s /q "%STAGE%" 2>nul

echo.
echo Production release packaged: "%ZIP%"
for %%I in ("%ZIP%") do echo Size: %%~zI bytes
echo Zip contents: Voxel-Game\voxel_game.exe + Voxel-Game\PRODUCTION.mode
echo Players unzip it and run Voxel-Game\voxel_game.exe - the marker makes
echo it start in production mode (dev args ignored, F8/dev menu gated off).

REM --- Optional publish: only when a release-notes file was passed. ---
if not defined NOTES goto done
where gh >nul 2>nul
if errorlevel 1 (
  echo ERROR: gh CLI not found; cannot publish. Install from https://cli.github.com/
  popd
  if not defined NOPAUSE pause
  exit /b 4
)
if not exist "%NOTES%" (
  echo ERROR: release-notes file not found: "%NOTES%"
  popd
  if not defined NOPAUSE pause
  exit /b 4
)
echo.
echo Publishing GitHub release v1.0.%BUILD% ...
gh release create v1.0.%BUILD% --repo WarBringerLT/Voxel-Game --target main --title "Alpha Release v1.0.%BUILD%" --notes-file "%NOTES%" "%ZIP%"
if errorlevel 1 (
  echo ERROR: gh release create failed. Does release v1.0.%BUILD% already exist?
  echo Update it instead with: gh release edit v1.0.%BUILD% --notes-file "%NOTES%"
  echo and upload assets with: gh release upload v1.0.%BUILD% --clobber "%ZIP%"
  popd
  if not defined NOPAUSE pause
  exit /b 4
)
REM Attach the standard (devbuild) zip too when package_release.bat made one.
set "DEV_ZIP=%OUT_DIR%\Voxel-Game-%VERSION%.zip"
if exist "%DEV_ZIP%" (
  echo Uploading %DEV_ZIP% ...
  gh release upload v1.0.%BUILD% --repo WarBringerLT/Voxel-Game --clobber "%DEV_ZIP%"
  if errorlevel 1 (
    echo WARNING: dev-zip upload failed; the production zip is live. Retry with:
    echo   gh release upload v1.0.%BUILD% --clobber "%DEV_ZIP%"
  )
)

:done
popd
if not defined NOPAUSE pause
exit /b 0