# LanPipe

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Version](https://img.shields.io/badge/version-0.1.0-blue.svg)](apps/desktop/src-tauri/tauri.conf.json)
[![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20Linux%20%7C%20macOS-lightgrey.svg)](#4-多端部署)
[![CI](https://img.shields.io/badge/CI-pending-lightgrey.svg)](#10-开发)

LanPipe 是一款面向可信局域网的批量文件直传工具：把文件或目录拖入窗口、选择目标设备即可开始传输，接收端按文件边收边写，不做整包归档。

当前版本 `0.1.3`。Windows x64 桌面端是已验证的交付形态；Windows ARM64、Linux 桌面（x86_64 / ARM64）与 Android 已完成构建，Linux 桌面仅在 WSLg 中验证了启动与中文渲染；macOS 与真实 Linux / ARM 设备尚未验证。

## 1. 项目定位与适用场景

LanPipe 解决的是「两台设备之间搬运大量文件」这一类需求：不经过云端、不需要账号、不在接收端额外生成一份完整副本。发送端把文件流直接写进接收目录，每个文件完成后再落定。

| 适用场景 | 说明 |
| --- | --- |
| 局域网内迁移大型目录 | 游戏目录、素材库、工程备份等，单次数十 GB、数万文件 |
| 大批量小文件传输 | 接收端逐文件写入，不打包、不解包 |
| 隔离网络内部转运 | 数据不出内网，无外部依赖 |
| 接收端磁盘空间紧张 | 不需要为接收预留与源等量的镜像空间 |

> **安全边界（务必阅读）**
>
> LanPipe 仅推荐在**可信局域网**内使用。发现报文与文件数据都不经过云端或第三方中继；程序不面向公网暴露。
> 当前版本**没有加密，也没有身份认证**：同网段内任意运行 LanPipe 的实例都能发现设备并向其发送文件，接收端对发现到的发送方**自动接受**，不会弹出确认。
> 请勿在公共 Wi-Fi、访客网络、宿舍/办公共享网络或其他不受信任的网段运行。

明确的非目标：

- 不提供公网穿透、NAT 中继、账号体系与云同步；
- 不做持续双向同步（不是网盘客户端）；
- 只使用自有 LP/1 协议；不兼容第三方传输协议，也不与其互操作。

## 2. 核心特性

| 特性 | 说明 |
| --- | --- |
| 多流并行传输 | 1–8 条 TCP 数据流，默认 4；多个小文件按文件并发传输 |
| 零暂存接收 | 每个文件写入 `<文件名>.lp-part`，完成后 flush 并原子重命名 |
| 完整性校验 | 每个文件计算 xxHash64；校验失败按文件重传，最多 3 轮 |
| 断点续传（文件级） | 以 manifest 摘要为键记录 journal，重新发送同一目录时跳过已完成文件 |
| 自动发现 | UDP 53310 多播 `239.255.42.99` 与受限广播，2 秒一次，5 秒无心跳判离线 |
| 直连与短号 | 支持 `IP[:端口]` 直连，也支持 IPv4 末段短号（如 `5`、`005`）扫描定位 |
| 桌面体验 | 五页导航（发送/接收/历史/诊断/设置）、拖放、窄屏自适应；Mica/Acrylic 材质仅 Windows |
| 系统集成 | 托盘、开机自启、防火墙一键放行（UAC）、单实例 |
| 发行形态 | Windows：MSI 安装包 + 独立 exe（x64 / ARM64）；Linux：桌面与 CLI 单文件二进制（x86_64 / ARM64）；Android：arm64 / x86_64 APK；自动更新已接入 GitHub Release |

## 3. 快速开始

### 3.1 使用安装包（Windows，推荐）

双击 `artifacts\LanPipe_0.1.3_x64_zh-CN.msi`（本地打包产物；或从 Release 下载）按向导安装；静默安装（需要管理员权限）：

```powershell
msiexec /i "LanPipe_0.1.3_x64_zh-CN.msi" /qn
```

默认安装到 `C:\Program Files\LanPipe`，同时创建开始菜单快捷方式与卸载项。

### 3.2 使用独立 exe

从 Release 下载 `LanPipe_0.1.3_x64-windows.exe`，放到任意目录直接运行；需要系统已安装 WebView2 Runtime（Windows 10/11 一般自带）。配置写入 `%APPDATA%\LanPipe`；移除时退出托盘进程并删除该 exe 即可。

### 3.3 从源码构建（Windows）

前置条件：Windows 10/11 或同代 Windows Server（测试环境为 Server 2022）、Rust stable（MSVC 工具链）、Node.js 18 及以上、WebView2 Runtime（见 [docs/INSTALL.md](docs/INSTALL.md)）。

```powershell
npm install
npm run build
$env:CARGO_TARGET_DIR = 'target\Windows_x86_64_target'   # 与构建脚本一致的平台缓存目录
cargo build --release --features custom-protocol -p lanpipe
```

产物为 `target\Windows_x86_64_target\release\lanpipe.exe`（未设置 `CARGO_TARGET_DIR` 时 cargo 默认输出到 `target\release\`）。推荐运行 `build.bat windows` 一键构建：自动按需构建前端、设置平台缓存目录，产物复制到 `artifacts\LanPipe_<version>_x64-windows.exe`；全部命令见 §10.2。

发布构建必须带 `--features custom-protocol`；缺少该 feature 时程序会尝试加载开发服务器地址，表现为空白窗口。开发调试使用 `npm run dev` 配合 `cargo run -p lanpipe`（不带该 feature）。

### 3.4 完成第一次传输

1. 两台设备接入同一局域网，分别启动 LanPipe；接收端保持运行或最小化到托盘。
2. 发送端把文件或目录拖入窗口，在设备列表点击目标设备；也可以输入 IP 或尾号直连。
3. 接收端自动接受，文件直接写入默认目录 `%USERPROFILE%\Downloads\LanPipe\`（单文件就是文件名，文件夹就是文件夹名），可在设置中修改。
4. 传输结束后在「历史」查看结果；校验失败的文件会自动重传。

## 4. 多端部署

| 平台 | 形态 | 状态 | 入口 |
| --- | --- | --- | --- |
| Windows 10/11 | 桌面 GUI（MSI / 独立 exe） | 已验证（测试环境为 Server 2022） | 本文 §3 |
| Windows ARM64 | 桌面 GUI（独立 exe） | 已交叉构建（`build.bat windows-arm64`，需 VS ARM64 工具链 + Clang）；未在 ARM 设备验证 | [docs/INSTALL.md](docs/INSTALL.md) §4 |
| Linux x86_64 / ARM64 | CLI（静态 / musl） | 两种架构均已构建；x86_64 已在 WSL2 验证 | [docs/INSTALL.md](docs/INSTALL.md) §2.1 |
| Linux 桌面（x86_64 / ARM64） | GUI（单文件二进制） | x86_64 在 WSLg 中构建、启动、中文渲染已验证；ARM64 已交叉构建，未在 ARM 设备验证 | [docs/INSTALL.md](docs/INSTALL.md) §2.2 |
| macOS | GUI（app / dmg） | 未验证 | [docs/INSTALL.md](docs/INSTALL.md) §3 |
| Android | GUI（APK） | arm64 / x86_64 均已构建；模拟器完成启动/接收/发现验证；部分厂商真机未验证 | 见下方「Android 构建」 |
| iOS | — | 未开始 | — |

安装、源码构建、防火墙配置与常见问题的完整说明见 [docs/INSTALL.md](docs/INSTALL.md)。

### Android 构建

Android 端复用同一套 Rust 传输核心与前端，界面按 Fluent 2 观感重排为底部 5 项导航，桌面专属元素（标题栏、托盘、材质、防火墙、自动更新）在移动端隐藏。构建需要 JDK 17、Android SDK（compileSdk 37 / minSdk 24）与 NDK：

一键构建（推荐）：`build.bat android-debug` / `android-release` 构建 arm64 APK；`build.bat android-x86-debug` / `android-x86-release` 构建 x86_64 APK（模拟器）；产物复制到 `artifacts\`（如 `LanPipe_<version>_arm64-android-debug.apk`、`LanPipe_<version>_x86_64-android.apk`）。脚本会自动定位 Android SDK/NDK/JDK，取最高版本 build-tools 执行 zipalign，并用 `%USERPROFILE%\.android\debug.keystore` 签名。

手动构建：

```powershell
cd apps/desktop/src-tauri
npx tauri android build --apk --debug --target aarch64   # 真机（arm64）
npx tauri android build --apk --debug --target x86_64    # 模拟器（x86_64）
```

产物在 `apps/desktop/src-tauri/gen/android/app/build/outputs/apk/universal/debug/`。`adb install -r` 安装后即可收发文件；接收目录为应用外部私有目录（`Android/data/com.lanpipe.desktop/files/Download/LanPipe/`）。选择发送文件/文件夹（或经系统分享进入）为**零暂存**：不复制到应用目录，发送时按需读取 `content://`（Android 10+ 无需存储权限；授予「所有文件访问」等直读权限时直接读取真实路径），待发列表只保留引用与统计。详细验证记录见 [docs/mobile/android-verification.md](docs/mobile/android-verification.md)。

## 5. 使用说明

### 5.1 发送

- **拖放 + 点击设备**：把文件或目录拖入发送页，设备列表会显示当前发现的在线设备，点击即发送。
- **IP 直连**：输入 `192.168.1.5` 或 `192.168.1.5:53311`；输入 1–3 位尾号（如 `5`、`005`）时，对本机各网卡所在网段做尾号扫描。
- **命令行**：`LanPipe.exe --send 192.168.1.5:53311 D:\Games --streams 4`。

传输中断后，再次向同一接收端发送同一目录即可续传：journal 记录已完成的文件，未完成文件的 `.lp-part` 会被清理后重传。续传目前为文件级，单个文件内部的偏移续传尚未实现；journal 默认保留 30 天，过期由后台自动清理。

### 5.2 接收

- 接收端自动接受连接并开始写入，没有确认弹窗；这是当前版本的设计取舍，也意味着同网段任意 LanPipe 实例都能向本机推送文件。
- 接收内容直接写入设定的接收目录：单文件为 `<接收目录>/文件名`，文件夹为 `<接收目录>/文件夹名/...`；不会额外套一层会话目录。接收完成后记录 `last-receive.json`，「保存到下载/文件夹」只导出本次接收的文件。
- 正在写入的文件带 `.lp-part` 后缀，完成后去除；中断残留的 `.lp-part` 在下次对同一目录续传时清理。

### 5.3 设置与诊断

| 设置项 | 默认值 |
| --- | --- |
| 接收目录 | `%USERPROFILE%\Downloads\LanPipe` |
| 设备名 | 主机名 |
| 设备 ID | 首次启动生成的 UUIDv4 |
| 监听端口 | UDP 53310 / TCP 53311 |
| 并发流 | 4（可调 1–8） |
| 压缩 | 关闭 |
| 托盘 | 常驻，关闭主窗口时收进托盘 |
| 开机自启 | 关闭，可手动启用 |

- 配置文件：`%APPDATA%\LanPipe\config.json`，写入采用原子替换；解析失败时备份为 `config.json.bad` 并回退默认值。
- 日志：GUI 为 `%TEMP%\LanPipe\lanpipe.log`，CLI 发送为 `%TEMP%\LanPipe\cli-send.log`。
- 诊断页显示配置路径、设备 ID、端口、WebView2 版本、连通性检查与透明回退状态。
- 单实例运行：关闭主窗口会收进托盘，从托盘菜单退出后进程才结束。

### 5.4 命令行接口

`lanpipe-cli` 用于无界面环境（Linux、WSL、脚本化测试）：

```text
lanpipe-cli recv --dest <目录> [--name 名称] [--id ID] [--udp 53310] [--tcp 53311]
lanpipe-cli send <ip:port> <路径>... [--streams N]
```

接收端启动后打印 `READY`、`PEER-UP`、`RECEIVED` 等事件行，便于脚本判断进度。

## 6. 架构概览

```mermaid
flowchart LR
  UI["前端 src/<br/>TypeScript + Vite"] -->|Tauri IPC| APP["apps/desktop/src-tauri<br/>命令 · 设置 · 防火墙 · 托盘"]
  APP --> NET["crates/lanpipe-net<br/>发现 · 会话 · 传输 · journal"]
  NET --> PROTO["crates/lanpipe-proto<br/>LP/1 帧与常量"]
  NET <-->|"UDP 53310 发现<br/>TCP 53311 控制 + 数据"| PEER["对端 LanPipe"]
  NET --> DEST["接收目录<br/>*.lp-part → rename"]
  APP --> CFG["配置目录<br/>config.json"]
```

| 层 | 位置 | 职责 |
| --- | --- | --- |
| 前端 | `src/` | 视图与交互、状态管理、i18n、样式与材质 |
| 桌面外壳 | `apps/desktop/src-tauri/` | Tauri 命令与事件、设置读写、防火墙、托盘、单实例、更新检查 |
| 传输核心 | `crates/lanpipe-net/` | 设备发现、连接与会话、多流传输、校验重传、journal 续传 |
| 协议定义 | `crates/lanpipe-proto/` | LP/1 帧格式、端口与帧长常量 |
| 命令行 | `apps/cli/` | 无界面接收/发送 |

| 协议要点 | 值 |
| --- | --- |
| 发现 | UDP 53310，多播 `239.255.42.99` + 受限广播，2 s 间隔，5 s 无心跳判离线 |
| 控制与数据 | TCP 53311；N 条数据流（默认 4，可配 1–8） |
| 帧上限 | 数据帧 4 MiB，控制帧 64 MiB |
| 校验 | 每文件 xxHash64；失败文件重传，最多 3 轮 |
| 续传 | journal（JSONL）记录已完成文件，状态目录可配置 |
| 传输安全 | 明文，无加密、无认证（当前限制） |

端口均大于 1024，绑定不需要管理员权限；但 Windows 防火墙仍需放行入站规则，否则对端无法连接。

## 7. 性能实测

以下数字来自本机回环与虚拟机链路，**不代表真实物理网卡上限**。本机回环数据来自旧版 README 记录；跨机与 25 GB 用例的原始记录见 [docs/TEST-REPORT-2026-11-19.md](docs/TEST-REPORT-2026-11-19.md)。

### 7.1 本机回环（loopback）

数据集：903 个文件 / 63.9 MiB（900 个 1–8 KiB 小文件 + 3 个 20 MiB 大文件）。数据来自旧版 README 记录的本机回环测试。

| 并发流 | 耗时 | 吞吐 | 文件速率 |
| --- | --- | --- | --- |
| 1 | 3.26 s | 19.6 MiB/s | 277 文件/s |
| 2 | 1.76 s | 36.4 MiB/s | 514 文件/s |
| 4 | 1.30 s | 51.4 MiB/s | 693 文件/s |
| 8 | 1.27 s | 52.9 MiB/s | 715 文件/s |

纯大文件（3 × 20 MiB）：1 流 0.257 s（约 233 MiB/s），4 流 0.213 s（约 295 MiB/s）。接收端 903 个文件、66,956,746 字节与源完全一致，无残留。

### 7.2 Windows ↔ WSL2（虚拟链路）

测试环境：Windows Server 2022（Xeon E5-2680 v4 / 28 线程 / 64 GB，F: 为双 HDD 镜像卷，顺序写约 125 MiB/s）↔ WSL2 Ubuntu 24.04（NAT 网段 172.18.x），非真实千兆网卡。

| 用例 | 数据量 | 结果 |
| --- | --- | --- |
| host → WSL | 128 文件 / 91.6 MiB | 370–500 ms 完成 |
| WSL → host | 488 文件 / 510 MiB | 5.5–5.6 s，约 92.6 MiB/s（受 WSL 读取 `/mnt/f` 的 9p 带宽限制） |
| 25 GB 压测 | 43,594 文件 / 25,001,024,890 字节 | 22.3 分钟，约 18.7 MB/s（受源 HDD IOPS 限制） |

### 7.3 结论与局限

- 25 GB 用例逐文件清单一致，`.lp-part` 残留为 0，6,354 个 0 字节文件处理正确。
- 真实物理 1 GbE / 2.5 GbE 环境尚未实测（待验证）；AGENT.md §10 中「1GbE 混合目录 ≥100 MiB/s」仍未给出实测结论。
- 本机小文件吞吐低于 tar 管道基线（约 2,598 文件/s），小文件合批优化仍在计划中。
- 小文件密集用例（10,000 × 1 KiB，环回 4 流）：约 14.8 s（≈676 文件/s），`.lp-part` 残留 0；该场景曾暴露校验竞态（接收端过早发 `Verify` 导致误重传），已修复并加入 6,000 文件回归测试。
- 早期构建产物尺寸与当前源码版本不一致，不引用为性能指标。

## 8. 已知限制

### 8.1 安全与网络

- **无加密、无认证**：发现与传输均为明文；同网段任意 LanPipe 实例可发现设备并推送文件，接收端自动接受。仅可在可信局域网使用。
- **仅面向局域网**：不提供公网穿透、中继或 NAT 穿透能力；发现依赖 IPv4 多播/广播，跨网段需 IP 直连。
- 未实现发送前目标磁盘空间预检，空间不足时以单文件写入失败的形式暴露。

### 8.2 功能边界

- 断点续传为文件级（L1），单文件内部偏移续传（L2）未实现。
- 不逐文件 `fsync`：完成文件采用 flush + rename，掉电等强一致场景无保证。
- 压缩默认关闭；对已压缩内容（游戏、视频、素材）开启压缩无收益且增加 CPU 消耗。
- 「1 万小文件 ≥1800 文件/s」的验收指标尚未达成，当前本机实测约 700 文件/s。
- 单实例限制：已有实例运行时，第二次启动的 `--send` 参数会被忽略，需先从托盘退出。

### 8.3 平台与打包

- Windows x64 是唯一完成真机验证的桌面平台；Windows ARM64 与 Linux 桌面（x86_64 / ARM64）已完成构建，但 ARM 设备与原生 Linux 桌面未验证。
- WebView2 145.x / 154.x 存在窗口透明回归（上游 #5481、#5752），程序会自动回退纯色背景，诊断页显示 WebView2 版本与回退提示。
- NSIS 安装包静默安装（`/S`）返回 0 但不落盘，当前不作为交付形态（待查）；MSI 为主交付。
- 自动更新端点指向 GitHub Release：`https://github.com/MoChen2749/LanPipe/releases/latest/download/latest.json`；`v0.1.0 → v0.1.1` 的检测与覆盖安装已验证。
- 目前 Release 提供：x64 MSI、x64 / ARM64 独立 exe、Linux 桌面与静态 CLI（x86_64 / ARM64）、Android APK（arm64 / x86_64）。

## 9. 文档索引

| 文档 | 内容 |
| --- | --- |
| `README.md` | 本文件：项目定位、核心特性、快速开始、实测摘要与安全边界 |
| [docs/INSTALL.md](docs/INSTALL.md) | Windows / Linux / macOS 安装、源码构建、防火墙配置、FAQ |
| [docs/PROTOCOL-LP1.md](docs/PROTOCOL-LP1.md) | LP/1 协议：发现、控制、数据帧、续传 journal（随代码同步） |
| [docs/UI-DESIGN.md](docs/UI-DESIGN.md) | 界面规范、布局与视觉基线 |
| [docs/TEST-REPORT-2026-11-19.md](docs/TEST-REPORT-2026-11-19.md) | 测试环境、用例与原始数据 |
| [docs/ui/](docs/ui/) | 线框图：发送、接收、设置、移动端 |
| [AGENT.md](AGENT.md) | 项目定位、硬约束、里程碑与开发约定（方向变更的唯一依据） |
| [CONTRIBUTING.md](CONTRIBUTING.md) | 分支模型、提交规范、合并前检查、发布流程 |
| [docs/TEAM.md](docs/TEAM.md) | 角色分工、交接清单、密钥与发布检查表 |
| [CHANGELOG.md](CHANGELOG.md) | 版本变更记录 |

## 10. 开发

### 10.1 环境要求

| 依赖 | 说明 |
| --- | --- |
| Rust | stable，版本由 `rust-toolchain.toml` 固定；含 rustfmt、clippy |
| Node.js | 18 及以上（Vite 6 要求） |
| C/C++ 工具链 | Windows 用 MSVC Build Tools；Linux 用 build-essential；交叉构建 ARM64 另需 Clang（Windows）或 gcc-aarch64-linux-gnu（Linux） |
| 系统运行时 | Windows 需 WebView2 Runtime；Linux 桌面需 webkit2gtk 等依赖 |

### 10.2 常用命令

```powershell
npm install                 # 安装前端依赖
npm run build               # tsc --noEmit + vite build，产物在 dist/
cargo build --release --features custom-protocol -p lanpipe
cargo test                  # 工作区全部测试
cargo test -p lanpipe-net   # 协议与传输端到端测试
cargo clippy --workspace --all-targets -- -D warnings
node tools/check-i18n.mjs   # 校验 i18n key 使用情况
```

一键构建入口是仓库根目录的 `build.bat`（内部转发到 `tools/package.ps1`）；无参数运行会打印命令菜单：

```powershell
build.bat                 # 打印命令菜单
build.bat clean           # 清产物与旧缓存残留并清空 artifacts\（默认保留各平台编译缓存；加 -All 才全清）
build.bat windows             # Windows x64 独立 exe
build.bat windows-arm64       # Windows ARM64 独立 exe（需 VS ARM64 工具链 + Clang）
build.bat linux               # Linux x86_64 静态 CLI + 桌面二进制（桌面部分走 WSL）
build.bat linux-arm64         # Linux ARM64 静态 CLI + 桌面二进制（WSL 交叉编译）
build.bat android-debug       # Android arm64 debug APK（debug keystore 签名）
build.bat android-release     # Android arm64 release APK（测试签名）
build.bat android-x86-debug   # Android x86_64 debug APK（模拟器）
build.bat android-x86-release # Android x86_64 release APK（模拟器）
build.bat msi                 # MSI 安装包 + .msi.sig + latest.json
build.bat all                 # 依次执行 windows -> msi -> linux -> android-debug -> android-release
```

命令大小写不敏感；任一命令失败时退出码非 0，`all` 失败即停。可选参数：`-SkipFrontend` 跳过前端构建（要求 `dist\` 已是最新）；`-ForceFrontend` 强制重新构建前端（默认在前端源码未变更时自动跳过 `npm run build`）；`-Version <ver>` 仅用于核对版本（产物版本始终读取 `apps/desktop/src-tauri/tauri.conf.json`）；`-Url <url>`、`-Notes <text>` 写入 `latest.json`；`-Clean` 构建前先执行一次清理；`-All` 仅配合 `clean` 使用（连编译缓存一起清理）；旧用法 `-Bundles msi,exe,linux,android` 仍然可用。

Android 命令会自动设置 `ANDROID_HOME` / `ANDROID_SDK_ROOT` / `NDK_HOME` / `JAVA_HOME` / `CARGO_HOME` / `GRADLE_USER_HOME` / `ANDROID_USER_HOME` / `TEMP` 等环境变量（默认查找 `F:\Android\android-sdk`、`C:\Program Files\Java\jdk-17`），缺失时给出可读错误。

**构建缓存统一在项目 `target\` 下**（与源码同盘，各平台/指令集互不干扰；最终产物仍统一输出到 `artifacts\`）：

| 缓存目录 | 用途 |
| --- | --- |
| `target\Windows_x86_64_target\` | Windows x64（exe / MSI）Cargo 编译缓存 |
| `target\Windows_arm64_target\` | Windows ARM64 Cargo 编译缓存 |
| `target\Linux_x86_64_target\` | Linux x64（静态 CLI + WSL 桌面）Cargo 编译缓存 |
| `target\Linux_arm64_target\` | Linux ARM64（静态 CLI + WSL 交叉桌面）Cargo 编译缓存 |
| `target\Android_arm64_target\` | Android arm64 Cargo 编译缓存 |
| `target\Android_x86_64_target\` | Android x86_64 Cargo 编译缓存 |
| `target\cache\` | 共享缓存：`cargo-home`（crate 索引/源码）、`gradle-home`、`android-home`、`tmp` |

构建脚本会自动设置 `CARGO_TARGET_DIR` 与 `CARGO_HOME`（Windows 与 WSL 均指向项目 `target\cache\cargo-home`），无需手工 export。`clean` 默认只清理产物、旧布局残留与 Android 增量产物（Gradle 中间产物、`jniLibs` 等），保留上表缓存；`clean -All` 才会删除整个 `target\`。两种模式都会清空 `artifacts\` 下的旧产物（目录本身保留）。Android 构建前会自动清理 Gradle 中间产物与 `jniLibs`，避免复用旧 `liblanpipe_lib.so`；Rust 增量前提是源码与前端产物（`dist\`）未变化——前端或 Rust 源码有改动时仍需重编 `lanpipe`（release 开启 LTO，约 4 分钟），无改动时重复构建只需数秒。WSL 桌面构建的源目录为 `/root/lanpipe-src`、产物经 rsync 回 `dist-linux\`，编译与 Cargo 缓存写回项目 `target\`。

Linux 构建也可直接在 Linux/WSL 中使用 `tools/build-linux.sh`：

```bash
bash tools/build-linux.sh deps      # 检查依赖（ARCH=arm64 检查交叉依赖）
bash tools/build-linux.sh cli       # 静态 CLI -> dist-linux/lanpipe-cli
bash tools/build-linux.sh desktop   # 桌面程序 -> dist-linux/lanpipe
ARCH=arm64 bash tools/build-linux.sh cli      # ARM64 静态 CLI -> dist-linux/lanpipe-cli-arm64
ARCH=arm64 bash tools/build-linux.sh desktop  # ARM64 桌面交叉构建 -> dist-linux/lanpipe-arm64
```

Windows 上 `build.bat linux` 先调用 `tools/build-linux.ps1 -Command cli`（rust-lld + musl 交叉编译，不需要 WSL），再调用 `-Command desktop` 经 WSL 构建桌面二进制；WSL 不可用时会明确提示并只完成 CLI。`build.bat linux-arm64` 走同一脚本的 `-Arch arm64`；`deps` 会提示交叉依赖安装命令。`tools/build-linux.sh` 默认使用 `target/Linux_{x86_64,arm64}_target/` 与 `target/cache/cargo-home`，可用 `CARGO_TARGET_DIR`/`CARGO_HOME` 覆盖。

**产物统一目录**：所有最终文件复制到仓库根目录 `artifacts\`（已在 `.gitignore` 中忽略），命名固定为：

| 产物 | 文件名 |
| --- | --- |
| Windows MSI | `LanPipe_<version>_x64_zh-CN.msi` |
| 更新签名 | `LanPipe_<version>_x64_zh-CN.msi.sig` |
| Windows 独立 exe | `LanPipe_<version>_x64-windows.exe` |
| Windows ARM64 独立 exe | `LanPipe_<version>_arm64-windows.exe` |
| Linux 桌面二进制 | `LanPipe_<version>_x86_64-linux` / `LanPipe_<version>_aarch64-linux` |
| Linux 静态 CLI | `lanpipe-cli_<version>_x86_64-linux` / `lanpipe-cli_<version>_aarch64-linux` |
| Android debug APK | `LanPipe_<version>_arm64-android-debug.apk` / `LanPipe_<version>_x86_64-android-debug.apk` |
| Android release APK | `LanPipe_<version>_arm64-android.apk` / `LanPipe_<version>_x86_64-android.apk` |
| 更新清单 | `latest.json` |

MSI 由 `tauri build --bundles msi` 生成，随后自动调用 `tools/publish-release.ps1` 生成 `.msi.sig` 与 `latest.json`（开发签名密钥 `.keys\lanpipe-updater.key`，口令 `lanpipe-dev-key`；默认下载地址为 `https://github.com/MoChen2749/LanPipe/releases/download/v<version>/LanPipe_<version>_x64_zh-CN.msi`，可用 `-Url` 覆盖）。Android release APK 使用 debug keystore 签名，只能用于安装测试，不能用于应用商店发布。

Windows ARM64 交叉构建需要 MSVC ARM64 生成工具（`Microsoft.VisualStudio.Component.VC.Tools.ARM64`）与 Clang（NDK 自带 clang 亦可）；Linux ARM64 桌面交叉构建需要 `aarch64-linux-gnu-gcc` 与 `:arm64` 版 WebKitGTK/GTK 开发库，且 WSL 中 amd64 与 arm64 开发包互斥，切换架构需重装对应架构的 `libwebkit2gtk-4.1-dev` 与 `libayatana-appindicator3-dev`（`deps` 会给出命令）。

Windows 上若 `cargo test` 报 MSVC `D8050`（编译 ring 时无法写入调试记录），先设置 `$env:CARGO_PROFILE_DEV_DEBUG=0` 再跑测试；CI 已默认设置该变量。

前端必须先构建：`frontendDist` 指向 `dist/`，直接执行 cargo 构建会得到旧的或缺失的前端产物；`build.bat` 的各命令默认会先按需构建前端（`src`/`public`/配置文件均不晚于 `dist\index.html` 时跳过，`-ForceFrontend` 可强制重建，`-SkipFrontend` 完全跳过）。`apps/desktop/src-tauri/build.rs` 的 `rerun-if-changed` 覆盖 `dist`、`src`、`crates` 与 `tauri.conf.json`，源码/产物未变化时热构建只需数秒。

### 10.3 调试与本地验收

- 开发模式：`npm run dev` 启动 Vite，另开终端 `cargo run -p lanpipe`（不带 `custom-protocol`）。
- 同机双实例自测：`--instance b`，配置目录为 `%APPDATA%\LanPipe-b`；首次生成配置时 TCP 端口整体 +10，UDP 不变。
- 界面截图：以 `LANPIPE_CDP=9333` 启动应用，再运行 `node tools/ui-shot.mjs 9333 shot.png [navIndex]`（`navIndex` 0–4 对应发送、接收、历史、诊断、设置；`--tall` 截整页、`--mobile` 截 390×844）。
- 材质调试：`LANPIPE_BACKDROP=mica|acrylic|none`、`LANPIPE_TRANSPARENCY=force`。
- 构建调试：只想重新打包而不重建前端时加 `-SkipFrontend`；前端改动后需要强制重建时加 `-ForceFrontend`；单独构建某个平台用 `build.bat <命令>`；结束时会打印每个产物的大小与 SHA256。
- 首次 MSI 打包会自动下载 WiX 到 `%LOCALAPPDATA%\tauri`，cargo 需在 PATH 中（`%USERPROFILE%\.cargo\bin`）。
- 发布：`build.bat msi` 已内置签名与 `latest.json` 生成；CI 发布流程通过 `TAURI_SIGNING_PRIVATE_KEY` / `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` 提供密钥。

### 10.4 持续集成

- `.github/workflows/ci.yml`：push/PR 到 `master`、`dev` 时跑 i18n 检查、前端构建、`cargo test`、`clippy -D warnings` 与 release 构建；另有 `linux` 作业在 `ubuntu-24.04` 校验 Linux 依赖、CLI、测试与桌面端构建。
- `.github/workflows/release.yml`：推送 `v*` tag 时先校验 tag 与 `tauri.conf.json` 版本一致、两个签名 Secret 存在，再构建 MSI 与 x64 独立 exe、签名并生成 `latest.json`，创建 GitHub Release；`windows-arm64` 作业（`windows-11-arm`，非阻塞）构建 ARM64 独立 exe；`linux` 作业以 x64（`ubuntu-22.04`）/ ARM64（`ubuntu-24.04-arm`）矩阵构建桌面二进制与静态 CLI；`android` 作业构建并签名 arm64 与 x86_64 APK，全部追加到同一 Release。Release 正文由 `tools/release-notes.mjs` 从 `CHANGELOG.md` 对应版本段生成（末尾附 CHANGELOG 链接），各作业共用；`finalize` 收尾作业统一回写正文、删除 `.idsig` 残留并校验关键资产是否齐全。

### 10.5 分支与提交

- 开发在 `dev` 分支进行，稳定版本合入 `master`；发布打标签，如 `v0.1.0-m2`。
- 提交信息用简洁祈使句说明改动范围与原因；涉及协议、架构或产品方向的改动，先更新 `AGENT.md`，再改代码。
- 提交前通过 `cargo fmt`、`cargo clippy -- -D warnings`、`cargo test` 与 i18n 校验。

### 10.6 代码约定

- 标识符用英文，注释与用户可见文案用中文；程序不包含遥测。
- 设置项集中在 `apps/desktop/src-tauri/src/settings.rs`，不散落在命令层。
- 文案统一走 `t()`，资源位于 `public/i18n/zh-CN.xml`；新增 key 后运行 `node tools/check-i18n.mjs`。
- 生产构建必须启用 `custom-protocol` feature。

## 11. 许可证

本项目使用 MIT 许可证，详见 [LICENSE](LICENSE)。

Copyright (c) 2026 LanPipe
