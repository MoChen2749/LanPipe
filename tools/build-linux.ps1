<#
.SYNOPSIS
    LanPipe Linux 构建辅助脚本（x64 / arm64）。

.DESCRIPTION
    cli     在 Windows 上用 rust-lld + musl 交叉编译静态 Linux CLI（不需要 WSL）。
    desktop 在 WSL 中构建 Linux 桌面二进制（需要已安装 WSL 发行版；arm64 为交叉编译，需要 arm64 工具链）。
    bundle  先 cli 再 desktop。
    deps    在 WSL 中检查构建依赖（-Arch arm64 检查 arm64 交叉依赖）。

    参数：
        -Arch x64     目标架构 x64（默认）或 arm64
        -Distro <名>  指定 WSL 发行版（默认自动选择 Ubuntu/lanpipe）

    产物（dist-linux\）：
        x64   : lanpipe-cli、lanpipe
        arm64 : lanpipe-cli-arm64、lanpipe-arm64

    编译缓存（与 Windows 构建统一在项目 target\ 下；WSL 内直接读写该目录）：
        x64   : target\Linux_x86_64_target\（CLI 交叉与 WSL 桌面共用）
        arm64 : target\Linux_arm64_target\
        共享缓存：target\cache\（WSL 构建脚本等临时文件）

    退出码约定：
        0  成功
        1  构建失败
        3  WSL 不可用（未安装 wsl.exe，或没有可用的 Ubuntu/lanpipe 发行版）

    本文件为 ANSI（GBK/CP936）编码 + CRLF；修改时请保持 ANSI（不要转成 UTF-8，尤其不要加 BOM），
    否则 Windows PowerShell 5.1 会把中文按 ANSI 解析而报错。
#>
[CmdletBinding()]
param(
    [ValidateSet('cli', 'desktop', 'bundle', 'deps')]
    [string]$Command = 'cli',

    [ValidateSet('x64', 'arm64')]
    [string]$Arch = 'x64',

    [string]$Distro = ''
)

$ErrorActionPreference = 'Continue'
try { [Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false) } catch { }
$OutputEncoding = New-Object System.Text.UTF8Encoding($false)

$script:Root = Split-Path -Parent $PSScriptRoot
$script:WslSourceDir = '/root/lanpipe-src'
$script:WslOutDir = '/root/lanpipe-dist'
$script:HostTriple = ''
$script:RustcExe = ''
$script:CargoExe = ''
$script:RustupExe = ''
$script:WslExe = ''

$script:ArchName = $Arch.Trim().ToLowerInvariant()
if ($script:ArchName -eq 'arm64') {
    $script:OutSuffix = '-arm64'
    $script:ExpectedMachine = 0xB7
    $script:ExpectedMachineName = 'AArch64'
    $script:CliTarget = 'aarch64-unknown-linux-musl'
    $script:LinkerEnv = 'CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER'
    $script:WslArchPrefix = 'ARCH=arm64 '
    $script:ElfArchName = 'aarch64'
    $script:PlatformTargetName = 'Linux_arm64'
} else {
    $script:OutSuffix = ''
    $script:ExpectedMachine = 0x3E
    $script:ExpectedMachineName = 'x86-64'
    $script:CliTarget = 'x86_64-unknown-linux-musl'
    $script:LinkerEnv = 'CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER'
    $script:WslArchPrefix = ''
    $script:ElfArchName = 'x86-64'
    $script:PlatformTargetName = 'Linux_x86_64'
}
$script:TargetRoot = Join-Path $script:Root 'target'
$script:CacheRoot = Join-Path $script:TargetRoot 'cache'
$script:TargetDir = Join-Path $script:TargetRoot ($script:PlatformTargetName + '_target')

