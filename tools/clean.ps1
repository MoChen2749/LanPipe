<#
.SYNOPSIS
    LanPipe 仓库清理脚本：清理构建缓存、临时残留与打包产物。

.DESCRIPTION
    默认只清理轻量构建缓存（Vite 缓存、tools\__pycache__、gen\schemas），
    不动 target\ 等需要长时间重建的目录（target\ 下是各平台编译缓存
    target\<平台>_target\ 与共享缓存 target\cache\）；不删除源码、.git、.keys、
    锁文件，也不删除 artifacts\ 目录本身。

    模式（可组合）：
      （默认）         清理轻量构建缓存：node_modules\.vite、.vite-temp、
                       tools\__pycache__、apps\desktop\src-tauri\gen\schemas
      -All             清理全部构建缓存：在轻量缓存之外，再删整个 target\
                       （含各平台编译缓存 target\<平台>_target\ 与 target\cache\）、
                       target-linux\、dist\、dist-linux\、dist-bin\ 以及
                       Tauri/Android 构建状态；会删依赖编译缓存，执行前请确认
                       没有 cargo / rustc / tauri 构建正在进行
      -Stale           清理临时残留：根目录 *.log、*.idsig；仓库内未被 git 跟踪的
                       *.bak / *.orig；docs 下临时图（_*.png）与 docs\tmp\；
                       以及根目录名称为空白/格式字符的“空标题目录”
      -Artifacts       清空 artifacts\ 下的打包产物（保留 artifacts\ 目录本身）
      -DryRun          只打印计划，不实际删除

.PARAMETER DryRun
    仅演练：列出将要删除的路径与大小，不做任何删除。

.PARAMETER All
    清理全部构建缓存（含 target\ 等大目录）。默认模式只清轻量缓存。
    注意：target\ 等大目录的删除只在显式指定 -All 且非 -DryRun 时才会真正执行。

.PARAMETER Artifacts
    清空 artifacts\ 目录内容（安装包、签名、latest.json 等），保留目录本身。

.PARAMETER Stale
    清理临时/残留文件（根目录日志、备份、临时截图、空标题目录）。

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File tools\clean.ps1 -DryRun

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File tools\clean.ps1 -All -DryRun

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File tools\clean.ps1 -Stale

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File tools\clean.ps1 -All -Artifacts

.NOTES
    本文件为 ANSI（GBK/CP936）编码 + CRLF；修改时请保持 ANSI（不要转成 UTF-8，尤其不要加 BOM）。
    本脚本绝不删除：.git、源码文件、Cargo.lock / package-lock.json 等锁文件、
    .keys\、artifacts\ 目录本身。
    删除 target\ 前请确认没有 cargo / rustc / tauri 构建正在进行。
#>
[CmdletBinding()]
param(
    [switch]$DryRun,
    [switch]$All,
    [switch]$Artifacts,
    [switch]$Stale
)

$ErrorActionPreference = 'Stop'

