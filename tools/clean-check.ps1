<#
.SYNOPSIS
    LanPipe 提交前清理检查：发现未被 .gitignore 覆盖的临时/缓存文件时列出并非零退出。

.DESCRIPTION
    检查项：
      1) 未被 .gitignore 忽略的未跟踪文件中的日志/备份/临时截图/构建缓存；
      2) 已存在但未被 .gitignore 覆盖的已知缓存目录（target\、node_modules\ 等）；
      3) 被 git 跟踪的日志/备份/临时图文件（本应删除并加入 .gitignore）。
    另外会以「提示」形式列出已忽略但可清理的残留（根目录 *.log、artifacts\ 产物），
    提示不影响退出码，可用 tools\clean.ps1 清理。

    退出码：0 = 通过；1 = 发现问题（提交前应先处理）。

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File tools\clean-check.ps1

.NOTES
    本文件必须保存为 UTF-8 带 BOM，否则 Windows PowerShell 5.1 会把中文按 ANSI 解析。
    建议在 git commit 前执行；也可以接到 CI 的 lint 步骤。
#>
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'

$ScriptDir = $PSScriptRoot
if ([string]::IsNullOrWhiteSpace($ScriptDir)) {
    $ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
}
$RepoRoot = (Split-Path -Parent $ScriptDir).TrimEnd('\')
if (-not (Test-Path -LiteralPath (Join-Path $RepoRoot '.git'))) {
    throw "未找到仓库根目录：$RepoRoot 下缺少 .git"
}

$problems = New-Object System.Collections.Generic.List[string]
$hints = New-Object System.Collections.Generic.List[string]

function Add-Problem {
    param([string]$Text)
    [void]$problems.Add($Text)
}

function Add-Hint {
    param([string]$Text)
    [void]$hints.Add($Text)
}

$junkNamePattern = '\.(log|bak|orig|tmp|idsig|swp|swo)$'
$junkDirPattern = '(^|/)(target|target-linux|dist|dist-bin|dist-linux|node_modules|artifacts|__pycache__|\.gradle|\.vite|\.vite-temp)(/|$)'

# 1) 未被忽略的未跟踪文件
$untracked = @(git -C $RepoRoot ls-files --others --exclude-standard)
foreach ($rel in $untracked) {
    $name = Split-Path -Leaf $rel
    $pathNorm = $rel -replace '\\', '/'
    $isJunkName = ($name -match $junkNamePattern) -or ($name -match '^_.*\.png$')
    $isJunkDir = $pathNorm -match $junkDirPattern
    if ($isJunkName -or $isJunkDir) {
        Add-Problem ("未忽略的临时文件：{0}" -f $rel)
    }
}

# 2) 已存在但未被 .gitignore 覆盖的已知缓存目录
$knownDirs = @(
    'target',
    'target-linux',
    'dist',
    'dist-bin',
    'dist-linux',
    'artifacts',
    '.keys',
    'node_modules',
    'tools/__pycache__',
    'apps/desktop/src-tauri/target',
    'apps/desktop/src-tauri/gen/android/.gradle',
    'apps/desktop/src-tauri/gen/android/build',
    'apps/desktop/src-tauri/gen/android/app/build',
    'apps/desktop/src-tauri/gen/android/buildSrc/build',
    'apps/desktop/src-tauri/gen/android/buildSrc/.gradle',
    'apps/desktop/src-tauri/gen/android/.kotlin',
    'apps/desktop/src-tauri/gen/android/app/src/main/jniLibs',
    'node_modules/.vite',
    'node_modules/.vite-temp'
)
foreach ($rel in $knownDirs) {
    $full = Join-Path $RepoRoot ($rel -replace '/', '\')
    if (-not (Test-Path -LiteralPath $full)) { continue }
    $null = git -C $RepoRoot check-ignore -q -- ($rel + '/') 2>$null
    if ($LASTEXITCODE -ne 0) {
        Add-Problem ("缓存目录未被 .gitignore 覆盖：{0}\" -f $rel)
    }
}

# 3) 被跟踪的日志/备份/临时图（工作区已删除、等待暂存的不算问题）
$script:PendingDeletions = 0
$deleted = @(git -C $RepoRoot ls-files --deleted)
$deletedSet = New-Object 'System.Collections.Generic.HashSet[string]'
foreach ($rel in $deleted) { [void]$deletedSet.Add(($rel -replace '\\', '/')) }
$tracked = @(git -C $RepoRoot ls-files)
foreach ($rel in $tracked) {
    $name = Split-Path -Leaf $rel
    if (($name -match '\.(log|bak|orig|idsig|tmp)$') -or ($name -match '^_.*\.png$')) {
        if ($deletedSet.Contains(($rel -replace '\\', '/'))) {
            $script:PendingDeletions += 1
            continue
        }
        Add-Problem ("被 git 跟踪的临时/备份文件：{0}（应删除并加入 .gitignore）" -f $rel)
    }
}

# 4) 提示：已忽略但可清理的残留
$rootLogs = @(Get-ChildItem -LiteralPath $RepoRoot -File -Force -ErrorAction SilentlyContinue |
    Where-Object { $_.Name -like '*.log' -or $_.Name -like '*.idsig' })
if ($rootLogs.Count -gt 0) {
    Add-Hint ("根目录有 {0} 个 *.log/*.idsig 残留，可运行 tools\clean.ps1 -Stale 清理" -f $rootLogs.Count)
}
$artDir = Join-Path $RepoRoot 'artifacts'
if (Test-Path -LiteralPath $artDir) {
    $artCount = @(Get-ChildItem -LiteralPath $artDir -Force -ErrorAction SilentlyContinue).Count
    if ($artCount -gt 0) {
        Add-Hint ("artifacts\ 下有 {0} 项打包产物（已被忽略，不会提交），可运行 tools\clean.ps1 -Artifacts 清理" -f $artCount)
    }
}

if ($script:PendingDeletions -gt 0) {
    Add-Hint ("有 {0} 个被跟踪的临时/备份文件已在工作区删除，提交前记得 git add 暂存删除" -f $script:PendingDeletions)
}

# ---- 输出 ----
Write-Host ''
Write-Host 'LanPipe 提交前清理检查' -ForegroundColor Cyan
Write-Host ("  仓库：{0}" -f $RepoRoot)

if ($hints.Count -gt 0) {
    foreach ($hint in $hints) {
        Write-Host ("  [提示] {0}" -f $hint) -ForegroundColor Yellow
    }
}

if ($problems.Count -eq 0) {
    Write-Host '  [通过] 未发现未被忽略的临时/缓存文件。' -ForegroundColor Green
    Write-Host ''
    exit 0
}

Write-Host ("  [失败] 发现 {0} 处问题：" -f $problems.Count) -ForegroundColor Red
foreach ($problem in $problems) {
    Write-Host ("    - {0}" -f $problem) -ForegroundColor Red
}
Write-Host '  处理建议：临时文件加入 .gitignore（或删除）；构建缓存可运行 tools\clean.ps1（-Stale 清残留）。'
Write-Host ''
exit 1
