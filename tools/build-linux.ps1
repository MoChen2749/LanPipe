<#
.SYNOPSIS
    LanPipe Linux 构建辅助脚本。

.DESCRIPTION
    cli     在 Windows 上用 rust-lld + musl 交叉编译静态 Linux CLI（不需要 WSL）。
    desktop 在 WSL 中构建 Linux 桌面二进制（需要已安装 WSL 发行版）。
    bundle  先 cli 再 desktop。
    deps    在 WSL 中安装构建依赖。

    退出码约定：
        0  成功
        1  构建失败
        3  WSL 不可用（未安装 wsl.exe，或没有可用的 Ubuntu/lanpipe 发行版）

    本文件必须保存为 UTF-8 带 BOM，否则 Windows PowerShell 5.1 会把中文按 ANSI 解析。
#>
[CmdletBinding()]
param(
    [ValidateSet('cli', 'desktop', 'bundle', 'deps')]
    [string]$Command = 'cli',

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

    $versionInfo = & $script:RustcExe -vV 2>&1
    $hostLine = @($versionInfo | Where-Object { $_ -match '^host:\s*(\S+)' }) | Select-Object -First 1
    if (-not $hostLine) { throw '无法从 rustc -vV 解析 host triple。' }
    $script:HostTriple = ([regex]::Match([string]$hostLine, '^host:\s*(\S+)')).Groups[1].Value
    Write-Detail ('rustc host：' + $script:HostTriple)
}

function Build-Cli {
    Initialize-Toolchain
    $target = 'x86_64-unknown-linux-musl'
    Write-Title ('交叉编译 Linux 静态 CLI（' + $target + '）')

    $installed = @(& $script:RustupExe target list --installed 2>&1 | ForEach-Object { ([string]$_).Trim() })
    if ($installed -notcontains $target) {
        Write-Notice ('rustup 未安装 target ' + $target + '，尝试自动安装 ...')
        & $script:RustupExe target add $target
        if ($LASTEXITCODE -ne 0) { throw ('rustup target add ' + $target + ' 失败。') }
    }

    $sysroot = (& $script:RustcExe --print sysroot 2>&1 | Out-String).Trim()
    if (-not $sysroot) { throw '无法获取 rustc sysroot。' }
    $lld = Join-Path $sysroot ('lib\rustlib\' + $script:HostTriple + '\bin\rust-lld.exe')
    if (-not (Test-Path -LiteralPath $lld)) {
        throw ('未找到 rust-lld：' + $lld + '。请确认 Rust stable 工具链完整（rustup component add llvm-tools）。')
    }
    Write-Detail ('rust-lld：' + $lld)

    $savedLinker = $env:CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER
    $savedRustFlags = $env:RUSTFLAGS
    try {
        $env:CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER = $lld
        $env:RUSTFLAGS = '-C link-self-contained=yes -C linker-flavor=ld.lld'
        & $script:CargoExe build -p lanpipe-cli --release --target $target
        $code = $LASTEXITCODE
    } finally {
        $env:CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER = $savedLinker
        $env:RUSTFLAGS = $savedRustFlags
    }
    if ($code -ne 0) { throw ('cargo build --target ' + $target + ' 失败（退出码 ' + $code + '）。') }

    $binary = Join-Path $script:Root ('target\' + $target + '\release\lanpipe-cli')
    if (-not (Test-Path -LiteralPath $binary)) { throw ('未找到交叉编译产物：' + $binary) }
    $bytes = [System.IO.File]::ReadAllBytes($binary)
    if ($bytes.Length -lt 4 -or $bytes[0] -ne 0x7F -or $bytes[1] -ne 0x45 -or $bytes[2] -ne 0x4C -or $bytes[3] -ne 0x46) {
        throw ('产物不是 ELF 文件：' + $binary)
    }

    $outDir = Join-Path $script:Root 'dist-linux'
    if (-not (Test-Path -LiteralPath $outDir)) { New-Item -ItemType Directory -Force -Path $outDir | Out-Null }
    $dest = Join-Path $outDir 'lanpipe-cli'
    Copy-Item -LiteralPath $binary -Destination $dest -Force
    $size = (Get-Item -LiteralPath $dest).Length
    $sha = (Get-FileHash -LiteralPath $dest -Algorithm SHA256).Hash.ToLowerInvariant()
    Write-Host ('[产物] dist-linux\lanpipe-cli') -ForegroundColor White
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
  --exclude target --exclude target-linux --exclude node_modules \
  --exclude dist-bin --exclude dist-linux --exclude artifacts \
  --exclude .git --exclude '*.log' \
  "$SRC/" "$DST/"
cd "$DST"
if [ ! -d node_modules ] || [ package-lock.json -nt node_modules/.package-lock.json ]; then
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
    $scriptBody = $scriptBody.Replace('__DST__', $script:WslSourceDir)
    $scriptBody = $scriptBody.Replace('__OUT__', $outWsl)
    $scriptBody = $scriptBody.Replace('__COMMAND__', $bashCommand)
    $scriptBody = $scriptBody.Replace("`r`n", "`n")

    $targetDir = Join-Path $script:Root 'target'
    if (-not (Test-Path -LiteralPath $targetDir)) { New-Item -ItemType Directory -Force -Path $targetDir | Out-Null }
    $shPath = Join-Path $targetDir 'wsl-build.sh'
    [System.IO.File]::WriteAllText($shPath, $scriptBody, (New-Object System.Text.UTF8Encoding($false)))
    $shWsl = ConvertTo-WslPath $shPath

    Write-Detail ('WSL 源目录：' + $sourceWsl + ' -> ' + $script:WslSourceDir)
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
    Write-Title ('在 WSL（' + $distro + '）中构建 Linux 桌面二进制')
    Invoke-InWsl $distro 'bash tools/build-linux.sh desktop'
    $binary = Join-Path $script:Root 'dist-linux\lanpipe'
    if (-not (Test-Path -LiteralPath $binary)) {
        throw ('WSL 构建结束，但未找到 Linux 桌面二进制：' + $binary)
    }
    $size = (Get-Item -LiteralPath $binary).Length
    $sha = (Get-FileHash -LiteralPath $binary -Algorithm SHA256).Hash.ToLowerInvariant()
    Write-Host ('[产物] dist-linux\lanpipe') -ForegroundColor White
    Write-Host ('       大小：{0:N0} 字节（{1}）' -f $size, (Format-Size $size)) -ForegroundColor Gray
    Write-Host ('       SHA256：' + $sha) -ForegroundColor Yellow
}

function Install-WslDeps {
    $distro = Assert-WslDistro
    Write-Title ('在 WSL（' + $distro + '）中安装构建依赖')
    Invoke-InWsl $distro 'bash tools/build-linux.sh deps'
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
