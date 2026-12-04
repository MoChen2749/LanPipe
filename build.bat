@echo off
chcp 65001 >nul 2>nul
setlocal EnableExtensions

rem LanPipe build entry point (thin wrapper).
rem All logic lives in tools\package.ps1. Run "build.bat" without arguments for help.

set "REPO_ROOT=%~dp0"
set "PACKAGE_PS1=%REPO_ROOT%tools\package.ps1"

if not exist "%PACKAGE_PS1%" (
    echo [ERROR] tools\package.ps1 not found:
    echo         %PACKAGE_PS1%
    exit /b 1
)

where powershell.exe >nul 2>nul
if errorlevel 1 (
    echo [ERROR] Windows PowerShell not found in PATH.
    exit /b 1
)

powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%PACKAGE_PS1%" %*
set "EXIT_CODE=%ERRORLEVEL%"

endlocal & exit /b %EXIT_CODE%