function Write-Title([string]$text) {
    Write-Host ''
    Write-Host ('==> ' + $text) -ForegroundColor Cyan
}
function Write-Detail([string]$text) { Write-Host ('    ' + $text) -ForegroundColor Gray }
function Write-Ok([string]$text) { Write-Host ('[完成] ' + $text) -ForegroundColor Green }
function Write-Notice([string]$text) { Write-Host ('[提示] ' + $text) -ForegroundColor Yellow }

function Format-Size([long]$bytes) {
    if ($bytes -ge 1MB) { return ('{0:N2} MB' -f ($bytes / 1MB)) }
    if ($bytes -ge 1KB) { return ('{0:N1} KB' -f ($bytes / 1KB)) }
    return ('{0} B' -f $bytes)
}

function Resolve-Tool([string]$name, [string]$friendly, [string[]]$candidates) {
    $cmd = Get-Command $name -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($cmd) { return $cmd.Source }
    foreach ($candidate in $candidates) {
        if ($candidate -and (Test-Path -LiteralPath $candidate)) { return $candidate }
    }
    throw ('未找到 ' + $friendly + '（' + $name + '）。请安装 Rust 工具链后重试。')
}

function Initialize-Toolchain {
    if ($script:RustcExe) { return }
    $cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
    $script:CargoExe = Resolve-Tool 'cargo.exe' 'cargo' @((Join-Path $cargoBin 'cargo.exe'))
    $script:RustcExe = Resolve-Tool 'rustc.exe' 'rustc' @((Join-Path $cargoBin 'rustc.exe'))
    $script:RustupExe = Resolve-Tool 'rustup.exe' 'rustup' @((Join-Path $cargoBin 'rustup.exe'))
    # Cargo 的 crate 索引/源码缓存统一到项目 target\cache\cargo-home（与 package.ps1 一致）
    $cargoHome = Join-Path $script:CacheRoot 'cargo-home'
    if (-not (Test-Path -LiteralPath $cargoHome)) { New-Item -ItemType Directory -Force -Path $cargoHome | Out-Null }
    $env:CARGO_HOME = $cargoHome
    Write-Detail ('Cargo 缓存：' + $cargoHome)

    $versionInfo = & $script:RustcExe -vV 2>&1
    $hostLine = @($versionInfo | Where-Object { $_ -match '^host:\s*(\S+)' }) | Select-Object -First 1
    if (-not $hostLine) { throw '无法从 rustc -vV 解析 host triple。' }
    $script:HostTriple = ([regex]::Match([string]$hostLine, '^host:\s*(\S+)')).Groups[1].Value
    Write-Detail ('rustc host：' + $script:HostTriple)
}

function Get-Sysroot {
    $sysroot = (& $script:RustcExe --print sysroot 2>&1 | Out-String).Trim()
    if (-not $sysroot) { throw '无法获取 rustc sysroot。' }
    return $sysroot
}

