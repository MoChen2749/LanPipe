#requires -Version 5.1
<#
.SYNOPSIS
注册/移除 Windows 计划任务：每周自动执行 tools\clean.ps1 -Stale（只清临时文件，不删构建缓存）。
.DESCRIPTION
用于满足「定时清理过时缓存、保证提交/推送干净」的约定：
- 只调用 -Stale 分支：根目录临时日志、未跟踪的 .bak/.orig、docs 下临时截图、空标题目录。
- 不会删除 target/ 等构建缓存，也不会删除已跟踪文件。
用法：
  powershell -ExecutionPolicy Bypass -File tools\install-clean-task.ps1
  powershell -ExecutionPolicy Bypass -File tools\install-clean-task.ps1 -Remove
  powershell -ExecutionPolicy Bypass -File tools\install-clean-task.ps1 -Day MON -Time 04:30
#>
param(
    [string]$TaskName = "LanPipe Clean Stale",
    [string]$Day = "SUN",
    [string]$Time = "03:30",
    [switch]$Remove
)

$ErrorActionPreference = "Stop"
$repo = Split-Path -Parent $PSScriptRoot
$scriptPath = Join-Path $PSScriptRoot "clean.ps1"
if (-not (Test-Path -LiteralPath $scriptPath)) {
    Write-Error "找不到 $scriptPath"
    exit 1
}

$dayMap = @{
    "SUNDAY" = "SUN"; "MONDAY" = "MON"; "TUESDAY" = "TUE"; "WEDNESDAY" = "WED"
    "THURSDAY" = "THU"; "FRIDAY" = "FRI"; "SATURDAY" = "SAT"
}
$dayCode = $Day.ToUpperInvariant()
if ($dayMap.ContainsKey($dayCode)) { $dayCode = $dayMap[$dayCode] }
if ($dayCode -notin @("SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT")) {
    Write-Error "无法识别的星期：$Day（可用 SUN/MON/TUE/WED/THU/FRI/SAT 或英文全称）"
    exit 2
}

if ($Remove) {
    $out = & schtasks.exe /Delete /TN $TaskName /F 2>&1
    Write-Host ($out -join "`n")
    if ($LASTEXITCODE -eq 0) { Write-Host "已移除计划任务：$TaskName" -ForegroundColor Green }
    exit $LASTEXITCODE
}

$taskCommand = "powershell.exe -NoProfile -ExecutionPolicy Bypass -File `"$scriptPath`" -Stale"
$cliArgs = @("/Create", "/TN", $TaskName, "/TR", $taskCommand, "/SC", "WEEKLY", "/D", $dayCode, "/ST", $Time, "/RL", "LIMITED", "/F")
Write-Host "注册计划任务：$TaskName（每周 $dayCode $Time，执行 clean.ps1 -Stale，仓库 $repo）"
$out = & schtasks.exe @cliArgs 2>&1
Write-Host ($out -join "`n")
if ($LASTEXITCODE -ne 0) {
    Write-Host "注册失败。可在管理员 PowerShell 中重试。" -ForegroundColor Yellow
    exit $LASTEXITCODE
}
Write-Host "已注册。查看：schtasks /Query /TN `"$TaskName`" /V /FO LIST" -ForegroundColor Green
exit 0