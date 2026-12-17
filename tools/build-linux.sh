#!/usr/bin/env bash
# LanPipe Linux 构建脚本。可在原生 Linux、WSL、容器或 CI 中运行。
#
# 用法:
#   tools/build-linux.sh deps       检查构建依赖
#   tools/build-linux.sh cli        构建 CLI 二进制 -> dist-linux/
#   tools/build-linux.sh desktop    构建桌面程序（不含安装包）-> dist-linux/
#   tools/build-linux.sh bundle     构建 deb + AppImage -> dist-linux/
#   tools/build-linux.sh all        cli + bundle
#   tools/build-linux.sh clean      清理 dist-linux/
#
# 环境变量:
#   ARCH=x64|arm64    目标架构（默认 x64；arm64 产物带 -arm64 后缀）
#   SKIP_FRONTEND=1   跳过 npm 构建（dist/ 已存在时可用）
#   BUNDLES=deb       指定安装包类型（默认 deb,appimage）
#   CLI_TARGET=...    指定 CLI 的 Rust target（默认原生；CI 可设为 musl）
#   CARGO_TARGET_DIR  覆盖编译缓存目录（默认 target/Linux_x86_64_target 或 target/Linux_arm64_target）
#
# 架构说明:
#   x64   原生编译；产物 dist-linux/lanpipe-cli、dist-linux/lanpipe。
#   arm64 在 aarch64 主机上原生编译；在 x86_64 主机上桌面为交叉编译，需要
#         aarch64-linux-gnu-gcc 与 arm64 系统库（见 deps 提示），产物
#         dist-linux/lanpipe-cli-arm64、dist-linux/lanpipe-arm64。
#         x86_64 -> arm64 的静态 CLI 交叉需要 musl 交叉链接器；Windows 宿主机
#         上的 rust-lld 交叉由 tools/build-linux.ps1 处理。

set -Eeuo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

ARCH="${ARCH:-x64}"
HOST_ARCH="$(uname -m)"
OUT="$ROOT/dist-linux"
BUNDLES="${BUNDLES:-deb,appimage}"
SKIP_FRONTEND="${SKIP_FRONTEND:-0}"
CLI_TARGET="${CLI_TARGET:-}"

case "$ARCH" in
  x64 | amd64) ARCH="x64" ;;
  arm64 | aarch64) ARCH="arm64" ;;
  *)
    printf '不支持的 ARCH: %s（可选 x64、arm64）\n' "$ARCH" >&2
    exit 2
    ;;
esac

case "$HOST_ARCH" in
  x86_64 | amd64) HOST_ARCH="x64" ;;
  aarch64 | arm64) HOST_ARCH="arm64" ;;
  *) HOST_ARCH="other" ;;
esac

if [ "$ARCH" = "arm64" ]; then
  OUT_SUFFIX="-arm64"
else
  OUT_SUFFIX=""
fi
CROSS_ARM64=0
if [ "$ARCH" = "arm64" ] && [ "$HOST_ARCH" != "arm64" ]; then
  CROSS_ARM64=1
fi
ARM64_PC="/usr/lib/aarch64-linux-gnu/pkgconfig"

# 编译缓存统一放在项目 target/<平台>_target/ 下，与源码同盘；各平台/指令集互不干扰。
if [ "$ARCH" = "arm64" ]; then
  DEFAULT_TARGET_DIR="$ROOT/target/Linux_arm64_target"
else
  DEFAULT_TARGET_DIR="$ROOT/target/Linux_x86_64_target"
fi
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$DEFAULT_TARGET_DIR}"
TARGET_DIR="$CARGO_TARGET_DIR"
# Cargo 的 crate 索引/源码缓存同样统一到项目 target/cache/cargo-home；可用 CARGO_HOME 覆盖。
export CARGO_HOME="${CARGO_HOME:-$ROOT/target/cache/cargo-home}"
mkdir -p "$CARGO_HOME" 2>/dev/null || true

