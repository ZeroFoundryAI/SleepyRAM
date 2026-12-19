@echo off
cd /d "%~dp0"
if exist ".venv\Scripts\python.exe" (
    ".venv\Scripts\python.exe" -m sleepyram
) else (
    python -m sleepyram
)
if errorlevel 1 pause
