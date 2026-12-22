@echo off
setlocal
cd /d "%~dp0"
set "RUSTFLAGS=-Ctarget-feature=+crt-static"
cargo build --manifest-path desktop\Cargo.toml --locked --release --target-dir desktop\target --target x86_64-pc-windows-msvc
if errorlevel 1 exit /b 1
copy /y "desktop\target\x86_64-pc-windows-msvc\release\SleepyRAM.exe" "SleepyRAM.exe" >nul
if errorlevel 1 exit /b 1
echo Open SleepyRAM.exe to get started.