APT_DEPS=(
  build-essential curl wget file pkg-config
  libssl-dev libgtk-3-dev libwebkit2gtk-4.1-dev libjavascriptcoregtk-4.1-dev
  libsoup-3.0-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev patchelf
)
ARM64_APT_DEPS=(
  gcc-aarch64-linux-gnu g++-aarch64-linux-gnu pkg-config libc6-dev-arm64-cross
  libssl-dev:arm64 libgtk-3-dev:arm64 libwebkit2gtk-4.1-dev:arm64
  libjavascriptcoregtk-4.1-dev:arm64 libsoup-3.0-dev:arm64
  libayatana-appindicator3-dev:arm64 librsvg2-dev:arm64 libxdo-dev:arm64
)
ARM64_APT_DEPS_DEV=(
  libssl-dev:arm64 libgtk-3-dev:arm64 libwebkit2gtk-4.1-dev:arm64
  libjavascriptcoregtk-4.1-dev:arm64 libsoup-3.0-dev:arm64
  libayatana-appindicator3-dev:arm64 librsvg2-dev:arm64 libxdo-dev:arm64
)

say() { printf '\n== %s\n' "$*"; }
ok() { printf '  [OK] %s\n' "$*"; }
bad() { printf '  [MISSING] %s\n' "$*"; }
note() { printf '  %s\n' "$*"; }

need_cmd() {
  if ! command -v "$1" >/dev/null 2>&1; then
    bad "命令 $1"
    return 1
  fi
  ok "$1"
}

pkg_ok() {
  local found=0
  if [ "$CROSS_ARM64" = "1" ]; then
    if PKG_CONFIG_PATH="$ARM64_PC:/usr/share/pkgconfig" PKG_CONFIG_LIBDIR="$ARM64_PC" pkg-config --exists "$1" 2>/dev/null; then
      found=1
    fi
  elif pkg-config --exists "$1" 2>/dev/null; then
    found=1
  fi
  if [ "$found" = "1" ]; then
    if [ "$CROSS_ARM64" = "1" ]; then
      ok "$1 $(PKG_CONFIG_PATH="$ARM64_PC:/usr/share/pkgconfig" PKG_CONFIG_LIBDIR="$ARM64_PC" pkg-config --modversion "$1" 2>/dev/null)"
    else
      ok "$1 $(pkg-config --modversion "$1" 2>/dev/null)"
    fi
    return 0
  fi
  bad "$1"
  return 1
}

print_apt_hint() {
  if [ "$CROSS_ARM64" = "1" ]; then
    printf '\n  x86_64 上交叉构建 arm64 桌面端（Debian/Ubuntu）：\n'
    printf '    sudo dpkg --add-architecture arm64\n'
    printf '    # 确保 /etc/apt/sources.list.d 中 arm64 使用 ports.ubuntu.com（Architectures: arm64）\n'
    printf '    sudo apt-get update\n'
    printf '    sudo apt-get install -y gcc-aarch64-linux-gnu g++-aarch64-linux-gnu libc6-dev-arm64-cross %s\n' "${ARM64_APT_DEPS_DEV[*]}"
    printf '    rustup target add aarch64-unknown-linux-gnu\n'
    printf '  也可以直接在 aarch64 主机（如 CI 的 ubuntu-24.04-arm）上运行本脚本原生构建。\n'
    printf '  注意：webkit2gtk / ayatana 的 amd64 与 arm64 开发包在同一系统里通常不能共存，\n'
    printf '        安装 arm64 开发包会替换掉 x64 版本；之后要构建 x64 桌面端需重装：\n'
    printf '        sudo apt-get install -y libwebkit2gtk-4.1-dev:amd64 libayatana-appindicator3-dev:amd64\n'
    return
  fi
  printf '\n  安装依赖（Debian/Ubuntu）:\n'
  printf '    sudo apt-get update\n'
  printf '    sudo apt-get install -y %s\n' "${APT_DEPS[*]}"
  printf '  注意：若刚安装过 arm64 开发包，需重装 x64 版本（会替换 arm64）：\n'
  printf '    sudo apt-get install -y libwebkit2gtk-4.1-dev:amd64 libayatana-appindicator3-dev:amd64\n'
  printf '  Fedora:\n'
  printf '    sudo dnf install -y gcc gcc-c++ make pkgconf-pkg-config openssl-devel gtk3-devel webkit2gtk4.1-devel javascriptcoregtk4.1-devel libsoup3-devel libappindicator-gtk3-devel librsvg2-devel libxdo-devel patchelf\n'
  printf '  Arch:\n'
  printf '    sudo pacman -S --needed base-devel pkgconf openssl gtk3 webkit2gtk-4.1 libsoup3 libayatana-appindicator librsvg xdotool patchelf\n'
}

