@echo off
rem TUInamp Jukebox: opens the player in Windows Terminal when it's
rem installed (better colors and symbols), in the plain console if not.
cd /d "%~dp0"

rem First start (no settings yet): plain symbols instead of Nerd Font
rem icons, which Windows' fonts don't have. Remembered from then on.
set "ARGS="
if not exist "%APPDATA%\tuinamp\config.toml" set "ARGS=--glyphs unicode"

where wt >nul 2>nul
if not errorlevel 1 (
    rem "%~dp0." and not "%~dp0": a path ending in \" reads as an escaped quote.
    start "" wt --title "TUInamp Jukebox" -d "%~dp0." "%~dp0tuinamp.exe" %ARGS%
    exit /b
)

title TUInamp Jukebox
"%~dp0tuinamp.exe" %ARGS%
