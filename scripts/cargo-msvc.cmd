@echo off
setlocal
if not defined VCToolsInstallDir call :setup_msvc
if errorlevel 1 exit /b %ERRORLEVEL%
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
set CARGO_BUILD_JOBS=1
cd /d "%~dp0.." || exit /b 1
cargo %*
exit /b %ERRORLEVEL%

:setup_msvc
set "ha_vs_installer=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer"
if not exist "%ha_vs_installer%\vswhere.exe" goto no_msvc
set "PATH=%ha_vs_installer%;%PATH%"
for /f "delims=" %%I in ('vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath') do call "%%I\VC\Auxiliary\Build\vcvars64.bat" >nul
if defined VCToolsInstallDir exit /b 0

:no_msvc
echo Install Visual Studio Build Tools with the MSVC C++ workload, or run from a Visual Studio developer terminal. 1>&2
exit /b 1