cmd_deps() {
  local fails=0
  say "检查工具链（ARCH=$ARCH，主机 $HOST_ARCH）"
  if [ "$CROSS_ARM64" = "1" ]; then
    need_cmd aarch64-linux-gnu-gcc || fails=$((fails + 1))
    need_cmd aarch64-linux-gnu-ar || fails=$((fails + 1))
    need_cmd pkg-config || fails=$((fails + 1))
  else
    need_cmd cc || fails=$((fails + 1))
    need_cmd pkg-config || fails=$((fails + 1))
  fi
  need_cmd cargo || fails=$((fails + 1))
  need_cmd rustc || fails=$((fails + 1))

  if [ "$CROSS_ARM64" = "1" ]; then
    say "检查桌面端系统库（arm64: $ARM64_PC）"
  elif [ "$ARCH" = "arm64" ]; then
    say "检查桌面端系统库（本机 arm64）"
  else
    say "检查桌面端系统库（本机 x86_64）"
  fi
  for mod in gtk+-3.0 webkit2gtk-4.1 javascriptcoregtk-4.1 libsoup-3.0 ayatana-appindicator3-0.1 librsvg-2.0; do
    pkg_ok "$mod" || fails=$((fails + 1))
  done

  if [ "$ARCH" = "arm64" ]; then
    say "检查 Rust 目标（aarch64-unknown-linux-gnu）"
    local libdir
    libdir="$(rustc --print target-libdir --target aarch64-unknown-linux-gnu 2>/dev/null || true)"
    if [ -n "$libdir" ] && [ -d "$libdir" ] && ls "$libdir"/libstd*.rlib >/dev/null 2>&1; then
      ok "aarch64-unknown-linux-gnu"
    else
      bad "rust target aarch64-unknown-linux-gnu（rustup target add aarch64-unknown-linux-gnu）"
      fails=$((fails + 1))
    fi
    if [ "$CROSS_ARM64" = "1" ]; then
      note "CLI 交叉：设置 CLI_TARGET=aarch64-unknown-linux-musl 并提供 musl 链接器（Windows 宿主机请用 tools/build-linux.ps1）"
    fi
  fi

  say "检查打包工具"
  need_cmd patchelf || fails=$((fails + 1))
  need_cmd file || fails=$((fails + 1))
  need_cmd dpkg-deb || fails=$((fails + 1))

  say "检查前端工具"
  if [ "$SKIP_FRONTEND" = "1" ]; then
    ok "SKIP_FRONTEND=1，跳过 node/npm"
  else
    need_cmd node || fails=$((fails + 1))
    need_cmd npm || fails=$((fails + 1))
  fi

  if [ "$fails" -ne 0 ]; then
    printf '\n  缺少 %s 项依赖。\n' "$fails"
    print_apt_hint
    return 1
  fi
  printf '\n  依赖齐全。\n'
}

build_frontend() {
  if [ "$SKIP_FRONTEND" = "1" ]; then
    say "跳过前端构建（SKIP_FRONTEND=1）"
    if [ ! -f "$ROOT/dist/index.html" ]; then
      printf '  [ERROR] dist/index.html 不存在，无法跳过前端构建。\n' >&2
      exit 1
    fi
    return 0
  fi
  say "构建前端"
  if [ ! -d "$ROOT/node_modules" ]; then
    npm ci
  fi
  npm run build
}

build_cli() {
  local target="$CLI_TARGET"
  if [ "$ARCH" = "arm64" ] && [ -z "$target" ] && [ "$HOST_ARCH" != "arm64" ]; then
    target="aarch64-unknown-linux-musl"
  fi
  say "构建 CLI（ARCH=$ARCH${target:+，target=$target}）"
  if [ -n "$target" ]; then
    local libdir
    libdir="$(rustc --print target-libdir --target "$target" 2>/dev/null || true)"
    if [ -z "$libdir" ] || [ ! -d "$libdir" ]; then
      printf '  [ERROR] 未安装 Rust target %s（先执行 rustup target add %s）。\n' "$target" "$target" >&2
      exit 1
    fi
    cargo build -p lanpipe-cli --release --target "$target"
    CLI_BIN="$TARGET_DIR/$target/release/lanpipe-cli"
  else
    cargo build -p lanpipe-cli --release
    CLI_BIN="$TARGET_DIR/release/lanpipe-cli"
  fi
  mkdir -p "$OUT"
  install -m 0755 "$CLI_BIN" "$OUT/lanpipe-cli$OUT_SUFFIX"
  file "$OUT/lanpipe-cli$OUT_SUFFIX"
  ls -l "$OUT/lanpipe-cli$OUT_SUFFIX"
}

