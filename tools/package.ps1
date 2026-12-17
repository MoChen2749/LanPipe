<#
.SYNOPSIS
    LanPipe 一键构建脚本：clean / windows / windows-arm64 / linux / linux-arm64 /
    android-debug / android-release / android-x86-debug / android-x86-release / msi / all
.DESCRIPTION
    用法（Windows）：
        build.bat <命令> [选项]
    命令：
        clean            清理构建产物与旧缓存，并清空 artifacts\ 下的旧产物（保留目录本身）；
                         默认保留 target\ 下的各平台编译缓存（加 -All 可一并清理）
        windows          构建 Windows 独立可执行文件
        linux            构建 Linux 静态 CLI（rust-lld 交叉编译）+ Linux 桌面二进制（WSL）
        android-debug    构建 Android debug APK（aarch64，zipalign + apksigner 签名）
        android-release  构建 Android release APK（未签名构建 + debug keystore 签名）
        windows-arm64    构建 Windows ARM64 独立可执行文件（需要 VS C++ ARM64 生成工具 + Clang）
        linux-arm64      构建 Linux ARM64 静态 CLI + 桌面二进制（CLI 直接交叉；桌面需 WSL + arm64 交叉工具链）
        android-x86-debug / android-x86-release   构建 Android x86_64 APK（签名流程同 arm64）
        msi              构建 MSI 安装包，并生成 .msi.sig 与 latest.json
        all              依次执行 windows、msi、linux、android-debug、android-release（不含新的 ARM / x86 变体）
    选项：
        -SkipFrontend    跳过前端构建（要求 dist\ 已是最新）
        -ForceFrontend   强制重新构建前端（默认在前端源码未变更时自动跳过）
        -Version <ver>   仅用于核对版本；实际版本以 tauri.conf.json 为准
        -Publish         兼容旧参数：msi 命令默认就会生成 latest.json
        -Url <url>       写入 latest.json 的 MSI 下载地址（默认 GitHub Release 地址）
        -Notes <text>    latest.json 的更新说明
        -Clean           构建前先执行一次 clean
        -All             仅配合 clean 使用：连各平台编译缓存（target\）一起清理
        -Bundles <list>  兼容旧用法：msi,exe,linux,android,portable 或 all
    产物统一输出到仓库根目录 artifacts\：
        LanPipe_<version>_x64-windows.exe
        LanPipe_<version>_arm64-windows.exe
        LanPipe_<version>_x64_zh-CN.msi / LanPipe_<version>_x64_zh-CN.msi.sig
        LanPipe_<version>_x86_64-linux
        lanpipe-cli_<version>_x86_64-linux
        LanPipe_<version>_aarch64-linux
        lanpipe-cli_<version>_aarch64-linux
        LanPipe_<version>_arm64-android-debug.apk
        LanPipe_<version>_arm64-android.apk
        LanPipe_<version>_x86_64-android-debug.apk
        LanPipe_<version>_x86_64-android.apk
        latest.json
    构建缓存（全部位于项目目录内，与编译同盘）：
        target\Windows_x86_64_target\    Windows x64 的 Cargo 编译缓存
        target\Windows_arm64_target\     Windows ARM64 的 Cargo 编译缓存
        target\Linux_x86_64_target\      Linux x64（CLI + WSL 桌面）的 Cargo 编译缓存
        target\Linux_arm64_target\       Linux ARM64（CLI + WSL 桌面）的 Cargo 编译缓存
        target\Android_arm64_target\     Android arm64 的 Cargo 编译缓存
        target\Android_x86_64_target\    Android x86_64 的 Cargo 编译缓存
        target\cache\                    共享缓存（Android 的 Cargo/Gradle/SDK 用户目录、临时文件）
        clean 默认只清产物与旧布局残留，保留以上编译缓存；clean -All 才会删除整个 target\。
    注意：本文件为 ANSI（GBK/CP936）编码 + CRLF；修改时请保持 ANSI（不要转成 UTF-8，尤其不要
    加 BOM），否则 Windows PowerShell 5.1 会把中文按 ANSI 解析而报错。Android 构建环境变量
    （SDK/NDK/JDK/CARGO_HOME/GRADLE_USER_HOME/ANDROID_USER_HOME/TEMP）会自动设置，缺失时给出可读错误。
.EXAMPLE
    build.bat
    build.bat windows
    build.bat all -SkipFrontend
    build.bat msi -Url https://example.com/LanPipe_0.1.3_x64_zh-CN.msi
.NOTES
    Android release APK 使用 debug keystore 签名，仅用于安装测试，不能用于应用商店发布。
