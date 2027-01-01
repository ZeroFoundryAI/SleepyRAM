@echo off
setlocal
cd /d "%~dp0"
set "RUSTFLAGS="
set "CARGO_ENCODED_RUSTFLAGS="
for /f "delims=" %%F in ('python -c "import os;print(chr(31).join(['-Ctarget-feature=+crt-static','--remap-path-prefix='+os.path.expanduser('~')+'=builder','--remap-path-prefix='+os.getcwd()+'=SleepyRAM']))"') do set "CARGO_ENCODED_RUSTFLAGS=%%F"
if not defined CARGO_ENCODED_RUSTFLAGS exit /b 1
cargo build --manifest-path desktop\Cargo.toml --locked --release --target-dir desktop\target --target x86_64-pc-windows-msvc
if errorlevel 1 exit /b 1
python -B scripts\release_privacy.py desktop\target\x86_64-pc-windows-msvc\release\SleepyRAM.exe
if errorlevel 1 exit /b 1
copy /y "desktop\target\x86_64-pc-windows-msvc\release\SleepyRAM.exe" "SleepyRAM.exe" >nul
if errorlevel 1 exit /b 1
echo Open SleepyRAM.exe to get started.
