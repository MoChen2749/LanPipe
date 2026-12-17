@echo off
setlocal EnableExtensions
chcp 936 >nul 2>&1
pushd "%~dp0"
title LanPipe 一键构建工具
set "PS_EXE=%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe"
if not exist "%PS_EXE%" set "PS_EXE=powershell"

if not "%~1"=="" goto dispatch

:menu
set "CMD="
cls
echo ============================================================
echo   LanPipe 一键构建工具
echo   仓库：%~dp0
echo ============================================================
echo.
echo   1. clean               清理产物与旧缓存并清空 artifacts（保留 target 编译缓存）
echo   2. windows             构建 Windows x64 独立 exe
echo   3. windows-arm64       构建 Windows ARM64 独立 exe
echo   4. linux               构建 Linux x64 静态 CLI + 桌面二进制
echo   5. linux-arm64         构建 Linux ARM64 静态 CLI + 桌面二进制
echo   6. android-debug       构建 Android arm64 debug APK
echo   7. android-release     构建 Android arm64 release APK
echo   8. android-x86-debug   构建 Android x86_64 debug APK
echo   9. android-x86-release 构建 Android x86_64 release APK
echo   10. msi                构建 MSI 安装包（含签名与 latest.json）
echo   11. all                依次构建 windows、msi、linux、android-debug、android-release
echo   0. 退出
echo  （命令行可加 -All：如 build.bat clean -All 会连 target 编译缓存一起清理）
echo.
set /p "CHOICE=请输入编号并回车："
if not defined CHOICE goto quit
if "%CHOICE%"=="0" goto quit
if "%CHOICE%"=="1" set "CMD=clean"
if "%CHOICE%"=="2" set "CMD=windows"
if "%CHOICE%"=="3" set "CMD=windows-arm64"
if "%CHOICE%"=="4" set "CMD=linux"
if "%CHOICE%"=="5" set "CMD=linux-arm64"
if "%CHOICE%"=="6" set "CMD=android-debug"
if "%CHOICE%"=="7" set "CMD=android-release"
if "%CHOICE%"=="8" set "CMD=android-x86-debug"
if "%CHOICE%"=="9" set "CMD=android-x86-release"
if "%CHOICE%"=="10" set "CMD=msi"
if "%CHOICE%"=="11" set "CMD=all"
if not defined CMD (
  echo.
  echo 无效编号：%CHOICE%
  echo.
  pause
  goto menu
)
echo.
call :run %CMD%
set "RC=%ERRORLEVEL%"
echo.
if "%RC%"=="0" (echo 完成：%CMD%) else (echo 失败：%CMD% 退出码 %RC%)
echo.
pause
exit /b %RC%

:dispatch
call :run %*
exit /b %ERRORLEVEL%

:run
if not exist "tools\package.ps1" (
  echo 找不到 tools\package.ps1，请在仓库根目录运行。
  exit /b 1
)
"%PS_EXE%" -NoProfile -ExecutionPolicy Bypass -File "tools\package.ps1" %*
exit /b %ERRORLEVEL%

:quit
popd
exit /b 0
