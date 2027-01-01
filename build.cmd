@echo off
chcp 65001 >nul
rem =====================================================================
rem  AutoScroll-Rust build script
rem  Toolchain: system cargo/windres by default; set WB_DEPEND to a custom
rem  toolchain root (containing rustup\, cargo\, tools\msys2-binutils\) to override
rem  Outputs: main exe (icon + admin manifest) and console selftest exe
rem =====================================================================
setlocal
cd /d "%~dp0"

if not defined WB_DEPEND goto :depend_ready
for %%I in ("%WB_DEPEND%") do set "WB_DEPEND=%%~fI"
set "RUSTUP_HOME=%WB_DEPEND%\rustup"
set "CARGO_HOME=%WB_DEPEND%\cargo"
if not defined CARGO_TARGET_DIR set "CARGO_TARGET_DIR=%WB_DEPEND%\build\autoscroll"
set "TC=%RUSTUP_HOME%\toolchains\stable-x86_64-pc-windows-gnu"
set "PATH=%CARGO_HOME%\bin;%WB_DEPEND%\tools\msys2-binutils\mingw64\bin;%TC%\bin;%TC%\lib\rustlib\x86_64-pc-windows-gnu\bin\self-contained;%PATH%"
:depend_ready

where cargo.exe >nul 2>nul
if errorlevel 1 (
    echo [ERROR] cargo not found. Install Rust ^(stable, x86_64-pc-windows-gnu^) or set WB_DEPEND to a toolchain root.
    exit /b 1
)

echo [*] Building AutoScroll-Rust ...
cargo build --release --bin AutoScroll --bin AutoScrollSelftest
if errorlevel 1 (
    echo [ERROR] build failed
    exit /b 1
)

copy /Y "%CARGO_TARGET_DIR%\release\AutoScroll.exe" "%~dp0自动滚轮-Rust.exe" >nul
copy /Y "%CARGO_TARGET_DIR%\release\AutoScrollSelftest.exe" "%~dp0自动滚轮-Rust-自检.exe" >nul

echo [OK] 自动滚轮-Rust.exe / 自动滚轮-Rust-自检.exe
endlocal
