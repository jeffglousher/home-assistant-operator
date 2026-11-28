@echo off
setlocal
cd /d "%~dp0.." || exit /b 1
call scripts\cargo-msvc.cmd build --locked --release
if errorlevel 1 exit /b %ERRORLEVEL%
powershell -NoProfile -ExecutionPolicy RemoteSigned -File scripts\mcp_smoke.ps1
exit /b %ERRORLEVEL%
