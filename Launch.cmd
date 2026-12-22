@echo off
setlocal
cd /d "%~dp0"
if not exist "SleepyRAM.exe" call "Build Desktop.cmd"
if not exist "SleepyRAM.exe" (
    echo Download SleepyRAM.exe from a Windows release or install Rust and the MSVC build tools.
    pause
    exit /b 1
)
if "%SLEEPYRAM_DEMO%"=="1" (
    start "" "%~dp0SleepyRAM.exe" --demo
) else (
    start "" "%~dp0SleepyRAM.exe"
)