#>
[CmdletBinding()]
param(
    [Parameter(Position = 0)]
    [string]$Command = '',
    [string[]]$Bundles = @(),
    [switch]$SkipFrontend,
    [switch]$ForceFrontend,
    [string]$Version = '',
    [string]$OutDir = 'artifacts',
    [switch]$Clean,
    [switch]$All,
    [switch]$Publish,
    [string]$Url = '',
    [string]$Notes = '',
    [switch]$Help
)
$ErrorActionPreference = 'Continue'
try { [Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false) } catch { }
$OutputEncoding = New-Object System.Text.UTF8Encoding($false)
$script:RepoRoot = Split-Path -Parent $PSScriptRoot
$script:OutDirName = $OutDir
$script:SkipFrontend = [bool]$SkipFrontend
$script:ForceFrontend = [bool]$ForceFrontend
$script:VersionArg = $Version
$script:UrlArg = $Url
$script:NotesArg = $Notes
$script:SignPassword = 'lanpipe-dev-key'
$script:FrontendReady = $false
$script:LastExitCode = 0
$script:Steps = New-Object System.Collections.ArrayList
$script:ScriptStart = Get-Date
$script:TargetRoot = Join-Path $script:RepoRoot 'target'
$script:CacheRoot = Join-Path $script:TargetRoot 'cache'
$script:NodeExe = ''
$script:NpmCmd = ''
$script:NpxCmd = ''
$script:CargoExe = ''
$script:TauriCli = ''
$script:PowerShellExe = ''
trap {
    Write-Host ''
    Write-Host ('[失败] ' + $_.Exception.Message) -ForegroundColor Red
    if ($_.InvocationInfo -and $_.InvocationInfo.ScriptLineNumber) {
        Write-Host ('       位置：{0} 第 {1} 行' -f $_.InvocationInfo.ScriptName, $_.InvocationInfo.ScriptLineNumber) -ForegroundColor DarkGray
    }
    exit 1
}
# ------------------------------------------------------------------ 输出辅助
function Write-Title([string]$text) {
    Write-Host ''
    Write-Host ('==> ' + $text) -ForegroundColor Cyan
}
function Write-Detail([string]$text) { Write-Host ('    ' + $text) -ForegroundColor Gray }
function Write-Notice([string]$text) { Write-Host ('[提示] ' + $text) -ForegroundColor Yellow }
function Write-Ok([string]$text) { Write-Host ('[完成] ' + $text) -ForegroundColor Green }
function Write-Fail([string]$text) { Write-Host ('[失败] ' + $text) -ForegroundColor Red }
function Format-Elapsed([TimeSpan]$ts) {
    if ($ts.TotalMinutes -ge 1) {
        return ('{0:N0} 分 {1:D2} 秒' -f [math]::Floor($ts.TotalMinutes), $ts.Seconds)
    }
    return ('{0:N1} 秒' -f $ts.TotalSeconds)
}
function Format-Size([long]$bytes) {
    if ($bytes -ge 1GB) { return ('{0:N2} GB' -f ($bytes / 1GB)) }
    if ($bytes -ge 1MB) { return ('{0:N2} MB' -f ($bytes / 1MB)) }
    if ($bytes -ge 1KB) { return ('{0:N1} KB' -f ($bytes / 1KB)) }
    return ('{0} B' -f $bytes)
}
function Get-PathSize([string]$path) {
    if (-not (Test-Path -LiteralPath $path)) { return [long]0 }
    $item = Get-Item -LiteralPath $path -Force -ErrorAction SilentlyContinue
    if (-not $item) { return [long]0 }
    if (-not $item.PSIsContainer) { return [long]$item.Length }
    $sum = [long]0
    $files = Get-ChildItem -LiteralPath $path -Recurse -File -Force -ErrorAction SilentlyContinue
    foreach ($f in $files) { $sum += [long]$f.Length }
    return $sum
}
function Get-Sha256([string]$path) {
    return (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()
}
# 删除目录/文件，带重试：Windows 上杀毒软件扫描刚写出的 DLL、或残留 cargo/tauri
# 进程持有句柄时会短暂报 “Access is denied”，等待后重试通常即可成功。
function Remove-PathWithRetry([string]$path, [string]$label) {
    for ($attempt = 1; $attempt -le 3; $attempt++) {
        try {
            Remove-Item -LiteralPath $path -Recurse -Force -ErrorAction Stop
            return
        } catch {
            if ($attempt -ge 3) {
                throw ($label + ' 失败（可能被 cargo/tauri/java 进程占用，或被杀毒软件扫描中）：' + $_.Exception.Message + '。请关闭占用进程后重试。')
            }
            Write-Detail ('删除 ' + $label + ' 时遇到占用，2 秒后重试（第 ' + $attempt + ' 次）...')
            Start-Sleep -Seconds 2
        }
    }
}
# ------------------------------------------------------------------ 路径与工具
function Resolve-RepoPath([string]$path) {
    if ([System.IO.Path]::IsPathRooted($path)) { return [System.IO.Path]::GetFullPath($path) }
    return [System.IO.Path]::GetFullPath((Join-Path $script:RepoRoot $path))
}
# 每个平台/指令集一个 Cargo 编译缓存目录：target\<平台>_target\
# 统一放在项目 target\ 下，与源码同盘；产物仍统一收集到 artifacts\。
function Get-PlatformTargetDir([string]$name) {
    $dir = Join-Path $script:TargetRoot ($name + '_target')
    if (-not (Test-Path -LiteralPath $dir)) { New-Item -ItemType Directory -Force -Path $dir | Out-Null }
    return $dir
}
# 与平台无关的共享缓存（Android 的 Cargo/Gradle/SDK 用户目录、临时文件）：target\cache\
function Get-BuildCacheDir([string]$name) {
    $dir = Join-Path $script:CacheRoot $name
    if (-not (Test-Path -LiteralPath $dir)) { New-Item -ItemType Directory -Force -Path $dir | Out-Null }
    return $dir
}
function Get-ArtifactsDir {
    $dir = Resolve-RepoPath $script:OutDirName
    if (-not (Test-Path -LiteralPath $dir)) { New-Item -ItemType Directory -Force -Path $dir | Out-Null }
    return $dir
}
function Add-ToPath([string]$dir) {
    if (-not $dir) { return }
    if (-not (Test-Path -LiteralPath $dir)) { return }
    $normalized = $dir.TrimEnd('\')
    foreach ($part in ($env:PATH -split ';')) {
        if ($part -and ($part.TrimEnd('\') -ieq $normalized)) { return }
    }
    $env:PATH = $normalized + ';' + $env:PATH
}
function Resolve-Tool([string]$name, [string]$friendly, [string[]]$candidates) {
    $cmd = Get-Command $name -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($cmd) { return $cmd.Source }
    foreach ($candidate in $candidates) {
        if ($candidate -and (Test-Path -LiteralPath $candidate)) { return $candidate }
    }
    throw ('未找到 ' + $friendly + '（' + $name + '）。请安装后重试。')
}
function Initialize-Toolchain {
    if ($script:NodeExe -and $script:CargoExe) { return }
    $nodeCmd = Get-Command node.exe -ErrorAction SilentlyContinue | Select-Object -First 1
    if (-not $nodeCmd) {
        $nodeCmd = Get-Command node -ErrorAction SilentlyContinue | Select-Object -First 1
    }
    if (-not $nodeCmd) {
        throw '未找到 Node.js（node.exe）。请安装 Node.js 18+ 并加入 PATH。'
    }
    $script:NodeExe = $nodeCmd.Source
    $nodeDir = Split-Path -Parent $nodeCmd.Source
    Add-ToPath $nodeDir
    $script:NpmCmd = Resolve-Tool 'npm.cmd' 'npm' @((Join-Path $nodeDir 'npm.cmd'))
    $script:NpxCmd = Resolve-Tool 'npx.cmd' 'npx' @((Join-Path $nodeDir 'npx.cmd'))
    $cargoDir = Join-Path $env:USERPROFILE '.cargo\bin'
    $script:CargoExe = Resolve-Tool 'cargo.exe' 'Rust cargo' @((Join-Path $cargoDir 'cargo.exe'))
    Add-ToPath (Split-Path -Parent $script:CargoExe)
    # Cargo 的 crate 索引/源码缓存也统一到项目 target\cache\cargo-home（与 Android 共用）；
    # rustup 工具链本身仍位于用户目录（CARGO_HOME 只影响 registry/git 缓存）。
    $cargoHome = Join-Path $script:CacheRoot 'cargo-home'
    if (-not (Test-Path -LiteralPath $cargoHome)) { New-Item -ItemType Directory -Force -Path $cargoHome | Out-Null }
    $env:CARGO_HOME = $cargoHome
    Write-Detail ('Cargo 缓存：' + $cargoHome)
    $psExe = Join-Path $PSHOME 'powershell.exe'
    if (-not (Test-Path -LiteralPath $psExe)) { $psExe = 'powershell.exe' }
    $script:PowerShellExe = $psExe
    Write-Detail ('node ' + ((& $script:NodeExe --version 2>&1 | Out-String).Trim()))
    Write-Detail ((& $script:CargoExe --version 2>&1 | Out-String).Trim())
}
function Ensure-TauriCli {
    if (-not $script:NodeExe) { Initialize-Toolchain }
    $cli = Join-Path $script:RepoRoot 'node_modules\.bin\tauri.cmd'
    if (-not (Test-Path -LiteralPath $cli)) {
        Write-Notice '未找到 node_modules\.bin\tauri.cmd，先执行 npm ci 安装依赖 ...'
        Invoke-Native $script:NpmCmd @('ci') 'npm ci' $script:RepoRoot
    }
    if (-not (Test-Path -LiteralPath $cli)) {
        throw '未找到 tauri CLI（node_modules\.bin\tauri.cmd）。请先在仓库根目录执行 npm ci。'
    }
    $script:TauriCli = $cli
    return $cli
}
# ------------------------------------------------------------------ 原生命令
# 统一执行原生命令：脚本内不用 EAP=Stop，避免原生命令写 stderr 时报
# NativeCommandError；这里显式记录并检查退出码。
function Invoke-Native {
    param(
        [Parameter(Mandatory = $true)][string]$Exe,
        [string[]]$Arguments = @(),
        [string]$What = '',
        [string]$WorkDir = '',
        [switch]$AllowFailure
    )
    if (-not $What) { $What = $Exe }
    $display = $Exe
    if ($Arguments -and $Arguments.Count -gt 0) { $display = $display + ' ' + ($Arguments -join ' ') }
    Write-Detail ('执行：' + $display)
    $started = Get-Date
    Push-Location
    try {
        if ($WorkDir) { Set-Location -LiteralPath $WorkDir }
        & $Exe @Arguments
        $code = $LASTEXITCODE
    } finally {
        Pop-Location
    }
    if ($null -eq $code) { $code = 0 }
    $script:LastExitCode = [int]$code
    Write-Detail ('退出码：' + $code + '（' + (Format-Elapsed ((Get-Date) - $started)) + '）')
    if ($code -ne 0 -and -not $AllowFailure) {
        throw ($What + ' 失败（退出码 ' + $code + '），请查看上方日志。')
    }
}
# 需要捕获输出时使用（例如查询版本、列出 WSL 发行版）。
function Invoke-Capture {
    param(
        [Parameter(Mandatory = $true)][string]$Exe,
        [string[]]$Arguments = @(),
        [switch]$AllowFailure
    )
    $out = & $Exe @Arguments 2>&1
    $code = $LASTEXITCODE
    if ($null -eq $code) { $code = 0 }
    if ($code -ne 0 -and -not $AllowFailure) {
        throw ('执行 ' + $Exe + ' 失败（退出码 ' + $code + '）：' + (($out | Out-String).Trim()))
    }
    return @{ Code = [int]$code; Output = (($out | ForEach-Object { [string]$_ }) -join "`n") }
}
# ------------------------------------------------------------------ 版本 / 前端 / 产物
function Get-ProjectVersion {
    $confPath = Join-Path $script:RepoRoot 'apps\desktop\src-tauri\tauri.conf.json'
    if (-not (Test-Path -LiteralPath $confPath)) {
        throw ('未找到 tauri 配置：' + $confPath + '，请确认在 LanPipe 仓库中运行。')
    }
    $raw = Get-Content -LiteralPath $confPath -Raw -Encoding UTF8
    $conf = $null
    try { $conf = $raw | ConvertFrom-Json } catch { throw ('解析 tauri.conf.json 失败：' + $_.Exception.Message) }
    $value = [string]$conf.version
    if ([string]::IsNullOrWhiteSpace($value)) {
        throw ('tauri.conf.json 缺少 version 字段：' + $confPath)
    }
    $value = $value.Trim()
    if ($script:VersionArg -and $script:VersionArg.Trim() -ne '' -and $script:VersionArg.Trim() -ne $value) {
        Write-Notice ('-Version 指定 ' + $script:VersionArg.Trim() + '，与配置版本 ' + $value + ' 不一致；产物按配置版本命名。')
    }
    return $value
}
function Test-FrontendFresh {
    # 判断 dist\index.html 是否已覆盖全部前端源码：全部输入文件都不晚于 dist 产物即视为最新
    $distIndex = Join-Path $script:RepoRoot 'dist\index.html'
    if (-not (Test-Path -LiteralPath $distIndex)) { return $false }
    $distTime = (Get-Item -LiteralPath $distIndex).LastWriteTimeUtc
    $inputs = @('src', 'public', 'index.html', 'vite.config.ts', 'package.json', 'package-lock.json', 'tsconfig.json')
    foreach ($rel in $inputs) {
        $p = Join-Path $script:RepoRoot $rel
        if (-not (Test-Path -LiteralPath $p)) { continue }
        $item = Get-Item -LiteralPath $p
        if ($item.PSIsContainer) {
            $latest = Get-ChildItem -LiteralPath $p -Recurse -File -Force -ErrorAction SilentlyContinue |
                Sort-Object LastWriteTimeUtc -Descending | Select-Object -First 1
            if ($latest -and $latest.LastWriteTimeUtc -gt $distTime) { return $false }
        } elseif ($item.LastWriteTimeUtc -gt $distTime) {
            return $false
        }
    }
    return $true
}
function Ensure-Frontend {
    if ($script:FrontendReady) { return }
    $distIndex = Join-Path $script:RepoRoot 'dist\index.html'
    if ($script:SkipFrontend) {
        if (-not (Test-Path -LiteralPath $distIndex)) {
            throw '指定了 -SkipFrontend，但 dist\index.html 不存在。请去掉该参数或先执行 npm run build。'
        }
        Write-Notice '按 -SkipFrontend 跳过前端构建（使用现有 dist\）。'
        $script:FrontendReady = $true
        return
    }
    if (-not $script:ForceFrontend -and (Test-FrontendFresh)) {
        Write-Notice '前端源码未变更，跳过 npm run build（保留构建缓存；可用 -ForceFrontend 强制重建）。'
        $script:FrontendReady = $true
        return
    }
    Initialize-Toolchain
    if (-not (Test-Path -LiteralPath (Join-Path $script:RepoRoot 'node_modules'))) {
        Invoke-Native $script:NpmCmd @('ci') 'npm ci（安装前端依赖）' $script:RepoRoot
    }
    Invoke-Native $script:NpmCmd @('run', 'build') '前端构建（npm run build）' $script:RepoRoot
    if (-not (Test-Path -LiteralPath $distIndex)) {
        throw '前端构建后仍未找到 dist\index.html，请检查 vite 构建日志。'
    }
    $script:FrontendReady = $true
}
function Publish-Artifact([string]$source, [string]$name) {
    if (-not (Test-Path -LiteralPath $source)) { throw ('未找到待收集的产物：' + $source) }
    $artifactsDir = Get-ArtifactsDir
    $target = Join-Path $artifactsDir $name
    Copy-Item -LiteralPath $source -Destination $target -Force
    $size = (Get-Item -LiteralPath $target).Length
    $sha = Get-Sha256 $target
    Write-Host ('[产物] ' + $name) -ForegroundColor White
    Write-Host ('       大小：{0:N0} 字节（{1}）' -f $size, (Format-Size $size)) -ForegroundColor Gray
    Write-Host ('       SHA256：' + $sha) -ForegroundColor Yellow
    return (Get-Item -LiteralPath $target)
}
function Find-LatestFile([string]$dir, [string]$filter) {
    if (-not (Test-Path -LiteralPath $dir)) { return $null }
    return (Get-ChildItem -LiteralPath $dir -Filter $filter -File -ErrorAction SilentlyContinue |
        Sort-Object LastWriteTime -Descending | Select-Object -First 1)
}
# ------------------------------------------------------------------ clean
# 默认（保留编译缓存）：删除产物与旧布局残留，保留 target\<平台>_target\ 与 target\cache\ 下的
# 编译缓存；-IncludeCache（命令 clean -All）则连整个 target\ 一起删除。
function Invoke-Clean {
    param([switch]$IncludeCache)
    if ($IncludeCache) { Write-Title '清理全部构建缓存与产物' } else { Write-Title '清理构建产物（保留编译缓存）' }
    $productTargets = @(
        'dist-linux',
        'target-linux',
        'dist-bin',
        'apps\desktop\src-tauri\target',
        'apps\desktop\src-tauri\gen\android\build',
        'apps\desktop\src-tauri\gen\android\.gradle',
        'apps\desktop\src-tauri\gen\android\.kotlin',
        'apps\desktop\src-tauri\gen\android\app\build',
        'apps\desktop\src-tauri\gen\android\buildSrc\build',
        'apps\desktop\src-tauri\gen\android\buildSrc\.gradle',
        'apps\desktop\src-tauri\gen\android\app\src\main\jniLibs'
    )
    $script:CleanRemoved = 0
    $script:CleanFreed = [long]0
    $remove = {
        param([string]$relative)
        $path = Join-Path $script:RepoRoot $relative
        if (-not (Test-Path -LiteralPath $path)) { return }
        $size = Get-PathSize $path
        Remove-PathWithRetry $path $relative
        $script:CleanRemoved++
        $script:CleanFreed += $size
        Write-Detail ('已删除 ' + $relative + '（' + (Format-Size $size) + '）')
    }
    if ($IncludeCache) {
        foreach ($relative in $productTargets) { & $remove $relative }
        & $remove 'target'
    } else {
        # 清理 target\ 下的旧布局残留与临时文件；保留 target\*_target\（平台编译缓存）、
        # target\cache\（共享缓存，仅清其中 tmp/apk-tmp/work 临时目录）与 dist\（前端构建产物，
        # 保留它可避免下次构建重新触发 lanpipe 的 release 重编）。
        if (Test-Path -LiteralPath $script:TargetRoot) {
            foreach ($entry in @(Get-ChildItem -LiteralPath $script:TargetRoot -Force -ErrorAction SilentlyContinue)) {
                if ($entry.Name -ieq 'cache') {
                    foreach ($sub in @('tmp', 'apk-tmp', 'work')) {
                        $subPath = Join-Path $entry.FullName $sub
                        if (Test-Path -LiteralPath $subPath) {
                            $size = Get-PathSize $subPath
                            Remove-PathWithRetry $subPath ('target\cache\' + $sub)
                            $script:CleanRemoved++
                            $script:CleanFreed += $size
                            Write-Detail ('已删除 target\cache\' + $sub + '（' + (Format-Size $size) + '）')
                        }
                    }
                    continue
                }
                if ($entry.PSIsContainer -and ($entry.Name -match '_target$')) { continue }
                $size = Get-PathSize $entry.FullName
                Remove-PathWithRetry $entry.FullName ('target\' + $entry.Name)
                $script:CleanRemoved++
                $script:CleanFreed += $size
                Write-Detail ('已删除旧缓存/临时项 target\' + $entry.Name + '（' + (Format-Size $size) + '）')
            }
        }
        foreach ($relative in $productTargets) { & $remove $relative }
    }
    # 根目录临时日志（构建脚本/调试遗留）
    $logFiles = Get-ChildItem -LiteralPath $script:RepoRoot -File -Filter '*.log' -ErrorAction SilentlyContinue
    foreach ($log in $logFiles) {
        $script:CleanFreed += [long]$log.Length
        Remove-Item -LiteralPath $log.FullName -Force
        $script:CleanRemoved++
        Write-Detail ('已删除日志 ' + $log.Name)
    }
    # 清空 artifacts\ 下的旧产物，但保留目录本身（.keys\ 在仓库根，不受影响）
    $artifactsDir = Resolve-RepoPath $script:OutDirName
    if (-not (Test-Path -LiteralPath $artifactsDir)) {
        New-Item -ItemType Directory -Force -Path $artifactsDir | Out-Null
        Write-Detail ('已创建空目录 ' + $script:OutDirName)
    }
    $oldItems = @(Get-ChildItem -LiteralPath $artifactsDir -Force -ErrorAction SilentlyContinue)
    $oldBytes = [long]0
    foreach ($item in $oldItems) { $oldBytes += Get-PathSize $item.FullName }
    foreach ($item in $oldItems) {
        if ($item.Name -eq '.keys') { Write-Notice 'artifacts 下发现 .keys，按约定保留。'; continue }
        Remove-PathWithRetry $item.FullName ('artifacts\' + $item.Name)
    }
    $script:CleanFreed += $oldBytes
    Write-Ok ('清理完成：移除 ' + $script:CleanRemoved + ' 个缓存项/日志文件，释放约 ' + (Format-Size $script:CleanFreed) + '。')
    if ($IncludeCache) {
        Write-Ok '已按 -All 清理全部编译缓存（包括 target\ 下的平台缓存）。'
    } else {
        Write-Ok '已保留各平台编译缓存（target\*_target\ 与 target\cache\）；如需全部清理请加 -All。'
    }
    Write-Ok ('artifacts 已清空 ' + $oldItems.Count + ' 项（' + (Format-Size $oldBytes) + '），目录保留。')
}
# ------------------------------------------------------------------ windows
function Build-Windows {
    Initialize-Toolchain
    $version = Get-ProjectVersion
    Write-Title '构建 Windows 独立可执行文件'
    Ensure-Frontend
    $targetDir = Get-PlatformTargetDir 'Windows_x86_64'
    $env:CARGO_TARGET_DIR = $targetDir
    Write-Detail ('编译缓存：' + $targetDir)
    Invoke-Native $script:CargoExe @('build', '--release', '--features', 'custom-protocol', '-p', 'lanpipe') 'cargo build --release -p lanpipe' $script:RepoRoot
    $exe = Join-Path $targetDir 'release\lanpipe.exe'
    if (-not (Test-Path -LiteralPath $exe)) { throw ('未找到 Windows 可执行文件：' + $exe) }
    Publish-Artifact $exe ('LanPipe_' + $version + '_x64-windows.exe') | Out-Null
}
# ------------------------------------------------------------------ rust target / windows-arm64
function Test-RustTarget([string]$target) {
    $rustc = Join-Path (Split-Path -Parent $script:CargoExe) 'rustc.exe'
    if (-not (Test-Path -LiteralPath $rustc)) {
        $cmd = Get-Command rustc.exe -ErrorAction SilentlyContinue | Select-Object -First 1
        if (-not $cmd) { return $false }
        $rustc = $cmd.Source
    }
    $sysroot = (& $rustc --print sysroot 2>&1 | Out-String).Trim()
    if (-not $sysroot) { return $false }
    $libDir = Join-Path $sysroot ('lib\rustlib\' + $target + '\lib')
    if (-not (Test-Path -LiteralPath $libDir)) { return $false }
    $std = Get-ChildItem -LiteralPath $libDir -Filter 'libstd*.rlib' -File -ErrorAction SilentlyContinue | Select-Object -First 1
    return ($null -ne $std)
}
function Get-VsInstallPath {
    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
    if (Test-Path -LiteralPath $vswhere) {
        $p = (& $vswhere -latest -products * -property installationPath 2>$null | Out-String).Trim()
        if ($p) { return $p }
    }
    foreach ($c in @('C:\Program Files\Microsoft Visual Studio\2022\BuildTools', 'C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools', 'C:\Program Files\Microsoft Visual Studio\2022\Community', 'C:\Program Files\Microsoft Visual Studio\2022\Professional')) {
        if (Test-Path -LiteralPath $c) { return $c }
    }
    return $null
}

function Get-WindowsArm64Toolchain {
    $info = [ordered]@{
        MsvcDir = $null
        SdkInclude = $null
        Clang = $null
        ClangKind = $null
        LlvmLib = $null
    }
    $missing = New-Object System.Collections.Generic.List[string]
    $vs = Get-VsInstallPath
    if ($vs) {
        $msvcRoot = Join-Path $vs 'VC\Tools\MSVC'
        if (Test-Path -LiteralPath $msvcRoot) {
            $cand = Get-ChildItem -LiteralPath $msvcRoot -Directory -ErrorAction SilentlyContinue | Sort-Object Name -Descending | Select-Object -First 1
            if ($cand) { $info.MsvcDir = $cand.FullName }
        }
    }
    $armLibOk = $false
    if ($info.MsvcDir) {
        $cl = Join-Path $info.MsvcDir 'bin\Hostx64\arm64\cl.exe'
        $libDir = Join-Path $info.MsvcDir 'lib\arm64'
        $armLibOk = (Test-Path -LiteralPath $cl) -and (Test-Path -LiteralPath (Join-Path $libDir 'msvcrt.lib')) -and (Test-Path -LiteralPath (Join-Path $libDir 'vcruntime.lib')) -and (Test-Path -LiteralPath (Join-Path $libDir 'libcmt.lib'))
        if ($armLibOk) { $info.LlvmLib = Join-Path $info.MsvcDir 'bin\Hostx64\arm64\lib.exe' }
    }
    if (-not $armLibOk) {
        $missing.Add('MSVC ARM64 工具链（VS Build Tools 组件“MSVC v143 - VS 2022 C++ ARM64/ARM64EC 生成工具”，含 cl.exe、lib.exe 与 arm64 CRT 库）')
    }
    $sdkRoot = 'C:\Program Files (x86)\Windows Kits\10\Include'
    if (Test-Path -LiteralPath $sdkRoot) {
        $sdk = Get-ChildItem -LiteralPath $sdkRoot -Directory -ErrorAction SilentlyContinue | Where-Object { $_.Name -match '^10\.' } | Sort-Object Name -Descending | Select-Object -First 1
        if ($sdk) { $info.SdkInclude = $sdk.FullName }
    }
    if (-not $info.SdkInclude) {
        $missing.Add('Windows SDK（Windows Kits\10\Include\10.*）')
    }
    # clang：PATH → LLVM → VS 自带 → Android NDK（NDK 自带 clang 21 也可作为 CC）
    $clang = Get-Command clang.exe -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($clang) { $info.Clang = $clang.Source; $info.ClangKind = 'path' }
    if (-not $info.Clang) {
        foreach ($c in @('C:\Program Files\LLVM\bin\clang.exe', 'C:\Program Files (x86)\LLVM\bin\clang.exe')) {
            if (Test-Path -LiteralPath $c) { $info.Clang = $c; $info.ClangKind = 'llvm'; break }
        }
    }
    if (-not $info.Clang) {
        $vsClang = @()
        if ($vs) {
            $vsClang += (Join-Path $vs 'VC\Tools\Llvm\bin\clang.exe')
            $vsClang += (Join-Path $vs 'VC\Tools\Llvm\x64\bin\clang.exe')
        }
        foreach ($c in $vsClang) { if (Test-Path -LiteralPath $c) { $info.Clang = $c; $info.ClangKind = 'vsllvm'; break } }
    }
    if (-not $info.Clang) {
        $ndkRoots = @()
        foreach ($base in @($env:ANDROID_HOME, $env:ANDROID_SDK_ROOT, 'F:\Android\android-sdk')) {
            if ($base -and (Test-Path -LiteralPath (Join-Path $base 'ndk'))) { $ndkRoots += (Join-Path $base 'ndk') }
        }
        foreach ($nr in $ndkRoots) {
            $ndks = Get-ChildItem -LiteralPath $nr -Directory -ErrorAction SilentlyContinue | Sort-Object Name -Descending
            foreach ($n in $ndks) {
                $c = Join-Path $n.FullName 'toolchains\llvm\prebuilt\windows-x86_64\bin\clang.exe'
                if (Test-Path -LiteralPath $c) { $info.Clang = $c; $info.ClangKind = 'ndk'; break }
            }
            if ($info.Clang) { break }
        }
    }
    if (-not $info.Clang) {
        $missing.Add('Clang（ring 在 Windows ARM64 上强制用 clang 编译 C 代码；请安装 LLVM / VS 的“C++ Clang 工具”组件，或安装 Android NDK 使用其 clang）')
    }
    return @{ Info = $info; Missing = $missing }
}

function Get-ShortPathSafe([string]$path) {
    try {
        $fso = New-Object -ComObject Scripting.FileSystemObject
        return $fso.GetFolder($path).ShortPath
    } catch {
        return $path
    }
}

function Initialize-WindowsArm64Env([hashtable]$tc) {
    $info = $tc.Info
    $clangDir = Split-Path -Parent $info.Clang
    $env:CC_aarch64_pc_windows_msvc = $info.Clang
    $cxx = Join-Path $clangDir 'clang++.exe'
    if (Test-Path -LiteralPath $cxx) { $env:CXX_aarch64_pc_windows_msvc = $cxx }
    $ndkLib = Join-Path $clangDir 'llvm-lib.exe'
    if (Test-Path -LiteralPath $ndkLib) { $env:AR_aarch64_pc_windows_msvc = $ndkLib }
    elseif ($info.LlvmLib -and (Test-Path -LiteralPath $info.LlvmLib)) { $env:AR_aarch64_pc_windows_msvc = $info.LlvmLib }
    $sdk = $info.SdkInclude
    $incDirs = @(
        (Join-Path $info.MsvcDir 'include'),
        (Join-Path $sdk 'ucrt'),
        (Join-Path $sdk 'um'),
        (Join-Path $sdk 'shared')
    )
    $flags = @()
    foreach ($d in $incDirs) {
        if ($d -and (Test-Path -LiteralPath $d)) { $flags += ('-isystem' + (Get-ShortPathSafe $d)) }
    }
    $env:CFLAGS_aarch64_pc_windows_msvc = ($flags -join ' ')
    $tmp = Get-BuildCacheDir 'tmp\win-arm64'
    $env:TEMP = $tmp
    $env:TMP = $tmp
    Write-Detail ('Clang：' + $info.Clang + '（' + $info.ClangKind + '）')
    Write-Detail ('MSVC：' + $info.MsvcDir)
    Write-Detail ('SDK ：' + $info.SdkInclude)
}

function Build-WindowsArm64 {
    Initialize-Toolchain
    $version = Get-ProjectVersion
    Write-Title '构建 Windows ARM64 独立可执行文件'
    $target = 'aarch64-pc-windows-msvc'
    if (-not (Test-RustTarget $target)) {
        throw ('缺少 Rust target ' + $target + '：请执行 `rustup target add ' + $target + '` 后重试（网络受限时可设置 RUSTUP_DIST_SERVER 使用镜像）。')
    }
    $tc = Get-WindowsArm64Toolchain
    if ($tc.Missing.Count -gt 0) {
        foreach ($item in $tc.Missing) { Write-Notice ('缺少：' + $item) }
        throw ('Windows ARM64 工具链不完整，无法构建 ' + $target + '。请安装构建工具后重试，或使用 CI（.github/workflows/release.yml 的 windows-arm64 任务）。')
    }
    Initialize-WindowsArm64Env $tc
    Ensure-Frontend
    $targetDir = Get-PlatformTargetDir 'Windows_arm64'
    $env:CARGO_TARGET_DIR = $targetDir
    Write-Detail ('编译缓存：' + $targetDir)
    Invoke-Native $script:CargoExe @('build', '--release', '--features', 'custom-protocol', '-p', 'lanpipe', '--target', $target) ('cargo build --release --target ' + $target) $script:RepoRoot
    $exe = Join-Path $targetDir ($target + '\release\lanpipe.exe')
    if (-not (Test-Path -LiteralPath $exe)) { throw ('未找到 Windows ARM64 可执行文件：' + $exe) }
    Publish-Artifact $exe ('LanPipe_' + $version + '_arm64-windows.exe') | Out-Null
}
# ------------------------------------------------------------------ msi
function Get-ReleaseUrl([string]$version) {
    if ($script:UrlArg -and $script:UrlArg.Trim() -ne '') { return $script:UrlArg.Trim() }
    if ($env:LANPIPE_RELEASE_URL) { return ([string]$env:LANPIPE_RELEASE_URL).Trim() }
    return 'https://github.com/MoChen2749/LanPipe/releases/download/v' + $version + '/LanPipe_' + $version + '_x64_zh-CN.msi'
}
function Build-Msi {
    Initialize-Toolchain
    $version = Get-ProjectVersion
    Write-Title '构建 MSI 安装包'
    Ensure-Frontend
    $targetDir = Get-PlatformTargetDir 'Windows_x86_64'
    $env:CARGO_TARGET_DIR = $targetDir
    Write-Detail ('编译缓存：' + $targetDir)
    $tauri = Ensure-TauriCli
    Write-Detail '首次打包会自动下载 WiX 到 %LOCALAPPDATA%\tauri，可能需要几分钟 ...'
    Invoke-Native $tauri @('build', '--no-bundle') 'tauri build --no-bundle' (Join-Path $script:RepoRoot 'apps\desktop\src-tauri')
    # Windows 下 cdylib 会产出 lanpipe_lib.dll，Tauri 默认会把它一起打进 MSI；安装目录只需要 exe，打包前删除。
    $libDll = Join-Path $targetDir 'release\lanpipe_lib.dll'
    if (Test-Path -LiteralPath $libDll) { Remove-Item -LiteralPath $libDll -Force }
    Invoke-Native $tauri @('bundle', '--bundles', 'msi') 'tauri bundle --bundles msi' (Join-Path $script:RepoRoot 'apps\desktop\src-tauri')
    $msi = $null
    foreach ($dir in @(
            (Join-Path $targetDir 'release\bundle\msi'),
            (Join-Path $script:RepoRoot 'target\release\bundle\msi'),
            (Join-Path $script:RepoRoot 'apps\desktop\src-tauri\target\release\bundle\msi'))) {
        $found = Find-LatestFile $dir '*.msi'
        if ($found -and (-not $msi -or $found.LastWriteTime -gt $msi.LastWriteTime)) { $msi = $found }
    }
    if (-not $msi) { throw 'tauri build 已结束，但未找到 MSI 产物，请查看上方日志。' }
    $msiName = 'LanPipe_' + $version + '_x64_zh-CN.msi'
    $msiArtifact = Publish-Artifact $msi.FullName $msiName
    Write-Title '生成 MSI 更新签名与 latest.json'
    $url = Get-ReleaseUrl $version
    $notes = $script:NotesArg
    if ([string]::IsNullOrWhiteSpace($notes)) { $notes = 'LanPipe v' + $version }
    Write-Detail ('下载地址：' + $url)
    $publishScript = Join-Path $PSScriptRoot 'publish-release.ps1'
    if (-not (Test-Path -LiteralPath $publishScript)) { throw ('未找到发布脚本：' + $publishScript) }
    $outFile = Join-Path (Get-ArtifactsDir) 'latest.json'
    Invoke-Native $script:PowerShellExe @(
        '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $publishScript,
        '-Installer', $msiArtifact.FullName,
        '-Version', $version,
        '-Url', $url,
        '-Notes', $notes,
        '-Password', $script:SignPassword,
        '-OutFile', $outFile
    ) 'tools\publish-release.ps1（更新签名 + latest.json）' $script:RepoRoot
    $sig = $msiArtifact.FullName + '.sig'
    if (-not (Test-Path -LiteralPath $sig)) { throw ('未生成 MSI 签名文件：' + $sig) }
    Write-Host ('[产物] ' + $msiName + '.sig') -ForegroundColor White
    Write-Host ('       大小：{0:N0} 字节' -f (Get-Item -LiteralPath $sig).Length) -ForegroundColor Gray
    if (-not (Test-Path -LiteralPath $outFile)) { throw ('未生成 latest.json：' + $outFile) }
    Write-Host '[产物] latest.json' -ForegroundColor White
    Write-Host ('       SHA256：' + (Get-Sha256 $outFile)) -ForegroundColor Yellow
}
# ------------------------------------------------------------------ linux
function Build-Linux {
    Initialize-Toolchain
    $version = Get-ProjectVersion
    $buildLinux = Join-Path $PSScriptRoot 'build-linux.ps1'
    if (-not (Test-Path -LiteralPath $buildLinux)) { throw ('未找到 Linux 构建脚本：' + $buildLinux) }
    Write-Title '构建 Linux 静态 CLI（rust-lld + musl 交叉编译，无需 WSL）'
    Invoke-Native $script:PowerShellExe @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $buildLinux, '-Command', 'cli') 'tools\build-linux.ps1 -Command cli' $script:RepoRoot
    $cli = Join-Path $script:RepoRoot 'dist-linux\lanpipe-cli'
    if (-not (Test-Path -LiteralPath $cli)) { throw ('未找到 Linux CLI 产物：' + $cli) }
    Publish-Artifact $cli ('lanpipe-cli_' + $version + '_x86_64-linux') | Out-Null
    Write-Title '构建 Linux 桌面二进制（WSL 内编译）'
    Invoke-Native $script:PowerShellExe @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $buildLinux, '-Command', 'desktop') 'tools\build-linux.ps1 -Command desktop' $script:RepoRoot -AllowFailure
    $code = $script:LastExitCode
    if ($code -eq 3) {
        Write-Notice 'WSL 不可用，已跳过 Linux 桌面二进制；本次只完成 Linux 静态 CLI。'
        Write-Notice '安装 WSL 后（wsl --install -d Ubuntu）重新执行 build.bat linux 即可生成桌面二进制。'
        return
    }
    if ($code -ne 0) { throw ('Linux 桌面二进制构建失败（退出码 ' + $code + '），请查看上方 WSL 日志。') }
    $desktop = Join-Path $script:RepoRoot 'dist-linux\lanpipe'
    if (-not (Test-Path -LiteralPath $desktop)) { throw ('WSL 构建结束，但未找到 Linux 桌面二进制：' + $desktop) }
    Publish-Artifact $desktop ('LanPipe_' + $version + '_x86_64-linux') | Out-Null
}
# ------------------------------------------------------------------ linux-arm64
function Build-LinuxArm64 {
    Initialize-Toolchain
    $version = Get-ProjectVersion
    $buildLinux = Join-Path $PSScriptRoot 'build-linux.ps1'
    if (-not (Test-Path -LiteralPath $buildLinux)) { throw ('未找到 Linux 构建脚本：' + $buildLinux) }
    Write-Title '构建 Linux ARM64 静态 CLI（rust-lld + musl 交叉编译，无需 WSL）'
    Invoke-Native $script:PowerShellExe @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $buildLinux, '-Command', 'cli', '-Arch', 'arm64') 'tools\build-linux.ps1 -Command cli -Arch arm64' $script:RepoRoot
    $cli = Join-Path $script:RepoRoot 'dist-linux\lanpipe-cli-arm64'
    if (-not (Test-Path -LiteralPath $cli)) { throw ('未找到 Linux ARM64 CLI 产物：' + $cli) }
    Publish-Artifact $cli ('lanpipe-cli_' + $version + '_aarch64-linux') | Out-Null
    Write-Title '构建 Linux ARM64 桌面二进制（WSL 交叉编译）'
    Invoke-Native $script:PowerShellExe @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $buildLinux, '-Command', 'desktop', '-Arch', 'arm64') 'tools\build-linux.ps1 -Command desktop -Arch arm64' $script:RepoRoot -AllowFailure
    $code = $script:LastExitCode
    if ($code -eq 3) {
        Write-Notice 'WSL 不可用，已跳过 Linux ARM64 桌面二进制；本次只完成 Linux ARM64 静态 CLI。'
        return
    }
    if ($code -ne 0) { throw ('Linux ARM64 桌面二进制构建失败（退出码 ' + $code + '），请查看上方 WSL 日志（首次请先执行 tools\build-linux.ps1 -Command deps -Arch arm64 检查依赖）。') }
    $desktop = Join-Path $script:RepoRoot 'dist-linux\lanpipe-arm64'
    if (-not (Test-Path -LiteralPath $desktop)) { throw ('WSL 构建结束，但未找到 Linux ARM64 桌面二进制：' + $desktop) }
    Publish-Artifact $desktop ('LanPipe_' + $version + '_aarch64-linux') | Out-Null
}
# ------------------------------------------------------------------ android
function Get-SortableVersion([string]$name) {
    $version = New-Object System.Version(0, 0, 0)
    if ([System.Version]::TryParse($name, [ref]$version)) { return $version }
    return (New-Object System.Version(0, 0, 0))
}
function Initialize-AndroidEnv {
    $sdk = $null
    foreach ($candidate in @($env:ANDROID_HOME, $env:ANDROID_SDK_ROOT, 'F:\Android\android-sdk', (Join-Path $env:LOCALAPPDATA 'Android\Sdk'))) {
        if ($candidate -and (Test-Path -LiteralPath (Join-Path $candidate 'platform-tools'))) { $sdk = $candidate; break }
    }
    if (-not $sdk) {
        throw '未找到 Android SDK：请安装 Android SDK，或设置 ANDROID_HOME（默认查找 F:\Android\android-sdk）。'
    }
    $env:ANDROID_HOME = $sdk
    $env:ANDROID_SDK_ROOT = $sdk
    Write-Detail ('Android SDK：' + $sdk)
    $ndk = $null
    foreach ($candidate in @($env:NDK_HOME, (Join-Path $sdk 'ndk\30.0.14904198'))) {
        if ($candidate -and (Test-Path -LiteralPath (Join-Path $candidate 'source.properties'))) { $ndk = $candidate; break }
    }
    if (-not $ndk) {
        $ndkRoot = Join-Path $sdk 'ndk'
        if (Test-Path -LiteralPath $ndkRoot) {
            $best = Get-ChildItem -LiteralPath $ndkRoot -Directory -ErrorAction SilentlyContinue |
                Sort-Object { Get-SortableVersion $_.Name } -Descending | Select-Object -First 1
            if ($best) { $ndk = $best.FullName }
        }
    }
    if (-not $ndk) {
        throw ('未找到 Android NDK：请安装 NDK，或设置 NDK_HOME（默认查找 ' + (Join-Path $sdk 'ndk\30.0.14904198') + '）。')
    }
    $env:NDK_HOME = $ndk
    Write-Detail ('Android NDK：' + $ndk)
    $javaHome = $null
    foreach ($candidate in @($env:JAVA_HOME, 'C:\Program Files\Java\jdk-17')) {
        if ($candidate -and (Test-Path -LiteralPath (Join-Path $candidate 'bin\java.exe'))) { $javaHome = $candidate; break }
    }
    if (-not $javaHome) {
        throw '未找到 JDK 17：请安装 JDK 17 并设置 JAVA_HOME（默认查找 C:\Program Files\Java\jdk-17）。'
    }
    $env:JAVA_HOME = $javaHome
    Add-ToPath (Join-Path $javaHome 'bin')
    Write-Detail ('JAVA_HOME：' + $javaHome)
    $buildRoot = $script:CacheRoot
    if (-not (Test-Path -LiteralPath $buildRoot)) {
        try { New-Item -ItemType Directory -Force -Path $buildRoot | Out-Null }
        catch { throw ('无法创建构建缓存目录：' + $buildRoot + '（' + $_.Exception.Message + '）') }
    }
    foreach ($entry in @(
            @('CARGO_HOME', 'cargo-home'),
            @('GRADLE_USER_HOME', 'gradle-home'),
            @('ANDROID_USER_HOME', 'android-home'),
            @('TEMP', 'tmp'),
            @('TMP', 'tmp'))) {
        $dir = Join-Path $buildRoot $entry[1]
        if (-not (Test-Path -LiteralPath $dir)) { New-Item -ItemType Directory -Force -Path $dir | Out-Null }
        Set-Item -Path ('Env:' + $entry[0]) -Value $dir
    }
    Write-Detail ('共享构建缓存：' + $buildRoot)
    $buildToolsRoot = Join-Path $sdk 'build-tools'
    if (-not (Test-Path -LiteralPath $buildToolsRoot)) { throw ('未找到 Android build-tools 目录：' + $buildToolsRoot) }
    $buildTools = $null
    $candidates = Get-ChildItem -LiteralPath $buildToolsRoot -Directory -ErrorAction SilentlyContinue |
        Sort-Object { Get-SortableVersion $_.Name } -Descending
    foreach ($candidateDir in $candidates) {
        $zipalign = Join-Path $candidateDir.FullName 'zipalign.exe'
        $apksigner = Join-Path $candidateDir.FullName 'apksigner.bat'
        if ((Test-Path -LiteralPath $zipalign) -and (Test-Path -LiteralPath $apksigner)) {
            $buildTools = $candidateDir.FullName
            break
        }
    }
    if (-not $buildTools) {
        throw ('未找到可用的 Android build-tools（需要 zipalign.exe 与 apksigner.bat）：' + $buildToolsRoot)
    }
    Write-Detail ('build-tools：' + $buildTools)
    $keystore = Join-Path $env:USERPROFILE '.android\debug.keystore'
    if (-not (Test-Path -LiteralPath $keystore)) {
        throw ('未找到 Android debug keystore：' + $keystore + '。请先用 Android Studio 生成，或检查 %USERPROFILE% 是否正确。')
    }
    return [pscustomobject]@{
        Sdk        = $sdk
        Ndk        = $ndk
        JavaHome   = $javaHome
        BuildTools = $buildTools
        ZipAlign   = (Join-Path $buildTools 'zipalign.exe')
        ApkSigner  = (Join-Path $buildTools 'apksigner.bat')
        Keystore   = $keystore
    }
}
function Test-ApkAbi([string]$apkPath, [string]$abi) {
    try {
        Add-Type -AssemblyName System.IO.Compression.FileSystem -ErrorAction SilentlyContinue
        $zip = [System.IO.Compression.ZipFile]::OpenRead($apkPath)
        try {
            # Rust 目标名 → APK 内 ABI 目录（arm64-v8a / x86_64）
            $abiDir = switch ($abi) {
                'aarch64' { 'arm64-v8a' }
                'arm64'   { 'arm64-v8a' }
                'armv7'   { 'armeabi-v7a' }
                'i686'    { 'x86' }
                default   { $abi }
            }
            $prefix = 'lib/' + $abiDir + '/'
            foreach ($entry in $zip.Entries) {
                if ($entry.FullName.StartsWith($prefix)) { return $true }
            }
            return $false
        } finally {
            $zip.Dispose()
        }
    } catch {
        return $false
    }
}
function Find-AndroidApk([string]$mode, [string]$abi) {
    $outputRoot = Join-Path $script:RepoRoot 'apps\desktop\src-tauri\gen\android\app\build\outputs\apk'
    if (-not (Test-Path -LiteralPath $outputRoot)) { return $null }
    $files = @(Get-ChildItem -LiteralPath $outputRoot -Recurse -File -Filter '*.apk' -ErrorAction SilentlyContinue)
    if ($files.Count -eq 0) { return $null }
    $matched = @()
    if ($mode -eq 'release') {
        $matched = @($files | Where-Object { $_.FullName -match '(?i)release' })
    } else {
        $matched = @($files | Where-Object { $_.FullName -match '(?i)debug' })
    }
    if ($matched.Count -eq 0) { $matched = $files }
    $byTime = @($matched | Sort-Object LastWriteTime -Descending)
    foreach ($candidate in $byTime) {
        if (Test-ApkAbi $candidate.FullName $abi) { return $candidate }
    }
    return $null
}
# 每次 Android 构建前先清掉 Gradle 中间产物、APK 输出与 jniLibs（旧 .so 会阻塞增量构建，
# 导致改了 Rust 代码却打包旧库）；Cargo 编译缓存（target\Android_*_target\）与
# Gradle/Cargo 用户缓存（target\cache\）保留，因此清理后重建仍然很快。
function Reset-AndroidBuildProducts {
    $outputs = @(
        'apps\desktop\src-tauri\gen\android\app\build',
        'apps\desktop\src-tauri\gen\android\build',
        'apps\desktop\src-tauri\gen\android\.gradle',
        'apps\desktop\src-tauri\gen\android\.kotlin',
        'apps\desktop\src-tauri\gen\android\buildSrc\build',
        'apps\desktop\src-tauri\gen\android\buildSrc\.gradle',
        'apps\desktop\src-tauri\gen\android\app\src\main\jniLibs'
    )
    $count = 0
    foreach ($rel in $outputs) {
        $p = Join-Path $script:RepoRoot $rel
        if (Test-Path -LiteralPath $p) {
            Remove-PathWithRetry $p $rel
            $count++
        }
    }
    if ($count -gt 0) { Write-Detail ('已清理 Android 增量产物 ' + $count + ' 项（保留编译缓存）') }
}
function Build-Android([string]$mode, [string]$Abi = 'aarch64') {
    Initialize-Toolchain
    $version = Get-ProjectVersion
    $isRelease = ($mode -eq 'release')
    $abiLabel = if ($Abi -eq 'x86_64') { 'x86_64' } else { 'arm64' }
    $android = Initialize-AndroidEnv
    Write-Title ('构建 Android ' + $mode + ' APK（' + $Abi + '）')
    Ensure-Frontend
    $platformName = if ($Abi -eq 'x86_64') { 'Android_x86_64' } else { 'Android_arm64' }
    $targetDir = Get-PlatformTargetDir $platformName
    $env:CARGO_TARGET_DIR = $targetDir
    Write-Detail ('编译缓存：' + $targetDir)
    Reset-AndroidBuildProducts
    $tauri = Ensure-TauriCli
    $nativeArgs = @('android', 'build', '--apk', '--target', $Abi)
    if (-not $isRelease) { $nativeArgs += '--debug' }
    Invoke-Native $tauri $nativeArgs ('tauri android build ' + $mode + ' ' + $Abi) $script:RepoRoot -AllowFailure
    $buildCode = $script:LastExitCode
    $apk = Find-AndroidApk $mode $Abi
    if (-not $apk) {
        if ($buildCode -ne 0) {
            throw ('tauri android build ' + $mode + ' 失败（退出码 ' + $buildCode + '），且未找到 ' + $Abi + ' 的 APK 产物，请查看上方日志。')
        }
        throw ('tauri android build ' + $mode + ' 已结束，但未找到 ' + $Abi + ' 的 APK 产物（gen\android\app\build\outputs\apk）。')
    }
    if ($buildCode -ne 0) {
        Write-Notice ('tauri android build 退出码为 ' + $buildCode + '，但已找到 APK，继续执行对齐与签名。')
    }
    Write-Detail ('源 APK：' + $apk.FullName)
    Write-Title 'zipalign + apksigner 签名'
    $tmpDir = Get-BuildCacheDir 'tmp\apk'
    $outName = 'LanPipe_' + $version + '_' + $abiLabel + '-android' + $(if ($isRelease) { '.apk' } else { '-debug.apk' })
    $aligned = Join-Path $tmpDir ('aligned-' + $outName)
    Invoke-Native $android.ZipAlign @('-p', '-f', '4', $apk.FullName, $aligned) 'zipalign（APK 对齐）' $script:RepoRoot
    $dest = Join-Path (Get-ArtifactsDir) $outName
    Invoke-Native $android.ApkSigner @(
        'sign',
        '--ks', $android.Keystore,
        '--ks-key-alias', 'androiddebugkey',
        '--ks-pass', 'pass:android',
        '--key-pass', 'pass:android',
        '--v4-signing-enabled', 'false','--out', $dest,
        $aligned
    ) 'apksigner（APK 签名）' $script:RepoRoot
    Remove-Item -LiteralPath $aligned -Force -ErrorAction SilentlyContinue
    if (-not (Test-Path -LiteralPath $dest)) { throw ('APK 签名失败，未生成产物：' + $dest) }
    Invoke-Native $android.ApkSigner @('verify', '--print-certs', $dest) 'apksigner verify（校验签名）' $script:RepoRoot
    $size = (Get-Item -LiteralPath $dest).Length
    Write-Host ('[产物] ' + $outName) -ForegroundColor White
    Write-Host ('       大小：{0:N0} 字节（{1}）' -f $size, (Format-Size $size)) -ForegroundColor Gray
    Write-Host ('       SHA256：' + (Get-Sha256 $dest)) -ForegroundColor Yellow
    if ($isRelease) {
        Write-Notice 'release APK 使用 debug keystore 签名，仅供安装测试，不可用于应用商店发布。'
    }
}
# ------------------------------------------------------------------ 步骤汇总
function Invoke-BuildStep([string]$name, [scriptblock]$action) {
    $started = Get-Date
    try {
        & $action
        $script:Steps.Add([pscustomobject]@{ Name = $name; Ok = $true; Seconds = ((Get-Date) - $started).TotalSeconds }) | Out-Null
    } catch {
        $script:Steps.Add([pscustomobject]@{ Name = $name; Ok = $false; Seconds = ((Get-Date) - $started).TotalSeconds }) | Out-Null
        Write-Fail ('步骤「' + $name + '」失败：' + $_.Exception.Message)
        throw
    }
}
function Show-Summary {
    Write-Host ''
    Write-Host '================ 构建汇总 ================' -ForegroundColor Green
    foreach ($step in $script:Steps) {
        $state = if ($step.Ok) { '成功' } else { '失败' }
        Write-Host ('  {0,-16} {1}  {2,8}' -f $step.Name, $state, ('{0:N1}s' -f $step.Seconds))
    }
    $artifactsDir = Resolve-RepoPath $script:OutDirName
    Write-Host ('产物目录：' + $artifactsDir) -ForegroundColor Green
    if (Test-Path -LiteralPath $artifactsDir) {
        foreach ($file in @(Get-ChildItem -LiteralPath $artifactsDir -File -ErrorAction SilentlyContinue | Sort-Object Name)) {
            Write-Host ('  {0}  {1}' -f $file.Name, (Format-Size $file.Length)) -ForegroundColor White
        }
    }
    Write-Ok ('总耗时 ' + (Format-Elapsed ((Get-Date) - $script:ScriptStart)))
}
# ------------------------------------------------------------------ 菜单
function Show-Help {
    Write-Host ''
    Write-Host '============================================================' -ForegroundColor Green
    Write-Host '  LanPipe 一键构建工具' -ForegroundColor Green
    Write-Host ('  仓库：' + $script:RepoRoot) -ForegroundColor Green
    Write-Host '============================================================' -ForegroundColor Green
    Write-Host ''
    Write-Host '用法：build.bat <命令> [选项]' -ForegroundColor White
    Write-Host ''
    Write-Host '命令（大小写不敏感）：' -ForegroundColor Cyan
    Write-Host '  clean            清理构建产物与旧缓存，并清空 artifacts\ 下的旧产物（保留目录本身）'
    Write-Host '                   默认保留 target\ 下的各平台编译缓存；加 -All 连编译缓存一起清理'
    Write-Host '  windows          构建 Windows x64 独立 exe'
    Write-Host '  windows-arm64    构建 Windows ARM64 独立 exe（需 VS C++ ARM64 生成工具 + Clang）'
    Write-Host '  linux            构建 Linux x64 静态 CLI + 桌面二进制（桌面需 WSL）'
    Write-Host '  linux-arm64      构建 Linux ARM64 静态 CLI + 桌面二进制（桌面需 WSL + arm64 交叉工具链）'
    Write-Host '  android-debug    构建 Android arm64 debug APK（签名）'
    Write-Host '  android-release  构建 Android arm64 release APK（debug keystore 签名，仅供测试）'
    Write-Host '  android-x86-debug    构建 Android x86_64 debug APK（签名）'
    Write-Host '  android-x86-release  构建 Android x86_64 release APK（debug keystore 签名，仅供测试）'
    Write-Host '  msi              构建 MSI 安装包，并生成 .msi.sig 与 latest.json'
    Write-Host '  all              依次执行 windows、msi、linux、android-debug、android-release'
    Write-Host ''
    Write-Host '选项：' -ForegroundColor Cyan
    Write-Host '  -SkipFrontend    跳过前端构建（要求 dist\ 已是最新）'
    Write-Host '  -ForceFrontend   强制重新构建前端（默认在前端源码未变更时自动跳过）'
    Write-Host '  -Version <ver>   仅用于核对版本（实际以 tauri.conf.json 为准）'
    Write-Host '  -Url <url>       写入 latest.json 的 MSI 下载地址'
    Write-Host '  -Notes <text>    latest.json 的更新说明'
    Write-Host '  -Clean           构建前先执行一次 clean'
    Write-Host '  -All             仅配合 clean 使用：连各平台编译缓存（target\）一起清理'
    Write-Host '  -Bundles <list>  兼容旧用法：msi,exe,linux,android,portable 或 all'
    Write-Host ''
    Write-Host '示例：' -ForegroundColor Cyan
    Write-Host '  build.bat                     打印本菜单'
    Write-Host '  build.bat windows             只构建 Windows exe'
    Write-Host '  build.bat all                 全量构建（失败即停）'
    Write-Host '  build.bat msi -Notes "修复若干问题"'
    Write-Host ''
    Write-Host '产物（artifacts\）：' -ForegroundColor Cyan
    Write-Host '  LanPipe_<version>_x64-windows.exe、LanPipe_<version>_arm64-windows.exe'
    Write-Host '  LanPipe_<version>_x64_zh-CN.msi（+ .msi.sig、latest.json）'
    Write-Host '  LanPipe_<version>_x86_64-linux、lanpipe-cli_<version>_x86_64-linux'
    Write-Host '  LanPipe_<version>_aarch64-linux、lanpipe-cli_<version>_aarch64-linux'
    Write-Host '  LanPipe_<version>_arm64-android[-debug].apk、LanPipe_<version>_x86_64-android[-debug].apk'
    Write-Host ''
    Write-Host '缓存（全部在项目目录内，与编译同盘）：' -ForegroundColor Cyan
    Write-Host '  target\Windows_x86_64_target\、target\Windows_arm64_target\'
    Write-Host '  target\Linux_x86_64_target\、target\Linux_arm64_target\'
    Write-Host '  target\Android_arm64_target\、target\Android_x86_64_target\'
    Write-Host '  target\cache\（Android 的 Cargo/Gradle/SDK 用户目录、临时文件）'
    Write-Host '  clean 默认只清产物，保留上述编译缓存；clean -All 删除整个 target\。'
    Write-Host ''
    Write-Host '环境：Node.js 18+、Rust（cargo）、Windows PowerShell 5.1；Android 命令还需要' -ForegroundColor DarkGray
    Write-Host 'Android SDK/NDK、JDK 17（脚本会自动设置环境变量）。Linux 桌面构建需要 WSL。' -ForegroundColor DarkGray
    Write-Host 'Windows ARM64 额外需要 VS 的“MSVC v143 C++ ARM64/ARM64EC 生成工具”与 Clang（LLVM 或 Android NDK 自带的 clang 均可）；' -ForegroundColor DarkGray
    Write-Host 'Linux ARM64 桌面交叉需要 arm64 交叉工具链（tools\build-linux.ps1 -Command deps -Arch arm64）。' -ForegroundColor DarkGray
}
# ------------------------------------------------------------------ 旧 -Bundles 兼容
function Invoke-LegacyBundles {
    $wanted = New-Object 'System.Collections.Generic.List[string]'
    $valid = @('msi', 'exe', 'linux', 'android', 'portable', 'exe-arm64', 'linux-arm64', 'android-x86')
    foreach ($entry in $Bundles) {
        foreach ($piece in ($entry -split '[,;\s]+')) {
            $name = $piece.Trim().ToLowerInvariant()
            if ($name -eq '') { continue }
            if ($name -eq 'all') {
                foreach ($item in $valid) { if (-not $wanted.Contains($item)) { $wanted.Add($item) } }
                continue
            }
            if ($valid -notcontains $name) {
                throw ('未知的 -Bundles 取值：' + $piece + '（可选：' + ($valid -join '、') + '，或 all）')
            }
            if (-not $wanted.Contains($name)) { $wanted.Add($name) }
        }
    }
    if ($wanted.Count -eq 0) { throw '请至少指定一种产物类型，例如 -Bundles msi,exe' }
    Write-Notice ('使用兼容模式 -Bundles：' + ($wanted -join ', '))
    if ($Clean) { Invoke-Clean -IncludeCache:$All }
    if ($wanted.Contains('exe')) { Build-Windows }
    if ($wanted.Contains('exe-arm64')) { Build-WindowsArm64 }
    if ($wanted.Contains('msi')) { Build-Msi }
    if ($wanted.Contains('linux')) { Build-Linux }
    if ($wanted.Contains('linux-arm64')) { Build-LinuxArm64 }
    if ($wanted.Contains('android')) { Build-Android 'debug' }
    if ($wanted.Contains('android-x86')) { Build-Android 'debug' 'x86_64' }
    if ($wanted.Contains('portable')) { Write-Notice 'portable 便携版 zip 已不在一键命令中，请改用 tools\make-portable.ps1。' }
}
# ------------------------------------------------------------------ 主分派
try {
    $cmd = ''
    if ($Command) { $cmd = $Command.Trim().ToLowerInvariant() }
    if ($Help -or ($cmd -eq '' -and $Bundles.Count -eq 0 -and -not $Clean)) {
        Show-Help
        exit 0
    }
    if ($cmd -eq '' -and $Bundles.Count -gt 0) {
        Invoke-LegacyBundles
        exit 0
    }
    if ($cmd -eq '' -and $Clean) {
        Invoke-Clean -IncludeCache:$All
        exit 0
    }
    if ($Clean -and $cmd -ne 'clean') { Invoke-Clean -IncludeCache:$All }
    switch ($cmd) {
        'clean' {
            Invoke-Clean -IncludeCache:$All
        }
        'windows' {
            Invoke-BuildStep 'windows' { Build-Windows }
            Show-Summary
        }
        'windows-arm64' {
            Invoke-BuildStep 'windows-arm64' { Build-WindowsArm64 }
            Show-Summary
        }
        'msi' {
            Invoke-BuildStep 'msi' { Build-Msi }
            Show-Summary
        }
        'linux' {
            Invoke-BuildStep 'linux' { Build-Linux }
            Show-Summary
        }
        'linux-arm64' {
            Invoke-BuildStep 'linux-arm64' { Build-LinuxArm64 }
            Show-Summary
        }
        'android-debug' {
            Invoke-BuildStep 'android-debug' { Build-Android 'debug' }
            Show-Summary
        }
        'android-release' {
            Invoke-BuildStep 'android-release' { Build-Android 'release' }
            Show-Summary
        }
        'android-x86-debug' {
            Invoke-BuildStep 'android-x86-debug' { Build-Android 'debug' 'x86_64' }
            Show-Summary
        }
        'android-x86-release' {
            Invoke-BuildStep 'android-x86-release' { Build-Android 'release' 'x86_64' }
            Show-Summary
        }
        'all' {
            Write-Title '全量构建：windows -> msi -> linux -> android-debug -> android-release'
            Invoke-BuildStep 'windows' { Build-Windows }
            Invoke-BuildStep 'msi' { Build-Msi }
            Invoke-BuildStep 'linux' { Build-Linux }
            Invoke-BuildStep 'android-debug' { Build-Android 'debug' }
            Invoke-BuildStep 'android-release' { Build-Android 'release' }
            Show-Summary
        }
        'help' {
            Show-Help
            exit 0
        }
        default {
            Write-Fail ('未知命令：' + $Command)
            Show-Help
            exit 2
        }
    }
} catch {
    Write-Fail $_.Exception.Message
    exit 1
}
exit 0