# ---- 基础环境 ----
$ScriptDir = $PSScriptRoot
if ([string]::IsNullOrWhiteSpace($ScriptDir)) {
    $ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
}
$RepoRoot = (Split-Path -Parent $ScriptDir).TrimEnd('\')
$GitDir = Join-Path $RepoRoot '.git'
if (-not (Test-Path -LiteralPath $GitDir)) {
    throw "未找到仓库根目录：$RepoRoot 下缺少 .git"
}

# 未指定任何模式时按默认（轻量构建缓存）处理
$DoCache = $All -or (-not ($All -or $Artifacts -or $Stale))

$script:TotalBytes = 0
$script:TotalItems = 0
$script:SkipItems = 0

function Write-Header {
    param([string]$Text)
    Write-Host ''
    Write-Host "== $Text ==" -ForegroundColor Cyan
}

function Get-RelativePath {
    param([string]$FullPath)
    return $FullPath.Substring($RepoRoot.Length).TrimStart('\')
}

function Format-Size {
    param([long]$Bytes)
    if ($Bytes -ge 1GB) { return ('{0:N2} GiB' -f ($Bytes / 1GB)) }
    if ($Bytes -ge 1MB) { return ('{0:N2} MiB' -f ($Bytes / 1MB)) }
    if ($Bytes -ge 1KB) { return ('{0:N1} KiB' -f ($Bytes / 1KB)) }
    return ('{0} B' -f $Bytes)
}

function Get-SizeBytes {
    param([string]$Path)
    if (-not (Test-Path -LiteralPath $Path)) { return [long]0 }
    $item = Get-Item -LiteralPath $Path -Force -ErrorAction SilentlyContinue
    if ($null -eq $item) { return [long]0 }
    if (-not $item.PSIsContainer) { return [long]$item.Length }
    $sum = (Get-ChildItem -LiteralPath $Path -Recurse -File -Force -ErrorAction SilentlyContinue |
        Measure-Object -Property Length -Sum).Sum
    if ($null -eq $sum) { return [long]0 }
    return [long]$sum
}

function Resolve-UnderRepo {
    param([string]$Path)
    $full = [System.IO.Path]::GetFullPath($Path)
    if ($full -eq $RepoRoot) { throw "拒绝删除仓库根目录本身：$full" }
    $prefix = $RepoRoot + '\'
    if (-not $full.StartsWith($prefix, [System.StringComparison]::OrdinalIgnoreCase)) {
        throw "路径越界（不在仓库内）：$full"
    }
    return $full
}

function Test-IsProtectedPath {
    param([string]$FullPath)
    foreach ($name in @('.git', '.keys')) {
        $protected = Join-Path $RepoRoot $name
        if ($FullPath -eq $protected -or
            $FullPath.StartsWith($protected + '\', [System.StringComparison]::OrdinalIgnoreCase)) {
            return $true
        }
    }
    return $false
}

function Invoke-Deletion {
    param(
        [string]$Path,
        [string]$Label
    )
    # 仅接受已确认的目标路径；调用方负责白名单/模式校验
    $full = Resolve-UnderRepo $Path
    if (Test-IsProtectedPath $full) { throw "拒绝删除受保护路径：$full" }
    if (-not (Test-Path -LiteralPath $full)) { return }

    $size = Get-SizeBytes $full
    $rel = Get-RelativePath $full
    $sizeText = Format-Size $size
    $script:TotalBytes += $size
    $script:TotalItems += 1

    if ($DryRun) {
        Write-Host ("  [计划] {0}  ({1}) - {2}" -f $rel, $Label, $sizeText) -ForegroundColor DarkGray
        return
    }

    try {
        Remove-Item -LiteralPath $full -Recurse -Force -ErrorAction Stop
        Write-Host ("  [删除] {0}  ({1}) - {2}" -f $rel, $Label, $sizeText) -ForegroundColor Green
    } catch {
        Write-Host ("  [失败] {0} - {1}" -f $rel, $_.Exception.Message) -ForegroundColor Red
        throw
    }
}

function Test-GitTracked {
    param([string]$FullPath)
    $rel = Get-RelativePath $FullPath
    $prev = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    $null = git -C $RepoRoot ls-files --error-unmatch -- $rel 2>$null
    $code = $LASTEXITCODE
    $ErrorActionPreference = $prev
    return ($code -eq 0)
}

function Find-Items {
    param(
        [string]$Root,
        [string[]]$Patterns,
        [string[]]$ExcludeDirNames
    )
    $results = New-Object System.Collections.ArrayList
    $stack = New-Object System.Collections.Stack
    $stack.Push($Root)
    while ($stack.Count -gt 0) {
        $dir = [string]$stack.Pop()
        $entries = @(Get-ChildItem -LiteralPath $dir -Force -ErrorAction SilentlyContinue)
        foreach ($entry in $entries) {
            if ($entry.PSIsContainer) {
                if ($ExcludeDirNames -contains $entry.Name) { continue }
                $stack.Push($entry.FullName)
            } else {
                foreach ($pattern in $Patterns) {
                    if ($entry.Name -like $pattern) {
                        [void]$results.Add($entry)
                        break
                    }
                }
            }
        }
    }
    return $results
}

function Get-CacheDirs {
    # 轻量缓存：随时可重建、不打断构建
    $lightDirs = @(
        'apps\desktop\src-tauri\gen\schemas',
        'node_modules\.vite',
        'node_modules\.vite-temp',
        'tools\__pycache__'
    )
    # 大型构建目录：只在显式 -All 时清理
    $heavyDirs = @(
        'target',
        'target-linux',
        'dist',
        'dist-linux',
        'dist-bin',
        'apps\desktop\src-tauri\target',
        'apps\desktop\src-tauri\gen\android\.gradle',
        'apps\desktop\src-tauri\gen\android\build',
        'apps\desktop\src-tauri\gen\android\app\build',
        'apps\desktop\src-tauri\gen\android\buildSrc\build',
        'apps\desktop\src-tauri\gen\android\buildSrc\.gradle',
        'apps\desktop\src-tauri\gen\android\.kotlin',
        'apps\desktop\src-tauri\gen\android\app\src\main\jniLibs'
    )
    if ($All) { return @($lightDirs) + @($heavyDirs) }
    return $lightDirs
}

function Invoke-CacheCleanup {
    Write-Header '构建缓存'
    if (-not $All) {
        Write-Host '  模式：轻量缓存（不删除 target\ 等大型构建目录；需要时加 -All）' -ForegroundColor DarkGray
    } else {
        Write-Host '  模式：全部构建缓存（-All；含 target\ 等大目录）' -ForegroundColor DarkGray
    }
    $cacheDirs = Get-CacheDirs
    $found = $false
    foreach ($rel in $cacheDirs) {
        $full = Join-Path $RepoRoot $rel
        if (-not (Test-Path -LiteralPath $full)) { continue }
        $found = $true
        Invoke-Deletion -Path $full -Label '构建缓存'
    }
    if (-not $found) {
        Write-Host '  （没有需要清理的构建缓存目录）' -ForegroundColor DarkGray
    }
    if (-not $All) {
        $heavyExisting = @()
        foreach ($rel in @('target', 'target-linux', 'dist', 'dist-linux', 'dist-bin',
                'apps\desktop\src-tauri\gen\android\app\build')) {
            if (Test-Path -LiteralPath (Join-Path $RepoRoot $rel)) { $heavyExisting += $rel }
        }
        if ($heavyExisting.Count -gt 0) {
            Write-Host ("  提示：检测到 {0} 个大型构建目录（{1}），本模式不删除；如需清理请显式加 -All。" -f
                $heavyExisting.Count, ($heavyExisting -join '、')) -ForegroundColor Yellow
        }
    }
}

function Invoke-StaleCleanup {
    Write-Header '临时 / 残留文件（-Stale）'

    # 1) 根目录日志与安装包签名残留
    $rootFiles = @(Get-ChildItem -LiteralPath $RepoRoot -File -Force -ErrorAction SilentlyContinue)
    foreach ($file in $rootFiles) {
        if (-not ($file.Name -like '*.log' -or $file.Name -like '*.idsig')) { continue }
        if (Test-GitTracked $file.FullName) {
            Write-Host ("  [跳过] {0}（已被 git 跟踪）" -f $file.Name) -ForegroundColor Yellow
            $script:SkipItems += 1
            continue
        }
        Invoke-Deletion -Path $file.FullName -Label '根目录日志'
    }

    # 2) 未被跟踪的源码/工程备份（*.bak / *.orig）
    $excludeDirs = @('.git', '.keys', 'node_modules', 'target', 'target-linux',
        'dist', 'dist-bin', 'dist-linux', 'artifacts')
    $backups = Find-Items -Root $RepoRoot -Patterns @('*.bak', '*.orig') -ExcludeDirNames $excludeDirs
    foreach ($file in $backups) {
        if (Test-GitTracked $file.FullName) {
            Write-Host ("  [跳过] {0}（已被 git 跟踪）" -f (Get-RelativePath $file.FullName)) -ForegroundColor Yellow
            $script:SkipItems += 1
            continue
        }
        Invoke-Deletion -Path $file.FullName -Label '源码备份'
    }

    # 3) docs 下临时图与 docs\tmp
    $docsTmp = Join-Path $RepoRoot 'docs\tmp'
    if (Test-Path -LiteralPath $docsTmp) {
        Invoke-Deletion -Path $docsTmp -Label '文档临时目录'
    }
    $docsRoot = Join-Path $RepoRoot 'docs'
    if (Test-Path -LiteralPath $docsRoot) {
        $tmpImages = Find-Items -Root $docsRoot -Patterns @('_*.png') -ExcludeDirNames @('.git')
        foreach ($file in $tmpImages) {
            if (Test-GitTracked $file.FullName) {
                Write-Host ("  [跳过] {0}（已被 git 跟踪）" -f (Get-RelativePath $file.FullName)) -ForegroundColor Yellow
                $script:SkipItems += 1
                continue
            }
            Invoke-Deletion -Path $file.FullName -Label '文档临时图'
        }
    }

    # 4) 根目录“空标题目录”（名称只由空白/格式/私有区/组合字符组成，如 U+F00D）
    $rootDirs = @(Get-ChildItem -LiteralPath $RepoRoot -Directory -Force -ErrorAction SilentlyContinue)
    foreach ($dir in $rootDirs) {
        if ($dir.Name -match '^[\s\p{Cf}\p{Zs}\p{Co}\p{Cc}\p{Mn}]+$') {
            Invoke-Deletion -Path $dir.FullName -Label '空标题目录'
        }
    }
}

function Invoke-ArtifactsCleanup {
    Write-Header '打包产物（-Artifacts）'
    $artDir = Join-Path $RepoRoot 'artifacts'
    if (-not (Test-Path -LiteralPath $artDir)) {
        Write-Host '  （artifacts\ 不存在，无需清理）' -ForegroundColor DarkGray
        return
    }
    $children = @(Get-ChildItem -LiteralPath $artDir -Force -ErrorAction SilentlyContinue)
    if ($children.Count -eq 0) {
        Write-Host '  （artifacts\ 为空）' -ForegroundColor DarkGray
        return
    }
    foreach ($child in $children) {
        Invoke-Deletion -Path $child.FullName -Label '打包产物'
    }
}

# ---- 主流程 ----
Write-Host ''
Write-Host 'LanPipe 仓库清理' -ForegroundColor Cyan
Write-Host ("  仓库：{0}" -f $RepoRoot)
$modeText = @()
if ($DoCache) {
    if ($All) { $modeText += '全部构建缓存（-All）' } else { $modeText += '轻量构建缓存' }
}
if ($Stale) { $modeText += '临时残留' }
if ($Artifacts) { $modeText += '打包产物' }
$dryText = ''
if ($DryRun) { $dryText = '（DryRun：只演练不删除）' }
Write-Host ("  模式：{0}{1}" -f ($modeText -join ' + '), $dryText)
Write-Host '  安全约束：不删除 .git、源码、锁文件、.keys\、artifacts\ 目录本身。'

if ($DoCache) { Invoke-CacheCleanup }
if ($Stale) { Invoke-StaleCleanup }
if ($Artifacts) { Invoke-ArtifactsCleanup }

Write-Header '汇总'
$sizeTotal = Format-Size $script:TotalBytes
if ($DryRun) {
    Write-Host ("  计划删除 {0} 项，合计 {1}" -f $script:TotalItems, $sizeTotal) -ForegroundColor Yellow
    Write-Host '  DryRun 模式：未删除任何文件。' -ForegroundColor Yellow
} else {
    Write-Host ("  已删除 {0} 项，合计 {1}" -f $script:TotalItems, $sizeTotal) -ForegroundColor Green
}
if ($script:SkipItems -gt 0) {
    Write-Host ("  跳过 {0} 项（被 git 跟踪，未自动删除）" -f $script:SkipItems) -ForegroundColor Yellow
}
Write-Host ''