function Test-RustTarget([string]$target) {
    $libDir = Join-Path (Get-Sysroot) ('lib\rustlib\' + $target + '\lib')
    if (-not (Test-Path -LiteralPath $libDir)) { return $false }
    $std = Get-ChildItem -LiteralPath $libDir -Filter 'libstd*.rlib' -File -ErrorAction SilentlyContinue | Select-Object -First 1
    return ($null -ne $std)
}

function Ensure-RustTarget([string]$target) {
    if (Test-RustTarget $target) { return }
    Write-Notice ('rustup 未安装 target ' + $target + '，尝试自动安装 ...')
    & $script:RustupExe target add $target
    if ($LASTEXITCODE -ne 0 -or -not (Test-RustTarget $target)) {
        throw ('缺少 Rust target ' + $target + '：请执行 `rustup target add ' + $target + '` 后重试（网络受限时可设置 RUSTUP_DIST_SERVER 使用镜像）。')
    }
}

function Assert-ElfMachine([string]$path) {
    $bytes = [System.IO.File]::ReadAllBytes($path)
    if ($bytes.Length -lt 20 -or $bytes[0] -ne 0x7F -or $bytes[1] -ne 0x45 -or $bytes[2] -ne 0x4C -or $bytes[3] -ne 0x46) {
        throw ('产物不是 ELF 文件：' + $path)
    }
    $machine = [int]$bytes[18] + ([int]$bytes[19] * 256)
    if ($machine -ne $script:ExpectedMachine) {
        throw ('产物架构不符：期望 ' + $script:ExpectedMachineName + '（e_machine=0x' + $script:ExpectedMachine.ToString('X2') + '），实际 e_machine=0x' + $machine.ToString('X2') + '：' + $path)
    }
}

function Build-Cli {
    Initialize-Toolchain
    $target = $script:CliTarget
    Write-Title ('交叉编译 Linux 静态 CLI（' + $target + '，ARCH=' + $script:ArchName + '）')

    Ensure-RustTarget $target

    $sysroot = Get-Sysroot
    $lld = Join-Path $sysroot ('lib\rustlib\' + $script:HostTriple + '\bin\rust-lld.exe')
    if (-not (Test-Path -LiteralPath $lld)) {
        throw ('未找到 rust-lld：' + $lld + '。请确认 Rust stable 工具链完整（rustup component add llvm-tools）。')
    }
    Write-Detail ('rust-lld：' + $lld)

    $savedLinker = [Environment]::GetEnvironmentVariable($script:LinkerEnv)
    $savedRustFlags = $env:RUSTFLAGS
    $savedTargetDir = $env:CARGO_TARGET_DIR
    try {
        Set-Item -Path ('Env:' + $script:LinkerEnv) -Value $lld
        $env:RUSTFLAGS = '-C link-self-contained=yes -C linker-flavor=ld.lld'
        $env:CARGO_TARGET_DIR = $script:TargetDir
        Write-Detail ('编译缓存：' + $script:TargetDir)
        & $script:CargoExe build -p lanpipe-cli --release --target $target
        $code = $LASTEXITCODE
    } finally {
        if ($null -eq $savedLinker) {
            Remove-Item -Path ('Env:' + $script:LinkerEnv) -ErrorAction SilentlyContinue
        } else {
            Set-Item -Path ('Env:' + $script:LinkerEnv) -Value $savedLinker
        }
        $env:RUSTFLAGS = $savedRustFlags
        $env:CARGO_TARGET_DIR = $savedTargetDir
    }
    if ($code -ne 0) { throw ('cargo build --target ' + $target + ' 失败（退出码 ' + $code + '）。') }

    $binary = Join-Path $script:TargetDir ($target + '\release\lanpipe-cli')
    if (-not (Test-Path -LiteralPath $binary)) { throw ('未找到交叉编译产物：' + $binary) }
    Assert-ElfMachine $binary

    $outDir = Join-Path $script:Root 'dist-linux'
    if (-not (Test-Path -LiteralPath $outDir)) { New-Item -ItemType Directory -Force -Path $outDir | Out-Null }
    $outName = 'lanpipe-cli' + $script:OutSuffix
    $dest = Join-Path $outDir $outName
    Copy-Item -LiteralPath $binary -Destination $dest -Force
    $size = (Get-Item -LiteralPath $dest).Length
    $sha = (Get-FileHash -LiteralPath $dest -Algorithm SHA256).Hash.ToLowerInvariant()
    Write-Host ('[产物] dist-linux\' + $outName) -ForegroundColor White
    Write-Host ('       大小：{0:N0} 字节（{1}）' -f $size, (Format-Size $size)) -ForegroundColor Gray
    Write-Host ('       SHA256：' + $sha) -ForegroundColor Yellow
}

function Get-WslDistro([string]$Preferred) {
    $script:WslExe = ''
    $wslCmd = Get-Command wsl.exe -ErrorAction SilentlyContinue | Select-Object -First 1
    if (-not $wslCmd) { return $null }
    $script:WslExe = $wslCmd.Source

    $raw = & $script:WslExe -l -q 2>$null
    $code = $LASTEXITCODE
    if ($null -eq $code) { $code = 0 }
    $names = @()
    if ($null -ne $raw) {
        $names = @(($raw | Out-String) -split "`r?`n" |
            ForEach-Object { ([string]$_).Replace([string][char]0, '').Trim() } |
            Where-Object { $_ -ne '' })
    }
    Write-Detail ('WSL 发行版：' + ($(if ($names.Count) { $names -join ', ' } else { '（无）' })))
    if ($code -ne 0 -or $names.Count -eq 0) { return $null }

    if ($Preferred) {
        if ($names -contains $Preferred) { return $Preferred }
        Write-Notice ('指定的 WSL 发行版不存在：' + $Preferred)
        return $null
    }
    foreach ($name in $names) {
        if ($name -match 'Ubuntu|lanpipe') { return $name }
    }
    Write-Notice '未找到 Ubuntu/lanpipe 发行版（docker-desktop 等发行版不能用于构建）。'
    return $null
}

function Assert-WslDistro {
    $distro = Get-WslDistro $Distro
    if (-not $distro) {
        Write-Host ''
        Write-Host '[跳过] WSL 不可用，无法构建 Linux 桌面二进制。' -ForegroundColor Yellow
        Write-Host '       安装方式：以管理员身份运行 `wsl --install -d Ubuntu`，重启后再试。' -ForegroundColor Yellow
        Write-Host '       Linux 静态 CLI 不依赖 WSL，可用 -Command cli 单独构建。' -ForegroundColor Yellow
        exit 3
    }
    Write-Detail ('使用 WSL 发行版：' + $distro)
    return $distro
}

function ConvertTo-WslPath([string]$windowsPath) {
    $full = [System.IO.Path]::GetFullPath($windowsPath)
    if ($full -match '^([A-Za-z]):\\(.*)$') {
        $drive = $matches[1].ToLowerInvariant()
        $rest = $matches[2].Replace('\', '/')
        return ('/mnt/' + $drive + '/' + $rest)
    }
    throw ('无法把 Windows 路径转换为 WSL 路径：' + $windowsPath)
}

function Invoke-InWsl([string]$distro, [string]$bashCommand) {
    $sourceWsl = ConvertTo-WslPath $script:Root
    $scriptBody = @'
set -euo pipefail
export PATH="/root/.cargo/bin:/usr/local/bin:$PATH"
SRC="__SRC__"
DST="__DST__"
OUT="__OUT__"
mkdir -p "$DST" "$OUT"
rsync -a --delete \
  --exclude target --exclude target-linux --exclude target-arm64 --exclude node_modules \
  --exclude dist-bin --exclude dist-linux --exclude artifacts \
  --exclude .git --exclude '*.log' \
  --exclude 'apps/desktop/src-tauri/gen/android' \
  "$SRC/" "$DST/"
cd "$DST"
if [ "${SKIP_FRONTEND:-0}" = "1" ]; then
  :
elif [ ! -d node_modules ] || [ package-lock.json -nt node_modules/.package-lock.json ]; then
  npm ci
fi
__COMMAND__
if [ -d dist-linux ]; then
  rsync -a dist-linux/ "$OUT/"
fi
'@
    $hostOutDir = Join-Path $script:Root 'dist-linux'
    if (-not (Test-Path -LiteralPath $hostOutDir)) {
        $null = New-Item -ItemType Directory -Force -Path $hostOutDir
    }
    $outWsl = ConvertTo-WslPath $hostOutDir

    $scriptBody = $scriptBody.Replace('__SRC__', $sourceWsl)
    $wslDstDir = $script:WslSourceDir + '-' + $script:ArchName
    $scriptBody = $scriptBody.Replace('__DST__', $wslDstDir)
    $scriptBody = $scriptBody.Replace('__OUT__', $outWsl)
    $scriptBody = $scriptBody.Replace('__COMMAND__', $bashCommand)
    $scriptBody = $scriptBody.Replace("`r`n", "`n")

    $tmpDir = Join-Path $script:CacheRoot 'tmp'
    if (-not (Test-Path -LiteralPath $tmpDir)) { New-Item -ItemType Directory -Force -Path $tmpDir | Out-Null }
    $shPath = Join-Path $tmpDir ('wsl-build-' + $script:ArchName + '.sh')
    [System.IO.File]::WriteAllText($shPath, $scriptBody, (New-Object System.Text.UTF8Encoding($false)))
    $shWsl = ConvertTo-WslPath $shPath

    Write-Detail ('WSL 源目录：' + $sourceWsl + ' -> ' + $wslDstDir)
    & $script:WslExe -d $distro -u root -- bash $shWsl
    $code = $LASTEXITCODE
    if ($null -eq $code) { $code = 0 }
    if ($code -ne 0) { throw ('WSL 构建失败（退出码 ' + $code + '），请查看上方日志。') }

    $outDir = Join-Path $script:Root 'dist-linux'
    if (-not (Test-Path -LiteralPath $outDir)) {
        New-Item -ItemType Directory -Force -Path $outDir | Out-Null
    }
}

function Build-Desktop {
    $distro = Assert-WslDistro
    Write-Title ('在 WSL（' + $distro + '）中构建 Linux 桌面二进制（ARCH=' + $script:ArchName + '）')
    $wslTargetDir = ConvertTo-WslPath $script:TargetDir
    $wslCargoHome = ConvertTo-WslPath (Join-Path $script:CacheRoot 'cargo-home')
    $skipFrontend = if (Test-Path -LiteralPath (Join-Path $script:Root 'dist\index.html')) { 'SKIP_FRONTEND=1 ' } else { '' }
    Write-Detail ('WSL 编译缓存：' + $wslTargetDir)
    Write-Detail ('WSL Cargo 缓存：' + $wslCargoHome)
    Invoke-InWsl $distro ($script:WslArchPrefix + 'CARGO_HOME="' + $wslCargoHome + '" CARGO_TARGET_DIR="' + $wslTargetDir + '" ' + $skipFrontend + 'bash tools/build-linux.sh desktop')
    $outName = 'lanpipe' + $script:OutSuffix
    $binary = Join-Path $script:Root ('dist-linux\' + $outName)
    if (-not (Test-Path -LiteralPath $binary)) {
        $hint = if ($script:ArchName -eq 'arm64') { '（arm64 交叉编译前先执行 tools\build-linux.ps1 -Command deps -Arch arm64 检查依赖）' } else { '' }
        throw ('WSL 构建结束，但未找到 Linux 桌面二进制：' + $binary + $hint)
    }
    Assert-ElfMachine $binary
    $size = (Get-Item -LiteralPath $binary).Length
    $sha = (Get-FileHash -LiteralPath $binary -Algorithm SHA256).Hash.ToLowerInvariant()
    Write-Host ('[产物] dist-linux\' + $outName) -ForegroundColor White
    Write-Host ('       大小：{0:N0} 字节（{1}）' -f $size, (Format-Size $size)) -ForegroundColor Gray
    Write-Host ('       SHA256：' + $sha) -ForegroundColor Yellow
}

function Install-WslDeps {
    $distro = Assert-WslDistro
    Write-Title ('在 WSL（' + $distro + '）中检查构建依赖（ARCH=' + $script:ArchName + '）')
    Invoke-InWsl $distro ($script:WslArchPrefix + 'bash tools/build-linux.sh deps')
}

try {
    switch ($Command.Trim().ToLowerInvariant()) {
        'cli' { Build-Cli }
        'desktop' { Build-Desktop }
        'bundle' {
            Build-Cli
            Build-Desktop
        }
        'deps' { Install-WslDeps }
        default { throw ('未知命令：' + $Command) }
    }
} catch {
    Write-Host ''
    Write-Host ('[失败] ' + $_.Exception.Message) -ForegroundColor Red
    exit 1
}

exit 0
