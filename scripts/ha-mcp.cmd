@echo off
REM Cursor MCP launcher — always uses the RELEASE ha.exe build.
REM Derive the repo root from this script so user-level mcp.json stays portable.
cd /d "%~dp0.."
set "CURSOR_HA_ROOT=%CD%"
REM Cursor often launches MCP with a stripped PATH; OpenSSH must be visible.
set "PATH=%SystemRoot%\System32\OpenSSH;%ProgramFiles%\Git\cmd;%ProgramFiles%\Git\usr\bin;%USERPROFILE%\.cargo\bin;%PATH%"
if not exist "%CURSOR_HA_ROOT%\target\release\ha.exe" (
  echo cursor-ha: missing target\release\ha.exe — run cargo xtask install-mcp 1>&2
  exit /b 1
)
"%CURSOR_HA_ROOT%\target\release\ha.exe" mcp
