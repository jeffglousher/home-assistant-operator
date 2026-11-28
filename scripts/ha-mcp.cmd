@echo off
setlocal
rem Compatibility launcher for older client registrations.
cd /d "%~dp0.." || exit /b 1
set "HA_OPERATOR_ROOT=%CD%"
set "CURSOR_HA_ROOT=%CD%"
set "operator=%CD%\target\release\ha-operator.exe"
if not exist "%operator%" set "operator=%CD%\target\release\ha.exe"
if not exist "%operator%" (
  echo HA Operator executable missing. Run cargo xtask build. 1>&2
  exit /b 1
)
"%operator%" mcp
exit /b %ERRORLEVEL%