build_desktop() {
  build_frontend
  local bin=""
  if [ "$CROSS_ARM64" = "1" ]; then
    local target="aarch64-unknown-linux-gnu"
    if ! command -v aarch64-linux-gnu-gcc >/dev/null 2>&1; then
      printf '  [ERROR] 缺少 aarch64-linux-gnu-gcc，请先安装 arm64 交叉工具链（运行 deps 查看提示）。\n' >&2
      exit 1
    fi
    local libdir
    libdir="$(rustc --print target-libdir --target "$target" 2>/dev/null || true)"
    if [ -z "$libdir" ] || [ ! -d "$libdir" ] || ! ls "$libdir"/libstd*.rlib >/dev/null 2>&1; then
      printf '  [ERROR] 未安装 Rust target %s（执行 rustup target add %s）。\n' "$target" "$target" >&2
      exit 1
    fi
    say "构建桌面程序（aarch64 交叉编译）"
    export PKG_CONFIG_ALLOW_CROSS=1
    export PKG_CONFIG_PATH="$ARM64_PC:/usr/share/pkgconfig"
    export PKG_CONFIG_LIBDIR="$ARM64_PC"
    export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER="aarch64-linux-gnu-gcc"
    export CC_aarch64_unknown_linux_gnu="aarch64-linux-gnu-gcc"
    export AR_aarch64_unknown_linux_gnu="aarch64-linux-gnu-ar"
    cargo build -p lanpipe --release --features custom-protocol --target "$target"
    bin="$CARGO_TARGET_DIR/$target/release/lanpipe"
  else
    say "构建桌面程序"
    cargo build -p lanpipe --release --features custom-protocol
    bin="$TARGET_DIR/release/lanpipe"
  fi
  mkdir -p "$OUT"
  install -m 0755 "$bin" "$OUT/lanpipe$OUT_SUFFIX"
  file "$OUT/lanpipe$OUT_SUFFIX"
  ls -l "$OUT/lanpipe$OUT_SUFFIX"
}

tauri_cli() {
  if [ -x "$ROOT/node_modules/.bin/tauri" ]; then
    "$ROOT/node_modules/.bin/tauri" "$@"
  else
    npx --no-install tauri "$@"
  fi
}

build_bundle() {
  if [ "$CROSS_ARM64" = "1" ]; then
    printf '  [ERROR] arm64 安装包（deb/AppImage）需要在原生 aarch64 主机上构建；交叉环境请改用 desktop 或 bundle 目标为 x64。\n' >&2
    exit 1
  fi
  cmd_deps
  build_frontend
  say "构建安装包（$BUNDLES）"
  tauri_cli build --bundles "$BUNDLES"
  mkdir -p "$OUT"
  if [ -d "$TARGET_DIR/release/bundle/deb" ]; then
    cp -f "$TARGET_DIR"/release/bundle/deb/*.deb "$OUT"/ 2>/dev/null || true
  fi
  if [ -d "$TARGET_DIR/release/bundle/appimage" ]; then
    cp -f "$TARGET_DIR"/release/bundle/appimage/*.AppImage "$OUT"/ 2>/dev/null || true
  fi
  say "产物"
  ls -l "$OUT"
}

cmd_clean() {
  say "清理 dist-linux（编译缓存保留在 $TARGET_DIR；需要时手动删除该目录）"
  rm -rf "$OUT"
  ok "已删除 $OUT"
}

case "${1:-help}" in
  deps) cmd_deps ;;
  cli) build_cli ;;
  desktop) build_desktop ;;
  bundle) build_bundle ;;
  all)
    build_cli
    build_bundle
    ;;
  clean) cmd_clean ;;
  help | -h | --help)
    sed -n '2,25p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
    ;;
  *)
    printf '未知命令: %s\n' "${1:-}" >&2
    printf '可用命令: deps | cli | desktop | bundle | all | clean\n' >&2
    exit 2
    ;;
esac
