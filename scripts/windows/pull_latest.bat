@echo off
setlocal EnableExtensions
REM Pull latest main. Skip fetch work noise if already up to date.
REM Repo root = parent of scripts\

set "REPO_ROOT=%~dp0..\.."
pushd "%REPO_ROOT%" || (
  echo ERROR: cannot cd to repo root: "%REPO_ROOT%"
  exit /b 1
)

where git >nul 2>&1 || (
  echo ERROR: git not found. Install Git for Windows: https://git-scm.com/download/win
  popd
  exit /b 1
)

echo === Voxel-Game pull_latest ===
echo Repo: %CD%

git rev-parse --is-inside-work-tree >nul 2>&1 || (
  echo ERROR: not a git repository.
  popd
  exit /b 1
)

for /f "delims=" %%i in ('git rev-parse --abbrev-ref HEAD') do set "BRANCH=%%i"
echo Current branch: %BRANCH%

echo Fetching origin...
git fetch origin
if errorlevel 1 (
  echo ERROR: git fetch failed.
  popd
  exit /b 1
)

REM Compare local main to origin/main (create local main tracking if needed)
git show-ref --verify --quiet refs/heads/main
if errorlevel 1 (
  echo Local main missing; creating it to track origin/main
  git branch main origin/main 2>nul
)

for /f "delims=" %%i in ('git rev-parse main') do set "LOCAL_MAIN=%%i"
for /f "delims=" %%i in ('git rev-parse origin/main') do set "REMOTE_MAIN=%%i"

echo Local  main: %LOCAL_MAIN%
echo Remote main: %REMOTE_MAIN%

if /I "%LOCAL_MAIN%"=="%REMOTE_MAIN%" (
  echo Already at latest main. Nothing to pull.
) else (
  echo Updating local main to origin/main...
  git checkout main
  if errorlevel 1 (
    echo ERROR: could not checkout main. Commit/stash local work first.
    popd
    exit /b 1
  )
  git merge --ff-only origin/main
  if errorlevel 1 (
    echo ERROR: fast-forward failed. Resolve manually.
    popd
    exit /b 1
  )
  echo main updated.
)

echo.
echo Status:
git status -sb
echo.
echo Tip: feature work uses branches like cursor/^<name^>-XXXX. See CONTRIBUTING.md
popd
exit /b 0
pause
