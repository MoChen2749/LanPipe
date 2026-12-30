# AGENT.md — LanPipe 项目方向（定稿 v0.2）

> **本文件是本项目唯一的方向性文档（source of truth）。** 任何 agent / 协作者动工前先读它；
> 方向、选型、协议、验收标准的变更**必须先改本文件，再改代码**。
> 本文件只回答"做什么、怎么定位、做到什么程度"，不讨论备选路线。
>
> - 定稿日期：2026-11-18
> - 状态：方向已定，M0 demo 待实现
> - 前期调研依据：`F:\Projects\lan-transfer-research\`（调研报告 + 零磁盘补充报告 + 三轮本机实测）

---

## 0. 公共仓库内容红线（强制，2026-12-30）

- **禁止**任何进入 git 提交的内容（文档、代码注释、提交信息、截图、文件名、示例、URL 等）提及其他应用、产品、竞品或参考实现（含传输软件及其源码、PR/issue、截图、对比与调研）。
- 需要参考其他应用/项目的调研笔记、对比、源码摘录**只保存在仓库外的本地工作目录**（如 `F:\Projects\lanpipe-work\research\`），不得复制、移动或提交进仓库。
- 误提交但**尚未推送**：立即重写提交记录撤销该提交（`git reset`/`rebase`/`commit --amend` 清理内容），确保该提交不出现在任何将被推送的历史中。
- 误提交且**已推送**：立即重写历史移除该提交并 `git push --force` 覆盖远端分支与相关引用（tag 等），严禁该提交继续停留在 GitHub；并检查其他引用是否残留。
- 技术栈/依赖库/平台与协议名称（如 Rust、Tauri、Windows、Android、Fluent 2、LP/1 等）不属于上述限制；提交前用 `git grep` 自查。
- **禁止**在用户明确允许前把 `dev` 线内容推送到 `master`（包括 `git push origin dev:master`、`git push origin master` 等）；只有用户明确说「推送到 master / 同步到 master」时才执行。

---

## 1. 一句话

**LanPipe = 局域网"拖进去 → 点设备 → 传完"的游戏/大目录传输工具**：接收端零额外磁盘、海量小文件尽量跑满带宽、单 exe、无控制台窗口、跨平台。

## 2. 背景与硬约束（来自前期实测，不再重复验证）

| 事实 | 数据/证据 | 对产品的约束 |
|---|---|---|
| 归档再解包 = 2x 磁盘 | 本机实测：370.8 MiB 目录做暂存归档时峰值 732–747 MiB | **禁止**任何 zip/tar staging；接收端只允许每文件 `.part` |
| 单流建文件上限 ≈600–700 文件/s | 本机 tar 管道 3202 文件 5.08s | **必须多流**（4–8 条）才能跑满 |
| 多流可到 2,000–2,700 文件/s | 4 流 1.95k、8 流 2.2–2.7k 文件/s | 默认 4 条，可配 1–8 |
| 1GbE ≈ 90–120 MiB/s；HDD ≈ 125 MiB/s | 本机 RAW 写 125.6 MiB/s | 性能验收以 1GbE 跑满为准，2.5G 视接收盘 |
| 压缩对游戏目录无益 | gzip-1 使 5.0s → 16.8–18.8s | 压缩默认关闭，仅按文件类型可选 |

## 3. 目标 / 非目标

**v1 目标**
- 拖入文件或整个目录 → 局域网内其他开着 LanPipe 的设备自动出现 → 点击即发送
- 接收端有「接受/拒绝」确认，进度可视，可取消
- 接收端**峰值额外磁盘 ≈ 0**（每文件 `.part` → fsync → rename）
- 1GbE 下尽量跑满；数万小文件不退化
- 文件级续传：中断重传跳过已完成文件
- Windows 单 exe 可运行（前端资源内嵌），配置独立；**不出现 cmd/控制台窗口**
- **设置能力从 M0 起就必须可用**：接收保存目录、设备名 / 设备 ID、IP 直连发送（见 §7.1）

**非目标（v1 不做）**
- 公网穿透 / 中继服务器 / 账号体系 / 云同步
- 与持续双向同步工具不同，只做一次性传输，不做文件夹镜像
- 以系统共享或外部命令行进程作为传输实现（传输只走本项目协议）
- 桌面三端优先：Windows / macOS / Linux（Tauri v2 同一套前端，按平台做适配）
- 移动端（Android/iOS）放到 M3 之后评估，不作为近期目标
- **只实现自有 LP/1 协议**，不对齐、不兼容任何第三方传输协议（握手、端口、清单格式均自定义）

## 4. 技术选型（已定，改动需先改本节）

| 层 | 选择 | 理由 |
|---|---|---|
| 语言 | **Rust 2021** | 零 GC、网络/IO 性能、单二进制、跨平台 |
| UI 壳 | **Tauri v2** | 前端资源内嵌进 exe；无 Node 运行时；`windows_subsystem` 无控制台；跨 Win/macOS/Linux |
| 前端 | **TypeScript + Vite**（M0 不用框架） | 起步快；UI 上限高，便于后续实现 WinUI3 视觉规范；状态复杂后再引入 SolidJS |
| 网络 | **tokio** + 手写 LP/1 帧协议（TCP）+ UDP 广播发现 | 可控、可调多流/背压/续传 |
| 校验 | `crc32fast`（帧）+ `xxhash-rust`（文件） | 低 CPU，足够 LAN 场景 |
| 压缩 | `zstd`（可选，默认关） | 只对明确的文本类小文件开启 |
| 打包 | `tauri build`，Windows 产出**单 exe**（assets 内嵌） | 满足"单可执行文件"；配置文件放 `%APPDATA%\LanPipe\config.json` |
| 无控制台 | `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` | 双击不弹 cmd |

**框架备选与否决理由**

| 方案 | 否决/保留理由 |
|---|---|
| **egui / eframe** | UI 上限与 WinUI3 视觉还原弱（自绘控件成本高）。**保留为"零 WebView 依赖"备胎** |
| **Slint** | 外部文件拖拽/复杂列表生态待验证，M0 风险高 |
| **Makepad** | 生态/文档不成熟，表单与调试成本高，不适合 1–2 天出 demo |
| **Flutter + flutter_rust_bridge** | 体积大、桥接复杂、非单 exe |
| **Electron / Go+Wails** | 资源占用高 / 带 Go 后端，均不符"资源少 + 纯单 exe" |
| **C# + WinUI3** | 仅 Windows，违反源码级跨端 |
| MyGO（用户提到） | 未检索到成熟 Rust 原生 UI 框架；按 Makepad/egui 一类评估后未选 |

> 结论：**Tauri v2 是"UI 上限 × 单 exe × 跨平台 × 资源"当前最优折中**。代价是 Windows 依赖系统 WebView2（Win11 自带；Win10 绝大多数已装，缺了给引导安装）。

## 4.1 运行时依赖策略

**原则：传输本身不依赖任何外部程序**，所有能力要么静态编入 exe，要么是操作系统自带组件。

| 依赖类型 | 例子 | 策略 |
|---|---|---|
| 系统运行时 | **WebView2** | 启动检测；缺失时引导安装。Tauri `WebviewInstallMode`：`downloadBootstrapper`（默认，小包联网装）、`embedBootstrapper`（内置引导器）、`offlineInstaller`（内置完整包，+100~200MB）、`skip`。**不把运行时塞进 exe** |
| 可静态编译的库 | rustls、zstd、xxhash、crc32 | **编进二进制**，无 sidecar、无 PATH |
| 外部程序 | — | **不作为依赖**；若未来确有需要，只允许"exe 同目录 sidecar"或"用户手选绝对路径 + 本地配置" |

**永不写系统 PATH**（需要管理员、影响全局、卸载易残留）。

## 4.2 权限、防火墙与"一键可用"

目标：**普通用户双击即用**，不提权也能完成完整传输；需要提权的配置集中成一个按钮。

| 事项 | 设计 |
|---|---|
| 监听端口 | 53310 / 53311（均 >1024）→ **无需管理员**；WebView2 也不需要 |
| Windows 防火墙 | **已实现**（`firewall.rs`，2026-11-21）：检测三条规则 `LanPipe` / `LanPipe-UDP` / `LanPipe-TCP`；「一键放行」用 UAC 提权 PowerShell 脚本 `netsh advfirewall` 写规则（`profile=any`，便于跨网段）；已有规则直接跳过；用户拒绝提权则提示失败（后续补图文手动步骤 + 端口自检） |
| 网络位置 | 检测到 Public 网络时提示切换 Private（提示，不静默改系统设置） |
| 写目标目录 | 默认 `%USERPROFILE%\Downloads\LanPipe`，可改；权限失败按文件上报，不请求管理员 |
| 端口冲突 | 自动换端口并写入 announce 报文，不写死 |
| 卸载 | 配置保留/删除可选；防火墙规则要么自动删、要么提示用户 |

## 5. 架构

```
┌─────────────────────────────┐
│  UI (TypeScript + HTML/CSS) │  Tauri WebView
└──────────────┬──────────────┘
               │ Tauri IPC（commands / events）
┌──────────────▼──────────────┐
│  Rust core (apps/desktop)   │
│  ├─ settings    config.json │  目录/ID/流数/网卡
│  ├─ discovery   UDP 53310   │  announce / 直连
│  ├─ control     TCP 53311   │  JSON 信令
│  ├─ transfer    TCP 53311   │  k 条数据流，LP/1 帧
│  └─ writer      .part→rename│
└─────────────────────────────┘
```

**crate 划分（Cargo workspace）**
- `crates/lanpipe-proto`：帧编解码、manifest、错误类型（无 IO，可单测）
- `crates/lanpipe-net`：发现、会话、发送/接收引擎（tokio）
- `apps/desktop/src-tauri`：Tauri 命令、事件、配置读写、UI 胶水
- `apps/desktop/src`：前端（含设置页）

## 6. 协议 LP/1（v1）

> 完整字段、时序图与兼容性说明见 [`docs/PROTOCOL-LP1.md`](docs/PROTOCOL-LP1.md)。以下为速查；与代码冲突时以代码和该文档为准。

**发现**：UDP `53310`，多播 `239.255.42.99` + 受限广播，每 2 s 一次 `Announce{id,name,port,short_id?}`（无 `os/cap/bye` 字段）；5 s 无公告判离线。手动 IP 直连可绕过发现。

**连接模型**：TCP `53311`。首帧 `Hello` 建立控制连接，随后 `Offer`（完整清单，控制帧上限 64 MiB）→ `Accept`（可选 `resume{completed,partial}`）→ 数据流 `DATA`/`FileDone` → `Done` → `Verify` → 必要时 `Resync` → `Complete`；错误用 `Reject`/`Error`。

**帧格式**：12 字节大端帧头 `magic "LPK1"(4) | type u8 | flags u8 | stream u16 | len u32`，payload 为 JSON（控制帧）或 `id u32 | offset u64 | 原始数据`（DATA）。`MAX_CONTROL_FRAME = 64 MiB`、`MAX_DATA_FRAME = 4 MiB`、`DATA_CHUNK = 512 KiB`；**无 CRC**（完整性靠逐文件 xxh64）。

**落盘**：`<下载根>/<root_name>/<相对路径>.lp-part` → flush/fsync → `rename`；目录在 Accept 后后台创建；`root_name` 做单层校验（拒绝绝对路径、`..`、反斜杠与冒号，保证 Windows 与 Linux 行为一致）。

**续传**：`manifest_digest = xxh64(排序后的 path\0size\0mtime\0is_dir\n)`；接收端 journal `journals/<dest_key>-<digest>.jsonl` 记录 `{id,size,xxh64}` 与头部 `{"root": "<name>"}`，重发同一清单时跳过已完成文件；journal 默认保留 30 天并在接收会话开始时后台清理过期项（`journal::prune`）；单文件内部偏移（`ResumeState.partial`）当前未启用。

**校验与重传**：接收端 `Done` 后**先等所有数据连接的 DATA/FileDone 处理完**再回报全部文件哈希，发送端比对后只重传缺失/不一致文件（最多 3 轮）；失败文件记录在 `Resync{ids}`。若过早发清单，会与在途帧并发重传同一文件（见 §14.5）。

**超时与并发**：1–8 条数据连接（桌面默认 4），文件级并行、单文件不跨流；Accept 等待与 DATA 写超时均为 **900 s**；TCP keepalive 30 s / 10 s；单连接异常只终止该连接，不影响整个会话。

**安全**：明文无认证、无加密，仅限可信局域网；TLS/TOFU 属后续计划。

### 6.1 发现可靠性

多播发现的常见失败原因：AP 隔离（客户端隔离）、防火墙拦入站、多网卡/VPN 绑定错误、多播被禁、子网不同、休眠、端口占用等。LanPipe 采取**四层兜底**：

1. **双通道广播**：每块活动网卡上同时发 **UDP 多播**（`239.255.42.99:53310`）与**受限广播**（`255.255.255.255:53310`），2s 一次；**接收端也主动 announce**（双向），解决单侧被过滤。
2. **主动单播扫描**：对本机路由表每个 /24 段发探测（限速、可关），覆盖"广播/多播被禁但单播可达"的网络。
3. **手动兜底**：手动 IP、二维码、6 位配对码；最近在线设备缓存 10 分钟。
4. **诊断页**：网卡/子网、监听端口、防火墙规则状态、最近 20 条发现报文、对端可达性测试，一键复制。

其他：默认绑定全部接口（UI 可指定网卡）；IPv6 link-local 作为补充；announce 带实例 ID + 启动时间，避免旧缓存；5s 无心跳判离线。

## 7. UI / 交互

> M2 设计草案见 [`docs/UI-DESIGN.md`](docs/UI-DESIGN.md)（WinUI 3 / Fluent 2，模块化 + i18n XML）；线框草图见 `docs/ui/wireframe-*.png`。

- 主窗默认 1040×760（最小 820×560），可调；深浅色跟随系统或手动覆盖
- 交互流：**拖入/选择文件** → 内容摘要（数量/总大小）→ 设备列表（显示 `#短ID`/地址/在线）→ 点击发送 → 双端进度 → 完成/失败；接收端自动接受，无确认弹窗
- 导航：发送 / 接收 / 历史 / 诊断 / 设置（左导航；<640px 底部 Tab）；标题栏右侧信息按钮列出本机 IPv4，点击即复制
- 错误态：同名冲突、空间不足、对端拒绝、连接断开（可重试）
- 视觉按 Fluent 2 token（accent `#005FB8`/`#4CC2FF`、8px 圆角、Segoe UI Variable、48px 标题栏）；禁用 emoji 图标，统一内联 SVG

### 7.1 设置项（M0 起必须可用）

"第一阶段只做功能"≠"没有设置"。以下设置 M0 就要能改、能存、能生效：

| 设置项 | 默认值 | 行为要求 | M0 |
|---|---|---|---|
| **接收保存目录** | `%USERPROFILE%\Downloads\LanPipe` | 系统目录选择对话框；选择后立即生效；写入前做可写性检查；空间不足时提示 | ✅ |
| **设备显示名** | 主机名 | 可编辑并保存；保存后下一次 announce 立即用新名字（无需重启） | ✅ |
| **设备 ID** | 首次启动生成 UUIDv4 | **用于快捷识别对端**：列表与设置页展示「设备名 + 短 ID（UUID 前 8 位）」；可复制完整 ID；提供"重置 ID"（二次确认，提示会让旧对端缓存失效） | ✅ |
| **IP 直连发送** | 无 | 输入 `IP` 或 `IP:端口` → 直接连接发送，**完全不依赖发现**；验证格式/端口范围；最近 5 条历史可点选 | ✅ |
| 监听端口 | UDP 53310 / TCP 53311 | 可改；冲突自动递增并持久化；改后重启监听 | ✅（用户确认提前到 M0） |
| 并发流数 | 4 | 1–8 滑杆；大文件自动独占流 | ✅（用户确认提前到 M0） |
| 压缩 | 关 | 开/关；开启时只压小文本类文件 | M1 |
| 网卡选择 | 全部接口 | 下拉列出活动网卡（名称/IP/速率）；切换后重建发现套接字 | M1 |
| 发现开关 / 单播扫描 | 开 / 开 | 可关（关闭后仍可用 IP 直连） | M1 |
| 防火墙一键放行 | — | 检测规则 → 提权添加 → 结果显示 | M1 ✅（2026-11-21） |
| 诊断页 | — | 网卡/掩码/短 ID、监听端口、发现、并发流、防火墙、接收目录 + 附近设备；刷新、复制 JSON | M1 ✅（2026-11-21） |
| 主题 | 跟随系统 | 浅/深/跟随 | M1 ✅ |
| 语言 | 中文 | XML 语言包（`public/i18n/zh-CN.xml`）+ `t()`；英文切换预留 | M2（中文已完成） |
| 托盘 / 开机自启 | 关 / 关 | 关闭窗口收进托盘；开机自启（HKCU Run） | M1 ✅（2026-11-21） |

**配置存储**：`%APPDATA%\LanPipe\config.json`，原子写（`config.json.tmp` → rename）；解析失败回退默认并备份坏文件；**不含任何路径猜测/外部程序路径**。字段草案：

```json
{
  "deviceId": "uuid-v4",
  "displayName": "DESKTOP-X",
  "downloadDir": "C:\\Users\\<user>\\Downloads\\LanPipe",
  "listen": { "udp": 53310, "tcp": 53311 },
  "transfer": { "streams": 4, "compress": "off" },
  "network": { "interface": null, "discovery": true, "subnetScan": true },
  "recentPeers": [{ "addr": "192.168.1.5:53311", "name": "LAPTOP-Y" }],
  "theme": "system",
  "language": "zh-CN"
}
```

## 8. 目录结构（约定）

```
lanpipe/
├─ AGENT.md                  # 本文件（方向定稿）
├─ README.md
├─ docs/
│  ├─ protocol.md            # LP/1 协议细节（随代码更新）
│  └─ decisions/             # 重大决策记录（每条一个 md）
├─ crates/
│  ├─ lanpipe-proto/
│  └─ lanpipe-net/
├─ tools/                    # 开发/验收脚本（截图、i18n 检查、线框图）
└─ apps/desktop/
   ├─ src/                   # 前端（模块化：api/state/layout/views/components/ui/i18n/styles）
   └─ src-tauri/             # Rust/Tauri（main.rs / net.rs / settings.rs / firewall.rs）
```

## 9. 里程碑

| 阶段 | 内容 | 状态 |
|---|---|---|
| **M0 ✅** | 单机双实例 demo：拖拽 → 发现（多播/广播 + 手动 IP 兜底）→ 发送 → 进度 → 落盘校验；设置页；不做加密/续传/美化 | 已完成（2026-11-19） |
| **M1 ✅（主体）** | 跨机双端（Windows ↔ WSL Ubuntu）、1x 磁盘、25 GB 实测、纠错重传、断点续传 L1（journal + 跳过已完成）、防火墙一键放行、托盘常驻、开机自启 | 已完成（2026-11-21） |
| M1（剩余） | 真实物理机 1GbE 复测、小文件合批、诊断页后续扩展（发现报文） | 进行中 |
| **M2 ✅（主体）** | GUI 重写：WinUI 3 / Fluent 2、模块化（单文件 ≤300 行）、i18n XML、深浅色、Mica/Acrylic、级联动效、无边框自绘窗口、短 ID/全子网扫描、桌面 + 窄屏/移动端布局 | 已完成（2026-11-21，tag `v0.1.0-m2`） |
| M2（剩余） | 窄窗 <640 实机走查、Win11 真机材质/圆角/投影复核 | 进行中 |
| M3 | 打包/签名/自动更新；macOS/Linux 构建；移动端（Android/iOS）评估 | 待定 |

## 10. 验收标准（M1 结束须全部满足；2026-11-21 对照）

- **功能**：拖拽文件/目录、自动发现、接受/拒绝、进度、取消、失败可重试、落盘文件数与字节完全一致
- **设置**：目录/设备名/ID/IP 直连可改可存；重启后保持；**关闭发现后 IP 直连仍能发送**；改目录立即生效
- **零额外磁盘**：接收端峰值额外磁盘 ≤ `最大单文件 + 8 MiB`（实测采样）
- **性能**：1GbE 混合目录 ≥ 100 MiB/s（大文件主导场景）；1 万小文件 ≥ 1,800 文件/s
- **资源**：空闲 RAM < 150 MB；单 exe 双击无控制台窗口
- **平台**：Win10 1903+/Win11（WebView2）、macOS 12+、Ubuntu 22.04+（WebKitGTK）
- **代码**：`cargo clippy -- -D warnings` 通过；proto/net 有单元测试（✅ 2026-11-21 全绿：e2e / resume / resync / proto 单测）

对照结果：
- ✅ 已达成：功能全链路、设置持久化、零额外磁盘（.lp-part 直写 + rename）、Win10/Win11 单 exe、clippy/test 全绿、断点续传、防火墙/托盘/自启
- ⏳ 待补：真实物理机 1GbE 吞吐（此前为 WSL 虚拟网卡）、1 万小文件吞吐、macOS/Linux 构建与签名

## 11. 风险与对策

| 风险 | 对策 |
|---|---|
| 目标机缺 WebView2 | 启动检测 → 引导安装 Evergreen Runtime（`downloadBootstrapper`/`embedBootstrapper`）；或切 egui 备胎 |
| Windows 防火墙拦截 | 首次运行检测规则 → 「一键放行」（UAC 提权，三条规则 `profile=any`：程序 + UDP/TCP 端口）；失败回退手动 netsh 命令 + 端口自检 |
| AP 隔离 / 多播被禁 / VPN 多网卡 | 多播+广播+单播扫描+手动 IP 四层兜底；诊断页显示网卡/子网/规则/报文 |
| 一键放行需要管理员权限 | 只在"一键放行"按钮处提权；拒绝提权不影响本机回环测试，只影响跨机 |
| 长路径 >260 | Rust 侧统一 `\\?\` 前缀（`dunce`/自封装） |
| 大小写冲突（Windows 不敏感） | manifest 预检重名，发送前报错 |
| 配置损坏/迁移 | 原子写 + 坏文件备份 + 缺字段用默认值；版本字段 `configVersion` 预留 |
| Defender 扫描拖慢写入 | 文档建议把目标目录加排除；UI 给提示 |
| 符号链接/权限 | M0 跳过符号链接并在 UI 提示；权限错误按文件上报 |
| 磁盘写满 | 接收前按 manifest 预检空间并留余量 |

## 12. 开发约定

- 方向/选型/协议/验收变更：先改 AGENT.md，再改代码
- 协议实现与 `docs/protocol.md` 同步；不兼容变更升 `LP/2`
- 无遥测；日志仅本地；不上传任何设备信息
- Rust：`rustfmt` + `clippy -D warnings`；前端 M1 起加 prettier/eslint
- 标识符英文、注释中文可
- 单实例运行（`tauri-plugin-single-instance`，二次启动只聚焦已有窗口）
- 设置项读写集中在 `settings` 模块，**UI 不直接改 config 文件**
- 前端改动必须先 `npm run build` 再 `cargo build`（dist 内嵌进 exe，反序会打包旧资源）
- UI 文案只走 `t("key")` + `public/i18n/zh-CN.xml`；改完跑 `node tools/check-i18n.mjs`（missing 必须为 0）
- 前端验收用 CDP：`LANPIPE_CDP=9333` 启动后 `node tools/ui-shot.mjs 9333 out.png [navIndex] [--tall|--mobile]`、`node tools/ui-eval.mjs 9333 "<表达式>"`（不截屏幕）
- 生产构建必须 `cargo build --release --features custom-protocol`（缺少该 feature 会进入 dev 模式、加载 devUrl 导致白屏）；开发模式不带
- 本开发机沙箱限制：工作区内 `F:\Projects` 的 exe 只能写工作区路径，须从 `%LOCALAPPDATA%\Programs\LanPipe\LanPipe.exe` 运行（`build.bat` 自动部署）

## 13. 待确认（已决，2026-11-21 更新）

1. 产品名 **LanPipe**：保留。
2. GUI 范围：WinUI 3 / Fluent 2 视觉 + 组件化 + i18n XML + 桌面三端与窄屏/移动端预留（已落地，见 §16）。
3. 托盘 / 开机自启：**要**，已实现（关闭窗口收进托盘；HKCU Run 自启）。
4. 重置设备 ID：只换 UUID，保留 `recentPeers` 与历史（对端需要重新识别本机）。
5. 只实现自有 LP/1 协议，不兼容第三方传输协议（长期有效）。

## 14. M0 实现记录（2026-11-19）

**已实现**：UDP 发现（多播 239.255.42.99 + 受限广播，2s 公告/5s 超时）、LP/1 控制会话（Offer/Accept/DATA/FileDone/Done）、N 流并行传输（1–8，默认 4）、零暂存落盘（`.lp-part` → rename）、GUI 全流程、设置持久化、CLI 自测模式（`--send <ip:port> <paths> [--streams N]`）、同机多实例（`--instance b` → `%APPDATA%\LanPipe-b` + 端口 +10）。

**关键决定（与初版设计不同，需记住）**：

1. **接收端并发模型**：不用全局 `Mutex<Session>` 包住写入（会把 IO 串行化）。改为 `Arc<Session>` + `files_done/bytes_done: AtomicU64` + `open: StdMutex<HashMap<u32, Arc<Mutex<PartState>>>>`，每个文件独立锁。实测 903 文件 3.81s → 1.42s（2.7×）。
2. **不逐文件 `sync_all`**：只 flush + 原子 rename。牺牲"单文件立即持久化"，换吞吐；掉电一致性由 checkpoint/续传机制承担。
3. **逐文件 `FileReceived` 事件不转发到前端**：万级文件时每次 IPC+JSON 序列化会显著拖慢；只发节流后的 `ReceiveProgress/SendProgress`（8 MiB 或 200ms）与最终 `Received/Sent`。
4. **CLI 与 GUI 日志分离**：`%TEMP%\LanPipe\cli-send.log` vs `lanpipe.log`，避免 CLI 截断 GUI 日志。
5. **发送端 30s 等 Accept、Done 后接收端最多等 5s 追平**，不完整则 `Failed`。

**实测（loopback，已预热）**：903 文件/63.9 MiB → 4 流 1.30s（51.4 MiB/s、693 文件/s）；3×20 MiB → 4 流 0.213s（295 MiB/s）。tar 管道基线小文件上限 2,598 文件/s，差距在逐文件建文件/rename 与帧开销，M1 做小文件合批。
6. **同机双实例发现不互通（M0 已知限制）**：UDP 发现端口 = 监听端口，多实例端口偏移后公告发往各自端口，互相收不到。跨机默认端口正常；同机自测走 IP 直连。M1 方案：固定发现端口 + 单播扫描兜底。

### §14.1 2026-11-19 修复与纠错（M0 内）

- 0 字节文件：接收端 `finish_empty_file`（无 PartState 时按 manifest size==0 建空文件 + 计数 + FileReceived）。
- 校验纠错：`Verify{hashes}` / `Resync{ids}` / `Complete`；发送端每文件 xxHash64，最多 3 轮按文件重传；接收端 `resync()` 删除已落地文件并回退计数。
- 发现：`build_iface_senders` 每网卡独立 socket（`set_multicast_if_v4`）+ 子网定向广播；`Announce.addrs` + `pick_peer_addr`（优先默认路由 /24）；net.rs 每 2s 重发 `peers:update`。
- 同机双实例：`--instance` 只偏移 TCP 且仅首次生成配置时偏移。
- 集成测试：`e2e_directory_transfer_zero_staging`、`corrupted_hash_triggers_resync_and_recovers` 均通过。

### 14.2 跨机验证（2026-11-19）

- 对端：WSL2 Ubuntu 24.04 + `lanpipe-cli`（`apps/cli`）。双向发现、双向传输、坏哈希纠错、0 字节文件、488 文件/510 MiB 均已实测通过。
- Windows 防火墙入站规则必须限定 `-RemoteAddress LocalSubnet`（TCP/UDP 53310-53311、53320-53321）；不要对 `Any` 全开。
- 发现层的地址选择：`Announce` 携带本机全部 IPv4，接收端用 `pick_peer_addr` 优先选与默认路由网卡同 /24 的地址，避免多网卡/VPN 下取到不可达地址。
- `RECEIVED` 事件已用 `AtomicBool` 去重（finish_file 与 Done 两处都会触发完成判定）。
- 待办（M1）：真实两台物理机 1GbE 吞吐复测；WSL/虚拟机测试只能验证功能，不能代表 LAN 上限。

### 14.3 稳健性修复（2026-11-19 晚）

- `MAX_CONTROL_FRAME = 64 MiB`（proto），DATA 帧仍校验 ≤ `MAX_DATA_FRAME`；接收端 `handle_conn` 与发送端 Verify/Complete 读取均用控制帧上限。
- keepalive 30s/10s；DATA 写超时 180s。
- 大栈：CLI main 64 MiB 线程 + tokio 16 MiB worker；GUI 同样把发送放到 64 MiB 栈线程，并在 `main()` 先把 tokio runtime 的 worker 栈设为 16 MiB 再交给 Tauri。
- `tune_stream` 教训：曾经因批量替换写出 `fn tune_stream(stream) { tune_stream(&stream); }` 无限递归，导致任何连接一建立就爆栈；现在函数体固定为 `set_nodelay(true)` + keepalive，不要再被脚本替换。
- 接收端目录延迟创建；单连接错误仅结束该连接（`eprintln!` 记录，不再发全局 Failed），靠 Verify/Resync 修复。

## 15. GUI 重写与多端适配（M2，2026-11-20 起）

### 15.1 决策

- **不兼容第三方协议**：握手、端口（53310/53311）、清单格式全部保持 LP/1 自有协议；未来若做互操作，另立独立模块，不污染主协议。
- **视觉基线**：Fluent Design / WinUI 3（颜色、圆角、层级、字体、动效），在 Windows 上贴近系统原生观感；macOS/Linux 沿用同一套 token，仅做字体/间距/快捷键的平台微调。
- **技术**：Tauri v2 + TypeScript/Vite，前端不引重框架（保持单 exe 小体积、启动快）；以「设计 token + 组件函数 + 页面模块」组织，后续可平滑替换为任意框架。

### 15.2 设计 token（规划稿；实现见 §16.7 与 `src/styles/fluent-tokens.css`）

| 类别 | token | 值（浅色 / 深色） |
| --- | --- | --- |
| 主色 | `--accent` | `#005FB8` / `#4CC2FF` |
| 页面底 | `--bg` | `#F3F3F3` / `#1F1F1F` |
| 卡片 | `--surface` | `#FFFFFF` / `#2B2B2B` |
| 描边 | `--border` | `#E1E1E1` / `#3A3A3A` |
| 文本 | `--text` / `--text-secondary` | `#1B1B1B` / `#F5F5F5`；`#5F5F5F` / `#B8B8B8` |
| 圆角 | `--radius-card` / `--radius-control` | 8px（卡片）/ 4px（控件） |
| 间距 | `--space-*` | 4/8/12/16/24/32（8px 网格） |
| 字体 | `--font` | `"Segoe UI Variable", "Segoe UI", system-ui, -apple-system, "Noto Sans CJK SC", sans-serif` |
| 动效 | `--dur-*` / `--ease-*` | 100/150/250ms；standard `cubic-bezier(0.8,0,0.2,1)`，尊重 `prefers-reduced-motion` |

### 15.3 布局与组件

- 顶部：应用图标 + 名称 + 本机「设备名 / 短 ID」胶囊。
> 实现已调整为两列（左：拖入区 + 待发送；右：附近设备 + IP 直连；设置/诊断独立页），以 §16.2 为准。
- 左列（主操作）：「发送」拖放区（支持点击选择）→ 已选内容摘要 → 「附近设备」列表（刷新按钮 + 设备卡，含首字母头像/名称/地址/发送按钮）→ 「IP 直连」（完整 IP 或尾号扫描）→ 「当前传输」（进度、速度、文件数、取消）。
- 右列（设置页，分节）：常规（显示名、保存目录）、网络（UDP/TCP 端口、并发流数、压缩策略）、关于（设备 ID / 复制 / 重置、版本、诊断折叠区）。
- 状态栏：最近一次操作结果 + 版本号。
- 组件清单：`Card`、`Field`、`Button`（primary/ghost/danger）、`DeviceItem`、`DropZone`、`Progress`、`Toast`/`StatusBar`、`Segmented`（主题：跟随系统/浅色/深色）。
- 空态/错误态必须有文字说明；所有操作有禁用态与加载态。

### 15.4 多端适配

| 平台 | 适配点 |
| --- | --- |
| Windows | Segoe UI Variable；自绘标题栏（无边框窗口，DWM 圆角/投影）；`Ctrl+,` 打开设置；拖放路径用 `onDragDropEvent` |
| macOS | 系统字体 `-apple-system`、更宽松的左右内边距、`Cmd+,`；窗口红绿灯区域留白 |
| Linux | 字体回退 Noto Sans/DejaVu；不用系统标题栏装饰假设；HiDPI 用 CSS 像素 |
| 窄窗口 | `< 900px` 单列：设置收进可折叠区；拖放区与设备列表保持可用 |
| 通用 | 深浅色跟随系统 + 手动覆盖；键盘可达（Tab/Enter/Esc）；高对比度 `prefers-contrast`；`prefers-reduced-motion` 关闭动画 |

### 15.5 验收

- 三端窗口 1040×760 默认、最小 820×560 不出现横向滚动/裁切。
- 深浅色切换即时生效且持久化（`config.theme`）。
- 拖入文件夹后设备列表可点击发送；接收进度/完成在「当前传输」卡片展示；错误有可读文案。
- 设置项保存后立即生效；重启保持。

### 14.4 断点续传 L1（2026-11-20）

- `crates/lanpipe-net/src/journal.rs`：`manifest_digest`（元数据稳定摘要）、journal 读写（JSONL，容忍坏行）、`JournalData{root_name, records}`。
- 协议：`Offer.manifest_digest`、`Accept.resume = ResumeState{completed, partial}`（`partial` 预留 L2）。
- 接收端：按摘要查 journal；只信任「目标文件存在且大小一致」的记录；复用 journal 头部记录的接收根名；未完成文件的 `.lp-part` 清理重传；启动接收会话时后台清理过期 journal（30 天）。
- 发送端：跳过 completed，进度以已完成字节/文件数初始化；Verify 时对已完成文件用接收端 journal 的 xxh64 比对。
- 测试：`journal` 单测 + `tests/resume.rs`（中途掐断接收端→重启→续传，断言单根、文件树一致、进度从已完成数起步、journal 存在）。
- 待办（L2）：`FileOffset` 单文件偏移续传、块级 bitmap。

### 14.5 小文件校验竞态修复（2026-11-23）

- 现象：10,000 个 1 KiB 小文件传输时（环回、4 流），发送端进度超过总数（17,260/10,000）、接收端进度回退，接收端报 `rename 失败 … 拒绝访问 (os error 5)` / `找不到指定的文件 (os error 2)`，最终 `远程主机强迫关闭了一个现有的连接 (os error 10054)`，目录里残留 786 个 `.lp-part` 与部分重复落盘。
- 根因：`Done` 走**新的独立连接**，而数据连接上的 `DATA`/`FileDone` 可能仍在接收端队列里。接收端原先只等 1 s（20×50 ms）就发 `Verify`，清单缺少尚未处理完的文件；发送端据此判定缺失并 `Resync` 重传，重传数据与仍在队列里的旧帧并发写同一文件 → 偏移冲突、rename 竞争、连接被重置。
- 修复：`crates/lanpipe-net/src/transfer.rs` 的 `Done` 分支改为**等所有文件落地**再出校验清单（`files_done < total_files` 时每 20 ms 轮询，最长 120 s 兜底）。发送端只在全部数据流成功后才发 `Done`，因此该等待不会引入死锁。
- 回归测试：`crates/lanpipe-net/tests/e2e.rs` 新增 `e2e_many_small_files_no_verify_race`（40 目录 × 150 个 128 B 文件，4 流；断言 `Received` 文件数/字节数、文件树一致、无 `.lp-part`）。用旧代码跑该测试会超时失败，修复后约 25 s 通过。
- 修复后本机环回实测（CLI 进程对进程、4 流）：2,000 × 1 KiB 用时 5.8 s（343 文件/s）；10,000 × 1 KiB 用时 14.8 s（676 文件/s），`.lp-part` 残留 0，接收端 `RECEIVED files=10000`。
- 桌面端复测（CLI 发送 → GUI 接收，经 LAN IP）：2,000 × 1 KiB 用时 3.5 s（≈571 文件/s），接收目录文件数 2,001（含单文件用例）、`.lp-part` 0。
- 本机测试注意：WSL2 的 localhost 转发（`C:\Program Files\WSL\wslrelay.exe`）会占用 `127.0.0.1:53311`；桌面端绑定 `0.0.0.0:53311` 时，发往 `127.0.0.1` 的连接会被转发进 WSL 里的旧接收端，表现为「发送端显示成功但 Windows 下载目录为空」。测 GUI 接收端要用本机 LAN IP（如 `192.168.100.5:53311`）。

## 16. M2 UI 设计（2026-11-20）

### 16.1 设计依据

- 采用 `ui-ux-pro-max` v2.0（194 条推理规则 / Fluent 2 官方风格 / WinUI 3 栈指南 / 预交付检查清单：SVG 图标、对比度 ≥4.5:1、焦点可见、尊重 reduced-motion、文本可重排、响应式 375/768/1024/1440）。
- 技术栈不变：Tauri v2 + TypeScript + Vite，原生 DOM + CSS 变量，不引前端框架。
- 规格文档 `docs/UI-DESIGN.md`；线框 `docs/ui/wireframe-send.png`、`wireframe-receive.png`、`wireframe-settings.png`、`wireframe-mobile.png`；生成脚本 `tools/make_wireframes.py`。

### 16.2 布局

- 桌面 ≥1024：标题栏 48px → 左 NavigationView 76px（发送/接收/历史/设置）→ 内容区（发送页两列：主区 + 360px 设备面板）→ 状态栏 28px。
- 640–1024：单列，左栏收为图标；<640（移动端预留）：底部 Tab，触控目标 ≥44px。
- 发送页：拖放区（唯一主视觉）+ 待发送列表 + 附近设备（刷新/发送）+ IP 直连（完整 IP 或尾号）。
- 接收页：未完成传输横幅（journal 存在时）+ 当前传输卡（进度/速度/剩余）+ 保存位置 + 最近接收。
- 设置页：设备 / 传输 / 网络 / 外观与语言 / 关于 五组。

### 16.3 断点续传的界面表达

续传自动触发（重发同目录 → `manifest_digest` 命中 → `Accept.resume` 跳过已完成）。UI 只提供可观测入口，不提供「继续」按钮：接收页「未完成传输」横幅（进度/来源/清除记录）、历史页「已中断」条目（`已完成/总数` + 「等待发送方继续」）、设置页「断点续传」开关 + 保留天数（默认开 / 7 天）。

### 16.4 模块化与 i18n 约定

- 目录：`api/`（唯一 invoke 边界）、`state/`、`layout/`、`views/`、`components/`、`i18n/`、`styles/`；**单文件 ≤300 行**。
- 视图只做「取状态 → 组合组件 → 绑事件」，不写样式细节、不直接 invoke。
- 语言包 `public/i18n/zh-CN.xml`（`<resources lang><string key>`），`src/i18n/loader.ts` 提供 `loadLocale/t/applyI18n`；key 命名 `area.component.role`；缺失回退中文并告警一次。
- 文案：名词/短句、无「请/您」、无解释、无 emoji；失败信息一行 + 诊断入口。
- Rust 侧用户可见错误统一 `{code, message}`，前端按 `error.<code>` 映射。

### 16.5 确认结果（2026-11-21）

- 布局：左导航 + 两列，设备面板右侧常驻；左右留白对称，页面内边距 24、区块间距 16/24、严格 8px 网格。
- 移动端（<640px）：底部 Tab；**不提供拖入**，主入口为「选择文件」「选择文件夹」两个按钮（≥44px），目录保留原结构。
- IP 直连：输入 1–3 位数字视为**短 ID**（IPv4 末段三位数，如 `005`），向本机所有子网 `*.NNN:53311` 并发探测；输入完整 `IP[:端口]` 直连。完整 UUID（`deviceId`）保留为完整 ID，设置页展示/复制，短 ID 变化不影响它。
- 语言包：`public/i18n/zh-CN.xml` + `t(key)`，仅中文，预留其它语言（见 UI-DESIGN §8）。
- 其余视觉细节以 `docs/UI-DESIGN.md` 与线框为准（用户仅作参考建议，最终以 Fluent 2 规范执行）。

### 16.6 实现状态（2026-11-21）

- 前端已按模块树重写（`src/`，单文件 ≤300 行）：`styles/tokens.css`（Fluent 2 token）、`styles/base.css`（48px 标题栏 / 76px 左导航 / 状态栏，<640px 底部 Tab）、`styles/components.css`、`styles/views.css`；`ui/dom.ts`（el/svgIcon/withFocusPreserved）、`ui/format.ts`；`i18n/index.ts`（XML 语言包加载 + `t()`）；`api/tauri.ts`（命令与事件类型）；`state/store.ts`（单一状态 + 事件折叠）；`layout/shell.ts`（应用骨架）；`actions.ts`（业务动作）；`views/send|receive|history|diagnostics|settings.ts`。
- 多语言：`public/i18n/zh-CN.xml`（当前仅中文），key 命名 `area.component.role`，占位符 `{name}`；新增语言只需加 XML 并在 `availableLocales` 注册。
- 交互：桌面拖放（`getCurrentWebview().onDragDropEvent` + 拖入高亮）、选择文件/文件夹、设备卡一键发送、IP 直连（短 ID 1–3 位扫全子网 / 完整 IP[:端口]）、接收页未完成横幅与保存位置、历史页（条目可展开详情）、诊断页、设置页（设备/传输/网络/启动/外观/关于）。
- 后端新增 `reveal_path` 命令（explorer/open/xdg-open，Windows 用 `CREATE_NO_WINDOW`）。
- 构建顺序：先 `npm run build`（产物进 `dist/`），再 `cargo build --release --features custom-protocol -p lanpipe`；顺序反了会嵌入旧前端。
- 标题栏右上角为「信息」按钮（原设置齿轮），点击弹出本机全部 IPv4（默认路由出口地址置顶，点击复制）；设置页仍从左侧导航进入。
- 截图验收改用 WebView2 CDP（`LANPIPE_CDP=9333` + `tools/ui-shot.mjs`）直接取页面渲染；`PrintWindow` 无法拍到 DWM 材质，仅用于窗口外框检查。

### 16.6.1 M2 前端实现与视觉打磨（2026-11-21）

**代码结构（单文件 ≤300 行）**

```
src/
  api/tauri.ts        # 命令与事件类型（camelCase 对齐后端）
  state/store.ts      # 状态容器 + 传输事件归并
  layout/shell.ts     # 标题栏/导航/状态栏骨架
  views/              # send / receive / history / settings 四页
  components/         # 页面内复用块（按需新增）
  ui/                 # dom / format / dropdown / stepper / theme
  i18n/index.ts       # XML 语言包加载与 t()
  styles/             # tokens / fluent-tokens / base / components / views
```

**设计 token 来源**：构建期用 `tools/gen-fluent-tokens.mjs` 从官方
`@fluentui/tokens`（Fluent 2 `webLightTheme`/`webDarkTheme`）生成
`src/styles/fluent-tokens.css`；品牌色保留 WinUI 3 默认 `#005FB8`/`#4CC2FF`
（与 Fluent brand `#0F6CBD` 的差异在生成脚本中显式注释）。改主题后需重新生成：

```
npm install -D @fluentui/tokens
node tools/gen-fluent-tokens.mjs
```

**为什么不用 OpenRapid/winui3**：10★、0 fork、最后提交 2025-06、仅一个
10.8KB `style.css`，无暗色主题、无 token 语义（硬编码颜色），视觉为旧 Fluent；
作为底座会限制暗色与多端适配，故只做评估不引入。

**控件实现**：按钮/输入框/开关/滑杆为自有 CSS（Fluent 2 状态与阴影）；
ComboBox 用 `src/ui/dropdown.ts`（键盘 ↑↓/Enter/Esc、点外部关闭、选中勾）；
NumberBox 用 `src/ui/stepper.ts`（隐藏原生 spinner）；主题用
`src/ui/theme.ts`（`data-theme` + 手动/跟随系统）。

**动效**：页面进入 150ms、下拉/气泡 150ms、toast 250ms，
统一 `cubic-bezier(0.8, 0, 0.2, 1)`；`prefers-reduced-motion` 全关。

**验收截图（应用渲染，非屏幕截取）**：设置 `LANPIPE_CDP=9333` 启动后：

```
node tools/ui-shot.mjs 9333 docs/shot.png [0-3] [--tall]
node tools/ui-eval.mjs 9333 "@expr.js"   # 在页面内执行表达式
```
- 发送页布局固定为三行两列（head / drop|devices / staged|direct），右列分别与拖入框、待发送卡顶对齐；动效严格按 Fluent 2 motion：100/200/250ms，standard / decelerate 缓动；页面入场动画只在路由切换时播一次，数据刷新不重播（`.content.view-enter`），`setPeers` 无变化不通知。

## 16.7 Windows 11 视觉与材质规范（2026-11-21）

### 16.7.1 参考来源

- **WinUI 3 应用通用做法**：入场动画编排（淡入 400ms + 上移 500ms，子区块 80–100ms 依次入场，卡片 scale 0.94→1）；系统材质用 Mica/MicaAlt/Acrylic/AcrylicThin 控制器，支持 Tint/Luminosity/Fallback 并跟随主题与窗口激活状态；选择条类控件用 83ms 画刷过渡。
- **微软文档**：[Mica material](https://learn.microsoft.com/en-us/windows/apps/design/style/mica)、[Acrylic material](https://learn.microsoft.com/en-us/windows/apps/design/style/acrylic)、[Page transitions](https://learn.microsoft.com/en-us/windows/apps/develop/motion/page-transitions)。
- **官方 Fluent 2 token**：`@fluentui/tokens`（构建期生成 CSS 变量，见 §16.6）。

### 16.7.2 材质分层（实现）

| 层 | 材质 | 实现 |
| --- | --- | --- |
| 窗口底 | Mica（Windows 11 build ≥ 22000）/ Acrylic（Win10 1809+ build ≥ 17763）/ 纯色 | Tauri `unstable` + `transparent(true)` + `Window::set_effects(EffectsBuilder)`；`LANPIPE_BACKDROP=mica|acrylic|none` 可强制覆盖 |
| 内容页面 | 80% `--bg`（浅色/深色一致） | `.content` |
| 标题栏 | 74% surface + `blur(30px)` | `.titlebar` |
| 左侧导航 | 浅色 90% / 深色 66% surface + `blur(30px)`；状态栏 66% | `.nav` / `.statusbar` |
| 内容卡片 | 92% surface（悬停 96%，无 `backdrop-filter`） | `.card` |
| 拖入框 | 70% surface | `.dropzone` |
| 列表行 / 设备卡 | 80% surface | `.list-row` / `.device` |
| 浮层（下拉、信息气泡、Toast） | 100% surface（不透明，不用 `backdrop-filter`） | `.dd-pop` / `.info-pop` / `.toast` |

- 启动时由 `backdrop_info` 命令返回实际生效材质（mica / acrylic / none），前端写 `document.documentElement.dataset.backdrop`；不支持材质时不加属性，保持不透明 `--bg`，**绝不出现透明露底**。
- 降级条件（微软文档）：透明效果关闭、节电模式、低端设备、窗口失焦、系统版本不足时，材质退化为纯色——前端不感知，靠不透明兜底。
- **禁则**：不叠多层亚克力；桌面亚克力只用于浮层，不用于大面积背景；不在亚克力上放 accent 文字；相邻亚克力面板避免拼接出缝。

### 16.7.3 动效

| 场景 | 时长/延迟 | 缓动 |
| --- | --- | --- |
| 页面切换：容器淡入 | 400ms | decelerate |
| 页面切换：区块上移 20px | 500ms | decelerate |
| 子区块级联 | 标题 0 / 拖入框 60ms / 待发送 120ms / 设备卡 140ms / IP 卡 220ms | decelerate |
| 卡片入场 | 400ms，scale 0.94→1 | decelerate |
| 移动端 Tab 切换 | 250ms，水平 ±24px | decelerate |
| 控件 hover / pressed / 画刷 | 83–100ms | standard |
| 下拉 / 气泡 / Toast | 200–250ms | decelerate |
| 导航指示条 | 延迟 200ms 后 300ms 滑动 | standard |

- 只在**路由切换**时播放入场（`.content.view-enter`），数据刷新（6s 设备轮询、进度）不重播；`prefers-reduced-motion` 全部关闭。

### 16.7.4 基础视觉

- 字体：`Segoe UI Variable Text` → `Microsoft YaHei UI`；正文 13/20，页标题 26/32，卡片标题 14/20。
- 圆角：控件 4、卡片 8、浮层 8、胶囊 999。
- 控件高：32（dense）/ 40（舒适）；触控目标 ≥ 44。
- 阴影：card `shadow2`、hover `shadow4`、flyout `shadow16`（来自 Fluent token）。

### 16.7.5 移动端（Fluent 2 移动端适配）

- 断点：`<640` 移动端；`640–1024` 单列桌面；`≥1024` 两列。
- `<640`：单列、页面左右 16、底部 Tab 56（+ 安全区）、Tab 栏亚克力（70% surface + blur40）、页头 44 粘性、列表行 56、触控目标 ≥ 44、Toast 在 Tab 上方、切换 Tab 水平滑动、卡片圆角 8、**没有拖入**（只保留选择文件/文件夹）。
- 高对比 / 减少动效：跟随系统，不做强制动画。

### 16.7.6 验收清单

1. 不支持材质的环境（远程桌面、透明效果关闭）不出现透明露底，正文对比度 ≥ 4.5:1。
2. 亚克力只出现在标题栏、导航、卡片、浮层；不出现相邻亚克力接缝。
3. 页面动画只在切页触发；6s 轮询不重播；`prefers-reduced-motion` 下静止。
4. 375×812 无横向滚动，触控目标 ≥ 44。
5. 深色/浅色下卡片、浮层文字均可读。

### 16.7.7 无边框窗口与浮层层级（2026-11-21）

- 窗口 `decorations(false)` + `transparent(true)`，系统标题栏去掉，标题栏/窗口按钮由前端自绘：
  - 拖动：`data-tauri-drag-region`（标题栏空白、品牌区、spacer），需权限 `core:window:allow-start-dragging`；
  - 双击标题栏空白 = 最大化/还原；窗口按钮 = 最小化 / 最大化还原 / 关闭（`core:window:allow-minimize|allow-toggle-maximize|allow-close|allow-is-maximized`）；
  - 关闭按钮 hover 用 `#C42B1C`（Windows 标准危险色）。
- 外框：
  - `DwmExtendFrameIntoClientArea(hwnd, {1,1,1,1})` 让 DWM 为无边框窗口绘制柔和阴影；
  - `DWMWA_BORDER_COLOR = DWMWA_COLOR_NONE(0xFFFFFFFE)` 去掉生硬的 1px 边框线；
  - `DWMWA_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND(2)`（Win11 圆角），CSS `.app-root { border-radius:8px; overflow:hidden }` 兜底，最大化时归零。
- 层级规则（重要）：
  - **卡片/列表不要加 `backdrop-filter`/`transform`**：会创建层叠上下文，把内部浮层闷在卡片里；
  - 下拉浮层 portal 到 `document.body`，`position: fixed` + `z-index: 1300`，打开时按按钮 rect 定位，视口不足时向上翻转，监听 resize/scroll 重新定位；
  - 信息气泡 `z-index:1100`（标题栏 `z-index:40`）、Toast `z-index:1200`。
- 降级：`LANPIPE_BACKDROP=mica|acrylic|none` 可强制材质；`window_shadow` 命令返回当前是否系统阴影。

- 老系统圆角兜底（2026-11-21 补充）：
  - Win11（build ≥ 22000）用 `DWMWA_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND` 系统圆角；
  - Win10/Server（< 22000）DWM 不支持圆角，用 `CreateRoundRectRgn(0,0,w+1,h+1,16,16)` + `SetWindowRgn` 给窗口本身裁 8px 圆角（最大化时 `SetWindowRgn(hwnd, 0, 1)` 去掉），并在 `WindowEvent::Resized | ScaleFactorChanged` 时重算；
  - `.app-root { border-radius:8px; overflow:hidden }` 作为内容层裁切，`body` 保持透明，圆角外就是桌面/材质，避免四角出现底色方块。
- 标题栏按钮（2026-11-21 补充）：
  - 悬停高亮用伪元素 `::before { inset:6px 5px; border-radius:4px }`（Win11 风格圆角内缩高亮），关闭按钮 `#C42B1C`；
  - 图标统一 15px、`stroke-width:1.4`，且 `position:relative; z-index:1` 保证盖在悬停底色之上（否则绝对定位的 ::before 会盖住图标）。
- 材质分层（2026-11-21 最终）：
  - `body` 完全透明；`.app-root` 铺 28% 内容层；标题栏 42%、导航/状态栏 22%、卡片 72%、拖入区 40%、列表行 58%；
  - 浮层 92%→不透明（`var(--surface)`）保证可读；无 `data-backdrop` 时全部回退纯色。

## 16.8 M1 系统集成（2026-11-21）

- **防火墙一键放行**（`apps/desktop/src-tauri/src/firewall.rs`）：
  - 规则名 `LanPipe`（程序）/ `LanPipe-UDP`（53310）/ `LanPipe-TCP`（53311）；
  - 状态检测：`netsh advfirewall firewall show rule name=<name>`（`CREATE_NO_WINDOW`）；
  - 放行：把 PowerShell 脚本写到 `%TEMP%\lanpipe-firewall.ps1`（3×delete + 3×add，`profile=any`），再用 `ShellExecuteW(runas)` 启动 `powershell -File`，轮询状态最多 12s，连续两次成立才返回成功；
  - 已有规则直接返回，避免重复 UAC 与 delete/add 竞态；
  - UI：设置 → 网络 → 「放行防火墙」+ 状态文本（已放行/未放行/未知）。
- **托盘**（`build_tray`，tauri features `tray-icon`/`image-png`）：
  - 托盘菜单：显示主界面 / 退出 LanPipe；左键单击托盘 = 显示窗口；
  - 关闭窗口 = 收进托盘（`WindowEvent::CloseRequested` → `api.prevent_close()` + `window.hide()`），真正退出走托盘菜单或任务管理器。
- **开机自启**（`autostart_enabled` / `autostart_set`）：
  - 写 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` 的 `LanPipe` 值 = 当前 exe 路径，删除即取消；
  - UI：设置 → 启动 → 「开机时启动 LanPipe」开关（只影响当前用户）。
- **i18n 检查**：`node tools/check-i18n.mjs` 对比 `t("...")` 与 `public/i18n/zh-CN.xml`，输出 missing/unused（当前 used=116 / defined=136 / missing none）。
- 注意：前端改动必须先 `npm run build` 再 `cargo build`，否则 dist 内嵌的仍是旧资源。

## 16.9 诊断页与单实例（2026-11-21）

- 导航第 5 项「诊断」（桌面左导航 / 移动端底部 Tab，共 5 个），把 `AGENT §4.2` 里的诊断诉求先做成一页可复制的最小版本。
- 后端 `diagnostics` 命令（`main.rs` + `net::interface_details`）返回：
  - 概览：版本、系统 Build、窗口材质（mica/acrylic/none）、短 ID、完整 ID、配置文件路径、状态目录 + 续传记录数；
  - 网络：逐块网卡（名称 / IPv4/前缀 / 掩码 / 短 ID）、监听端口（实际绑定值）、发现开关、并发流、防火墙状态、接收目录；
  - 附近设备：当前已知对端（名称 + `#短ID · addr`）。
- 前端：`src/views/diagnostics.ts`（单文件 <300 行），「刷新」重新拉取，「复制诊断信息」把整份 JSON 写进剪贴板（`toast.diagnostics.copied`）。
- 单实例：`tauri-plugin-single-instance`（必须是第一个 plugin），第二次启动只聚焦已有主窗口，不新开进程；CLI 发送模式（`--send`）在已有实例运行时会被吞掉，属已知限制。
- 历史条目详情：行可点击/回车展开（方向、设备、内容、时间、状态、失败原因），`aria-expanded` + 单文件 <300 行；
- 后续可扩展：发现报文、端口连通性自检、一键导出 zip。

## 16.10 近期补充（2026-11-21 晚）
- 诊断页概览新增「构建时间」（`build.rs` 写 `OUT_DIR/built_at.txt`，`diagnostics.builtAt`），用于确认客户端实际运行的版本；改完前端必须重新 `cargo build` 才会刷新该时间。

- 导航五页：发送 / 接收 / 历史 / 诊断 / 设置；`src/views/diagnostics.ts`（约 150 行）用一张 `diagnostics` 命令拉全部信息。
- 历史条目可展开：方向/设备/内容/时间/状态/失败原因；`aria-expanded`，移动端单列。
- 设置页新增「启动」分组（开机自启开关）、网络分组底部防火墙状态与放行按钮。
- 后端命令补充：`diagnostics`、`firewall_status`、`firewall_allow`、`firewall_elevated`、`autostart_enabled`、`autostart_set`、`backdrop_info`、`window_shadow`。
- 单实例：`tauri-plugin-single-instance`，二次启动聚焦已有窗口；关闭窗口收进托盘。
- i18n：`node tools/check-i18n.mjs`（missing 必须为 0；unused 仅提示）。

### 16.7.8 WebView2 透明回归与自动回退（2026-11-21 查证）

**现象**：Win11 上整窗发灰、内容区像盖了一层灰纸，而自绘标题栏/导航反而透得出来；同一份 CSS 在本机（Windows Server 2022 / WebView2 157）表现正常。

**根因（微软 issue 已确认，不是 CSS 分层问题）**：

- `MicrosoftEdge/WebView2Feedback#5481`（已关闭）：WebView2 Runtime 自 **145.x** 起丢失窗口透明，控件会绘制一层随 `COREWEBVIEW2_PREFERRED_COLOR_SCHEME` 派生的不透明底板。
  - 144.0.3719.82 正常；146.0.3804.0 canary 仍坏；
  - **146.0.3837.0 canary / 145.0.3800.36 beta 已修复**（微软 prija-microsoft 确认）。
- `MicrosoftEdge/WebView2Feedback#5752`（open）：stable **154.0.4258.62** 再次回归。即使
  `ICoreWebView2Environment10::CreateCoreWebView2ControllerWithOptions` +
  `ICoreWebView2ControllerOptions3::SetDefaultBackgroundColor(A=0)`（创建前）
  与 `ICoreWebView2Controller2::put_DefaultBackgroundColor(A=0)`（创建后）都设透明，
  控件仍绘制不透明、随主题派生的底色；`SetTheme("light")` 会改变底板颜色 → 证明 alpha=0 被忽略。
  CDP `Emulation.setDefaultBackgroundColorOverride({a:0})` 与 `--disable-gpu` 都无效。宿主即 Tauri v2 / wry。
- 结论：**凡是 WebView2 145.x / 154.x（未打补丁的 stable），窗口透明不可用**；此时任何 `transparent(true)` + CSS 半透明都会被一层不透明底板盖住，表现为「整页发灰、只有我们自己画的层透」。

**本项目的处理**：

- `apps/desktop/src-tauri/src/main.rs`
  - `fn webview_runtime() -> Option<String>`（`tauri::webview_version().ok()`）；
  - `fn transparency_regressed() -> bool`：major 为 `145` 或 `154` 时返回 true；`LANPIPE_TRANSPARENCY=force` 可强制认为可用（调试用）；
  - `apply_backdrop()` 开头检测：命中则 `window.set_effects(None)`、返回 `"none"`，日志
    `backdrop: webview2 <ver> paints an opaque theme-derived base (#5752), fallback to solid`；
  - `diagnostics` 增加 `webviewVersion` / `transparencyRegressed`，诊断页显示「WebView2 版本」「窗口透明 可用/运行时缺陷，已回退纯色」。
- 回退时 UI 自动变成纯色（`data-backdrop` 不设置 → `materials.css` 不生效），与 app 主题一致，不再出现灰纸。
- 微软修复后无需改代码：检测不再命中即自动恢复 Mica/Acrylic。

**材质透明度规则（用户 2026-11-21 确认，深浅一致）**：

| 区域 | 不透明度 | 说明 |
|---|---|---|
| Tab / 左导航 | 90% | 比页面更实，保持可读 |
| 页面内容 | 80% | 比 Tab 更透，让材质透出 |
| 标题栏 | 90% + 压深 10%（深色 14%） | 与 Tab 同透明度，但底色更深一档 |
| 状态栏 | 90% | 与 Tab 一致 |
| 卡片 / 列表 | 92% / 80% | 高不透明，文字优先 |
| 浮层 | 100% | 不透明，避免透出下层文字 |

**排查建议**：遇到「材质没生效」先看诊断页的 `WebView2 版本` 与 `窗口透明`；再看 `窗口材质` 是 `mica` / `acrylic` / `none`。可用 `LANPIPE_BACKDROP=mica|acrylic|none` 强制材质、`LANPIPE_TRANSPARENCY=force` 强制透明做对照。

### 16.7.9 材质分层：Win10 / Win11 分开（2026-11-21 官方取值）

Win10 用 Acrylic、Win11 用 Mica，观感差别很大，`src/styles/materials.css` 按 `data-backdrop` 分成两套：

**Acrylic（Win10，build ≥ 17763）—— 保持已确认的方案**

| 区域 | 取值 |
|---|---|
| 页面内容 | `--bg` @ 80% |
| Tab / 导航 | `--surface` @ 90% |
| 标题栏 | `--surface` @ 90% + 黑 10%（深色 14%） |
| 状态栏 | `--surface` @ 90% |
| 卡片 | `--surface` @ 92%（hover 96%） |

**Mica（Win11，build ≥ 22000）—— 改为 Windows 11 设置页做法**

| 区域 | 浅色 | 深色 |
|---|---|---|
| 页面 | 透明（Mica 直接透出） | 透明 |
| Tab / 导航 | `#80FFFFFF`（LayerFillDefault） | `#0AFFFFFF`（4% 白） |
| 标题栏 | 同 Tab + 黑 6% | 同 Tab + 黑 12% |
| 状态栏 | 同 Tab | 同 Tab |
| 卡片 | `#B2FFFFFF`（CardBackgroundFillColorDefault） | `#0DFFFFFF` |
| 卡片描边 | `#0F000000`（CardStrokeDefault） | `#1A000000` |

关键教训：**不要把 `--bg` 调 alpha 叠在 Mica 上**。Mica 已按壁纸取色，叠一层带色相的低透明度页面色会变成脏灰；官方做法是页面透明 + 纯白/纯黑 alpha 层（LayerFill / CardBackgroundFill / CardStroke）。

**主题与系统不一致时（关键修复）**：早期做法是「应用主题 ≠ 系统主题就退回纯色」，结果浅色界面 + 深色系统时完全没有材质（用户看到的就是"没有透明"）。现在改为**按应用主题选择 Mica 变体**：`backdrop_apply(mode)` 在 build ≥ 22000 时用 `Effect::MicaLight` / `Effect::MicaDark`（对应 DWM 的浅色/深色 Mica），不再依赖系统主题；前端 `src/ui/theme.ts` 的 `refreshMaterial(mode)` 在主题切换后重新调用该命令并写回 `data-backdrop`。Acrylic（Win10）无浅深变体，保持原样。

参考：
- Color in Windows（分层：越不重要越深、越重要越亮）：<https://learn.microsoft.com/windows/apps/design/signature-experiences/color>
- Fluent 颜色 token 与取值（LayerFillDefault `#80FFFFFF`/`#4D3A3A3A`、CardBackgroundFillDefault `#B2FFFFFF`/`#0DFFFFFF`、CardStrokeDefault `#0F000000`/`#1A000000`）：<https://learn.microsoft.com/visualstudio/extensibility/ux-guidelines/theme-color-token-reference>

### 16.11 M3 打包与分发（2026-11-22）

**打包入口**：`build.bat package` / `build.bat package publish`，内部调用 `tools/package.ps1`。**所有最终产物统一输出到仓库根目录 `artifacts/`**（`.gitignore` 已忽略），命名固定：`LanPipe_<version>_x64_zh-CN.msi`（+ `.msi.sig`）、`LanPipe_<version>_x64-windows.exe`、`LanPipe_<version>_x86_64-linux`、`lanpipe-cli_<version>_x86_64-linux`、`LanPipe_<version>_arm64-android-debug.apk`、`latest.json`。

- 用法：`powershell -File tools/package.ps1`（默认 `msi,exe`）；`-Bundles msi,exe,linux,android,portable,all`；`-SkipFrontend`、`-Clean`、`-OutDir`；`-Publish -Url` 额外生成 `latest.json`。
- **MSI（主交付）**：`bundle.targets = ["msi"]`、`bundle.windows.wix.language = ["zh-CN"]`，构建产物位于 `target/Windows_x86_64_target/release/bundle/msi/`（2026-12-18 缓存统一前为 `target/release/bundle/msi/`，见 §16.40），脚本复制为 `artifacts/LanPipe_<version>_x64_zh-CN.msi`（约 4.0 MB）。
  - 安装位置 `C:\Program Files\LanPipe`（perMachine，需要管理员），带卸载快捷方式与「应用和功能」条目；
  - 版本信息来自 `tauri.conf.json` 的 `version` + `bundle.publisher/copyright/shortDescription/longDescription/licenseFile`；
  - 实测：`msiexec /i ... /qn` → 安装成功、`lanpipe.exe` 可运行、`msiexec /x {ProductCode} /qn` → 卸载干净。
- **独立 exe / Linux / Android**：均由 `tools/package.ps1` 收集到 `artifacts/`：Windows 独立 exe 直接分发（需 WebView2 Runtime）；Linux 桌面二进制与静态 CLI 由 `tools/build-linux.ps1` 构建；Android 用 `npx tauri android build --apk --debug --target aarch64` 构建 debug APK（尚未做 release 签名）。不再默认打便携 zip（`-Bundles portable` 仍可用）。
- **NSIS（per-user）**：配置保留（`installMode=currentUser`、简中/英文、installerIcon、startMenuFolder），但本机 `setup.exe /S` 返回 0 且不落盘（临时目录改为可写目录后才不报 NSIS Error），暂不作为交付；待查 Tauri NSIS 静默模式的 abort 原因。
- 打包注意：先 `npm run build` 再 `npx tauri build`；`cargo` 需在 PATH；首次打包下载 WiX/NSIS 到 `%LOCALAPPDATA%\tauri`。

### 16.12 自动更新（M3 骨架，2026-11-22）

- 依赖：`tauri-plugin-updater = "2"`；`main.rs` 注册 `.plugin(tauri_plugin_updater::Builder::new().build())`（放在单实例插件之后）。
- 配置：`tauri.conf.json` → `plugins.updater = { pubkey, endpoints: [...], windows: { installMode: "passive" } }`；`pubkey` 是 `.keys/lanpipe-updater.key.pub` 的 base64 内容。
- 命令：`#[tauri::command] async fn check_update(app) -> Result<Option<UpdateInfo>, String>`，内部 `app.updater()?.check().await`；`Ok(None)`=已是最新，`Err`=网络/配置问题；`UpdateInfo{version, notes, date}`。
- 前端：`api.checkUpdate()` → 设置页「关于」卡里的「检查更新」按钮 + 状态文本（`当前版本/正在检查/发现新版本/已是最新版本/检查失败，请稍后重试`）+ 失败 toast。
- 密钥与签名：
  - 开发密钥 `.keys/lanpipe-updater.key`（口令 `lanpipe-dev-key`），`.gitignore` 已忽略 `.keys/`；
  - 正式发布换新密钥，CI 里用 `TAURI_SIGNING_PRIVATE_KEY`、`TAURI_SIGNING_PRIVATE_KEY_PASSWORD`；
  - `tools/publish-release.ps1` 调 `tauri signer sign` 生成 `.sig` 并写 `latest.json`。
- 端到端（本地）：改版本（`tauri.conf.json` + workspace `Cargo.toml`）→ `npm run build` → `npx tauri build --bundles msi` → `tools/publish-release.ps1 -Installer ... -Version ... -Url ...` → 上传 MSI 与 `latest.json`。
- 端到端（CI，推荐）：`git tag vX.Y.Z && git push origin vX.Y.Z` → `.github/workflows/release.yml` 校验 tag 与 `tauri.conf.json` 版本一致、校验两个 Secret 存在 → Windows 构建 MSI（zh-CN）与独立 exe，签名生成 `.msi.sig` 与 `latest.json`（UTF-8 **无 BOM**）；Linux 构建桌面二进制与静态 CLI → 创建 GitHub Release 上传六项资产（msi、msi.sig、exe、latest.json、桌面二进制、CLI）。
- `plugins.updater.endpoints` = `https://github.com/MoChen2749/LanPipe/releases/latest/download/latest.json`（GitHub Release 的永久最新地址），`windows.installMode = passive`。
- `tools/publish-release.ps1` 已支持 CI：私钥文件不存在时从环境变量 `TAURI_SIGNING_PRIVATE_KEY` 读取内容写临时文件，并在调用 `tauri signer sign` 前临时清除该变量（signer 不允许 `--private-key` 与 `--private-key-path` 同时出现）；`latest.json` 用 `WriteAllText` + 无 BOM UTF8 写出（serde_json 不接受 BOM）。
- 当前状态（2026-11-27）：`v0.1.0`、`v0.1.1`、`v0.1.2` 均已发布。从 v0.1.2 起发行形态改为单文件二进制优先，Release `v0.1.2` 实测资产共 6 个：`LanPipe_0.1.2_x64_zh-CN.msi` 3,985,408 B、`.msi.sig` 436 B、`LanPipe_v0.1.2_x64-windows.exe` 10,486,784 B、`latest.json` 881 B、`LanPipe_v0.1.2_x86_64-linux` 8,575,656 B、`lanpipe-cli_v0.1.2_x86_64-linux` 1,078,088 B；不再产出便携 zip、deb、AppImage（`latest.json` 仍指向 MSI，自动更新「检查更新」依赖它）。
  - 验证：Linux CLI 为 `static-pie` 静态 ELF，`--help` 正常；Linux 桌面二进制在 WSLg/Xvfb 下启动并创建 1040×760 窗口（仅 `dbus-launch`/多播组告警，属 WSL 环境）；已安装的 `0.1.1` 点「检查更新」返回「发现新版本 0.1.2」。
  - 清理：旧 Release 与试错 Actions 运行记录无法删除——仓库只有 SSH 推送权限、无 PAT/gh CLI，未认证 `DELETE /releases/tags/v0.1.0` 返回 404；按用户「删不了就算了」保留。
- 升级链路实测（2026-11-26）：安装 `v0.1.0` → 「检查更新」显示「发现新版本 0.1.1」（`docs/screenshots/update-found.png`）；覆盖安装 `v0.1.1` MSI 后 `ProductVersion=0.1.1`、界面显示「版本 0.1.1」且「检查更新」为「已是最新版本」（`docs/screenshots/update-upgraded.png`）。当前 UI 只做检测与提示，不下发下载/自动安装（tauri-plugin-updater 的 download/install 未接）。
- 发布工作流踩坑：Windows PowerShell 5.1 的 `Get-Content` 默认按 ANSI 读文件，`tauri.conf.json` 含中文时 `ConvertFrom-Json` 会失败，必须加 `-Encoding UTF8`；`tauri signer sign` 不允许同时给 `--private-key` 与 `--private-key-path`。
- 待做：自动下载并静默安装更新（`updater.download`/`install` + 重启）、正式签名密钥替换、MSI 代码签名。
- 版本节奏：`0.1.0`（2026-11-26 首发，Windows MSI/自动更新）；`0.1.1` 增加 Linux 构建与 deb 发布；`0.1.2` 发行形态改为 MSI + 独立 exe + Linux 桌面/CLI 单文件二进制。

### 16.13 Linux 多端构建与平台隔离（2026-11-26）

**构建脚本**
- `tools/build-linux.sh`：Linux 原生 / WSL / 容器 / CI 通用。命令 `deps | cli | desktop | bundle | all | clean`；环境变量 `SKIP_FRONTEND=1`、`BUNDLES=deb,appimage`（默认）、`CLI_TARGET=<triple>`（设置后按指定 triple 构建静态 CLI，供 CI 用 musl 产出单文件）。`deps` 检查 `cc/pkg-config/cargo/rustc` + `gtk+-3.0`、`webkit2gtk-4.1`、`javascriptcoregtk-4.1`、`libsoup-3.0`、`ayatana-appindicator3-0.1`、`librsvg-2.0` + `patchelf/file/dpkg-deb`，缺依赖时打印 Debian/Fedora/Arch 安装命令。`desktop` 产物 `dist-linux/lanpipe`；`bundle` 仅本地验证用（发行不再产出 deb/AppImage）。
- `tools/build-linux.ps1`（Windows 入口，UTF-8 **带 BOM**）：`-Command cli|desktop|bundle|deps`、`-Distro <WSL 发行版>`。
  - `cli` 不需要 WSL：`rustup target add x86_64-unknown-linux-musl`，用 rust 自带 `rust-lld`（`<sysroot>/lib/rustlib/x86_64-pc-windows-msvc/bin/rust-lld.exe`）配 `CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=<rust-lld>`、`RUSTFLAGS="-C link-self-contained=yes -C linker-flavor=ld.lld"` 交叉编译，产物静态 ELF（约 1.0 MB），校验 ELF 魔数并打印 size/sha256。
  - `desktop/bundle/deps` 经 `wsl.exe -d <Distro> -u root -- bash -lc` 调用 `build-linux.sh`，路径转 `/mnt/<drive>/...`。
  - PowerShell 5.1 会把原生命令的 stderr 当 `NativeCommandError` 并让脚本以 1 退出，脚本里已设 `$ErrorActionPreference = "Continue"` 并显式 `exit 0`。

**桌面端平台隔离**（此前代码只能在 Windows 编译）
- `Cargo.toml`：`windows-version = "0.1"` 移到 `[target.'cfg(windows)'.dependencies]`。
- `main.rs`：`#[cfg(windows)] mod firewall;`，非 Windows 提供同名 stub（`status()=true`、`is_elevated()=true`、`allow()=Ok(true)`）；新增 `fn os_build() -> u64`（Windows 读 `windows_version::OsVersion`，其他平台 0）替换 4 处直接调用；`DwmMargins`、`#[link(name="user32")]`、`#[link(name="dwmapi")]`、`tune_window_frame`、`mica_effect`、`backdrop_candidates` 全部 `#[cfg(windows)]`（非 Windows no-op）；`window_shadow()` 用 `os_build() >= 22000`。
- `settings.rs`：`default_download_dir` 在 `app.path().download_dir()` 失败时退回 `$HOME/Downloads`（不存在用 `$HOME`）再拼 `LanPipe`，避免无 XDG 环境启动失败。
- 中文字体：`src/styles/fluent-tokens.css` 的三处 `--font` 末尾加 `'Noto Sans CJK SC', 'Noto Sans SC', 'Source Han Sans SC', 'WenQuanYi Micro Hei'`；`tauri.conf.json` 的 `bundle.linux.deb.depends = ["fonts-noto-cjk"]`，避免缺字形显示方块。

**验证结果**
- Windows：`cargo check -p lanpipe` 通过；
- Linux：WSL2 Ubuntu 24.04 内 `SKIP_FRONTEND=1 bash tools/build-linux.sh desktop` 4m19s 通过，`dist-linux/lanpipe` 8.5 MB，WSLg 中启动成功（settings/net/window/tray/page_load 全 OK），`docs/screenshots/linux-wslg.png` 为中文正常渲染的截图；
- deb：`LanPipe_0.1.0_amd64.deb` 曾在 v0.1.1 构建并发布；v0.1.2 起不再产出 deb/AppImage，Linux 只发布单文件二进制（AppImage 因下载 `AppRun`/`linuxdeploy` 失败从未验证）。
- 截图方法（WSL 无 X 抓图能力时）：`Xvfb :99 -screen 0 1100x820x24 -extension GLX`，应用以 `setsid env DISPLAY=:99 GDK_BACKEND=x11 WEBKIT_DISABLE_COMPOSITING_MODE=1 GDK_GL=disable LIBGL_ALWAYS_SOFTWARE=1 ./dist-linux/lanpipe` 启动，再 `DISPLAY=:99 import -window root shot.png`；WSLg 直接抓 `:0` 会报 `Resource temporarily unavailable`。注意 bash 里 `"$@"` 必须放在 `env` 之后，写成命令前缀会导致 `command not found`。
- CI：`ci.yml` 的 `linux` 作业（ubuntu-24.04）跑 deps、cli、`cargo test`、desktop 构建；`release.yml` 的 `linux` 作业（ubuntu-24.04）用 `CLI_TARGET=x86_64-unknown-linux-musl` 构建静态 CLI 与桌面二进制，复制为 `LanPipe_<tag>_x86_64-linux`、`lanpipe-cli_<tag>_x86_64-linux` 后追加到同一 Release，不再构建 deb。
- 已知限制：WSL2 的 `wslrelay.exe` 占用 `127.0.0.1:53311`，本机测桌面接收端要用 LAN IP；Linux 桌面窗口为普通 GTK 外观，无 Mica/Acrylic。
### 16.15 Android 端启动计划（2026-11-28）

目标：在 Windows/macOS/Linux 之外增加 Android 客户端，复用现有 Rust 传输核心（crates/lanpipe-net + crates/lanpipe-proto），前端继续用 Tauri WebView 渲染，UI 保持 Fluent 2 观感而不是 Material 默认风格。调研结论见 docs/mobile/ANDROID-RESEARCH.md、docs/mobile/ANDROID-UI.md、docs/mobile/ANDROID-BUILD.md。

**可行性结论**
- Tauri v2（本机 CLI 2.12.5）已支持 Android：`tauri android init/dev/build/run`。传输核心无平台专属 API，可交叉编译；成本在桌面耦合隔离与原生 Kotlin 桥接。
- 版本：JDK 17、compileSdk/targetSdk 37、minSdk 24、Gradle 9.6.1 wrapper（腾讯镜像）；SDK 根 `F:\Android\android-sdk`，NDK `30.0.14904198`（Tauri 推荐 27.0.12077973，若链接失败再降级）。
- WebView 差异（关键）：Android 系统 WebView 不支持 `transparent`（tauri issue #9408，会白屏），无 Mica/Acrylic/无边框/托盘/单实例/updater；文件选择返回 `content://`；后台限制导致 WebView 约 5 分钟后定时器节流，进度必须由 Rust 侧推送。
- 插件可用性：dialog 可用；single-instance、updater、autostart、tray 仅桌面，需要 `#[cfg(desktop)]` 隔离。

**施工拆分**
- task-11 核心接入：`[lib] crate-type = ["staticlib","cdylib","rlib"]` + `lib.rs`（`#[cfg_attr(mobile, tauri::mobile_entry_point)]`）+ `mobile.rs` 钩子 + 桌面能力 cfg 门控。
- task-12 前端适配：`src/platform.ts`、`src/styles/android.css`、`src/ui/android-insets.ts`、`src/ui/sheet.ts`、底部 5 项 Tab、桌面元素隐藏、i18n 新增 key。
- task-13 原生桥接：Manifest 权限（多播/通知/前台服务）、`MainActivity` edge-to-edge 与返回键、`MulticastLock`、前台服务、SAF 选择后拷入私有目录再交给 `start_send`。

**风险**
- Android 16 本地网络权限（`RESTRICT_LOCAL_NETWORK`）可能影响局域网发现与直连；
- 各厂商 ROM 的多播/省电策略不稳定；Doze 与前台服务时限使「接收端常驻」不可依赖；
- `content://` 与现有 `std::fs` 管线冲突（SAF 方案 R1），接收目录需要迁到应用私有目录；
- 模拟器可验证基本收发，真实设备仍需用户接入。

**实现结果（2026-11-29）**

- 核心与前端：`apps/desktop/src-tauri/src/lib.rs`（`run()` + 桌面能力全部 `#[cfg(desktop)]`）、`src/mobile.rs`（移动 setup + Android 桥接命令）；`src/platform.ts`、`src/styles/android.css`、`src/ui/{android-insets,sheet,touch}.ts`；底部 5 项 Tab，桌面路径整体进 `if (isDesktop)`。
- 原生桥接（Kotlin）：`gen/android/app/src/main/java/com/lanpipe/desktop/` 下 `LanPipeNativePlugin.kt`、`LanPipeSyncService.kt`、重写的 `MainActivity.kt`；Manifest 声明 `INTERNET`、`ACCESS_NETWORK_STATE`、`ACCESS_WIFI_STATE`、`CHANGE_WIFI_MULTICAST_STATE`、`POST_NOTIFICATIONS`、`FOREGROUND_SERVICE`、`FOREGROUND_SERVICE_DATA_SYNC`；命令 `android_insets`、`android_pick_files`、`android_pick_folder`、`android_open_path`、`android_foreground_start/stop`、`android_exit`。
- SAF：`ACTION_OPEN_DOCUMENT` / `ACTION_OPEN_DOCUMENT_TREE` 选中后递归拷贝到 `cacheDir/imports/<ts>/`（目录深度上限 24），把绝对路径交给 `stagePaths` 发送；前端 `actions.ts` 优先走原生命令，失败回退 dialog 插件。
- 关键修复：Android 上把 `socket2` 建好的 UDP fd 交给 `tokio::net::UdpSocket::from_std` 会在 IO driver 注册阶段永久卡住（`net::start` 停在 `discovery`，无任何错误日志，模拟器 aarch64 与 x86_64 均复现）；改为 `UdpSocket::bind(...).await` 后用 `socket2::SockRef` 设置 `SO_REUSEADDR`/`SO_BROADCAST`，并跳过 Android 上逐网卡重复 join（`EADDRINUSE`）。
- 验证（模拟器 `lianyu-api35`，API 35）：
  - APK 构建成功（arm64 与 x86_64），`adb install -r` 启动无崩溃，`net start` 耗时 17 ms；
  - SAF 端到端：选 2 个文件 → `cache/imports/1795885629533/` → 界面「待发送 · 2 项」；
  - 前台服务 `isForeground=true foregroundId=1001 types=0x00000001`；`android_insets` 返回 `{"top":49,"bottom":24,"ime":0}`；返回键、`android_exit` 正常；
  - 端到端接收：Windows CLI `lanpipe-cli send 127.0.0.1:15311 <file>`（`adb forward tcp:15311 tcp:53311`）→ Android 接收页显示「已完成 100% 1/1 文件 488 KiB」，落盘 `Android/data/com.lanpipe.desktop/files/Download/LanPipe/LanPipe-<ts>/`；
  - 截图：`docs/mobile/android-emulator.png`（发送页）、`docs/mobile/android-receive.png`（接收完成）。完整记录见 `docs/mobile/android-verification.md`。
- 构建环境（本机沙箱必需）：构建缓存统一在项目 `target\` 内——各平台编译缓存 `target\<Platform>_<arch>_target\`，共享缓存 `target\cache\{cargo-home,gradle-home,android-home,tmp}`（`tools\package.ps1` 自动设置 `CARGO_HOME`/`GRADLE_USER_HOME`/`ANDROID_USER_HOME`/`TEMP`/`TMP`；2026-12-18 起取代旧的 `F:\Projects\.lanpipe-build`，见 §16.40）；`ANDROID_HOME`/`NDK_HOME` 见 §16.15 上文。
- 已知限制：SAF 为拷贝语义（大文件有耗时与空间成本）；前台服务目前是骨架（未承载真实传输）；移动端无 Mica/Acrylic、无托盘；模拟器上多播发现不可用（真机需复验）；Android 16 本地网络权限未实现；未做真机与签名发布。

### 16.16 设备发现刷新交互与 Android 发现修正（2026-11-29）

**刷新按钮（桌面 + Android）**
- `DiscoveryHandle` 增加 `kick` 通道与 `announce_now()`，点击刷新立即广播一次（不再等 2 s 周期）：公告循环用 `tokio::select!` 同时等 `sleep(ANNOUNCE_INTERVAL_MS)` 与 kick。
- 前端 `actions.refreshPeersNow(timeoutMs = 2600)`：先 `announce_now`，再每 400 ms `list_peers`，发现新设备或超时返回；按钮点击后 `disabled + .busy`，图标 `lp-spin` 旋转、文案「搜索中…」，超时后恢复。
- i18n 新增 `devices.searching`、`devices.refreshHint`、`direct.connecting`；`motion.css` 新增 `@keyframes lp-spin`、`.btn-icon`（reduced-motion 下 2000 ms）。

**Android 发现（真机收不到的关键修正）**
- 蜂窝网优先会发错网卡：新增 `android_preferred_ipv4()`，优先 `wlan*`（跳过 `rmnet/ccmni/pdp/tun/ipsec`，回退默认路由 IP），并用 `SockRef::set_multicast_if_v4` 把多播出口固定到 Wi-Fi、在该 IP 上 `join_multicast_v4`。
- 公告目标改为「多播组 + Wi-Fi 子网定向广播 + 255.255.255.255」；Android 一律走 tokio socket 发送（不再建 raw std socket）。
- 网络层日志可通过 `lanpipe_net::set_logger(fn(&str))` 接进宿主日志；Android 上 `eprintln!` 不进 logcat 也不进日志文件，因此改为回调写日志文件。Android 日志固定写到 `/storage/emulated/0/Android/data/com.lanpipe.desktop/files/lanpipe.log`（应用外部私有目录，数据线/文件管理器可直接取，release 包也能读），启动时会记录：
  `discovery: android multicast iface <ip>`、`discovery: android announce targets [...]`、`net: local ipv4 [...] short_id NNN`。真机排障读取该文件即可。

**短 ID 扫描体验**
- 原先 `scan_last_octet` 后整页重绘导致输入框清空、页面跳顶；改为模块级 `ipDraft` 保留输入 + `setHint()` 就地更新 `#direct-hint`，连接按钮有「连接中…」态。扫描到恰好 1 台且已暂存文件时直接进入发送。

**Android UI 修正**
- 设置页保存按钮外的横跨卡片背景遮罩带：`.settings-actions` 改 `position: static; background: transparent`。
- 主页 IP 直连卡窄于上方卡片：`.send-grid .card-direct { align-self: stretch; width: 100% }`（桌面端的 `align-self:start` 在单列布局下会缩窄）。
- 阴影生硬：Android 根变量换为柔和两层阴影 `0 1px 2px rgba(0,0,0,.04), 0 4px 14px rgba(0,0,0,.07)`（深色对应提高透明度）。

**验证（模拟器 `lianyu-api35`，双 ABI）**
- 刷新按钮：点击后置灰 + 图标旋转 + 「搜索中…」（`docs/mobile/android-refresh-busy.png`）；设置页底部无遮罩带（`docs/mobile/android-settings-bottom.png`）；IP 直连卡与上方卡片等宽（`docs/mobile/android-send-ip.png`）。
- 短 ID 扫描：输入 `002` → 「发现 1 台设备」，输入框保留、页面不跳动（`docs/mobile/android-scan-002.png`）。
- Android→桌面：`start_send` 发 23 B 文件 → 桌面 `Downloads\LanPipe\LanPipe-<ts>\an-send.txt` 落地。
- 桌面→Android：`adb forward tcp:15311 tcp:53311` + CLI 发 500,000 B → Android 落盘 `Android/data/com.lanpipe.desktop/files/Download/LanPipe/...`。
- 模拟器无 `wlan0`（只有 `eth0 10.0.2.15`），多播无法跨 QEMU 验证；真机需复验发现。

### 16.17 局域网发现可诊断化（2026-11-29）

**为什么加**
- 真机反馈「双方都搜不到」，模拟器又因 NAT 无法复现。需要在不接 adb 的情况下区分三类原因：① 一个包都没收到（网络/防火墙/不同子网）；② 收到了但解析失败；③ 收到了也解析了，但对端被自身 id 过滤或超时下线。

**实现**
- `crates/lanpipe-net/src/discovery.rs`：`DiscoveryHandle` 增加 `rx_packets` / `rx_parsed` / `announce_rounds` 计数（`AtomicU64`）与在线对端、本机地址、Android Wi-Fi 网卡快照；新增 `pub struct DiscoveryDiag` 与 `DiscoveryHandle::diag()`；接收循环前 20 个包打印 `discovery: rx <n>B from <addr>`，解析失败打印 `discovery: 公告解析失败 <e>`。
- `apps/desktop/src-tauri/src/net.rs`：新增命令 `discovery_diag`，返回 `{running, udpPort, rxPackets, rxParsed, announceRounds, peerCount, localAddrs, wifiIface}`；`lib.rs` 注册；`src/api/tauri.ts` 暴露 `discoveryDiag()`。
- 诊断页新增「局域网发现」卡片（状态 / 收包·已解析 / 公告轮次 / 在线设备 / 本机地址 / Wi-Fi 网卡），并纳入「复制诊断信息」的 JSON。i18n 新增 `diagnostics.discoveryCard/discoveryState/discoveryRx/discoveryRounds/discoveryPeers/discoveryAddrs/discoveryWifi/discoveryNoWifi`。

**排查结论（模拟器 `lianyu-api35`，QEMU NAT）**
- 桌面端确实收到 Android 公告：桌面日志 `peer up LanPipe-Device 192.168.100.10:53311`；桌面诊断「收包/已解析」持续增长。
- Android 端收包链路正常：日志 `discovery: recv loop started on udp 53310`、`discovery: rx 110B from 10.0.2.15:53310`（自身广播回环）。
- 注入验证：宿主构造与桌面同 id 的 Announce 注入 53310（`adb shell` 会吞掉 JSON 引号，改用 base64 + `nc -u`）→ 日志 `peer up DEBUG-PC 127.0.0.1:53311`，`list_peers` 立即出现该对等体。
- 反向（桌面公告 → Android）在模拟器里被 QEMU NAT 阻断：`adb emu redir add udp:53310:53310` 后从宿主单播注入桌面形态的 Announce，Android 立即 `peer up WIN-2H1782KNJDF 10.0.2.2:53311`，发送页显示 `WIN-2H1782KNJDF · #002 · 10.0.2.2:53311 · 在线`（`docs/mobile/android-dbg-peer.png`）。说明代码链路本身正常，模拟器限制在 NAT 方向。
- 结论：真机上若「收包」一直为 0，问题在链路（Windows 防火墙方向、AP 客户端隔离、两端不同子网）；若收包增长但「在线设备」为 0，再查解析与 id 过滤。

**产物**
- Android release 包更新为含诊断与收包日志的版本：`artifacts\LanPipe_0.1.2_arm64-android.apk`（debug 证书签名，装前需卸载旧包）。
- 桌面端重建 `target\release\lanpipe.exe` 10,528,256 B；诊断页截图 `docs/screenshots/diagnostics-discovery.png`，Android 诊断页截图 `docs/mobile/android-diagnostics.png`。

### 16.18 真机 VPN 环境下的发现失败与修复（2026-11-29）

**真机数据**
- 用户真机诊断：收包/已解析 `0/0`、公告轮次 126、在线设备 0；本机地址 `172.30.205.30`（`vgate0`，/32）与 `192.168.1.103`（`wlan0` /24）；Wi-Fi 网卡 `192.168.1.103`。PC 端 `#101`，与手机同为 192.168.1.0/24。
- 研判：`vgate0` 是 VPN/代理的 tun 接口，Android 的 VPN 会把进程默认路由改到隧道，局域网广播和直连 TCP 都被带走，于是「广播收不到、直连也连不上」。

**修复**
- 单播回执（`crates/lanpipe-net/src/discovery.rs`）：收到 Announce 后向来源地址单播回执一次（同地址 2 秒节流），用于「多播/广播被 AP 或 VPN 过滤、单播可达」的网络。公告载荷改为 `Arc<Vec<u8>>` 供两个循环共用；新增 `tx_errors`（`AtomicU64`）统计公告与回执发送失败，`DiscoveryDiag` 暴露该字段。
- 诊断页新增「发送失败」行（`diagnostics.discoveryTxErrors`）；`discovery_diag` 命令返回 `txErrors`。
- Android 进程网络固定到 Wi-Fi（`gen/android/.../MainActivity.kt` 的 `bindToWifiNetwork()`）：`onCreate` 里从 `ConnectivityManager.allNetworks` 选第一个 `TRANSPORT_WIFI && !TRANSPORT_VPN` 的网络并 `bindProcessToNetwork`，日志 `bindProcessToNetwork(wifi=...)`；无 Wi-Fi 时记录 `当前没有 Wi-Fi 网络`。这样即使手机开着 VPN/代理，LanPipe 的 socket 也走 Wi-Fi。
- 发送失败不再切页（`src/actions.ts`）：`sendTo`/`sendToAddr` 先 `await api.startSend`，失败只弹 `toast.sendFailed`（带具体错误），成功才 `setTransfer`。修复用户看到的「PC 直连安卓 IP 后界面直接刷新、没有发送」。

**验证**
- 桌面端重建 `target\release\lanpipe.exe` 10,535,424 B；`discovery_diag` 返回包含 `txErrors`，本机 6 个地址、公告轮次与收包计数正常。
- 模拟器（无 Wi-Fi 网卡）日志 `bindProcessToNetwork: 当前没有 Wi-Fi 网络`，其余流程不受影响；模拟器同时收到桌面公告并出现设备卡 `WIN-2H1782KNJDF · #010 · 192.168.100.10 · 在线`（`docs/mobile/android-peer-live.png`），说明回执/发现链路在两端都生效。
- 真机需用户复测：建议先关闭 VPN/代理再试；仍失败时看诊断页「收包」是否增长、以及「发送失败」是否不为 0。
### 16.19 Android 发现加固：动态接口刷新与 Wi-Fi 网络回调（2026-11-30）

**第二轮真机数据**
- 构建时间 `2026/11/29 16:34:43`（含单播回执与一次性 Wi-Fi 绑定）：短 ID `#110`；网络卡 `vgate0 172.30.205.30/32`、`wlan0 192.168.1.110/24`；局域网发现卡：收包/已解析 `108/108`、公告轮次 54、**发送失败 54**、在线设备 0、本机地址 `172.30.205.30, 10.28.97.42`、Wi-Fi 网卡 `172.30.205.30`。
- 判读：收包数≈公告轮次×2（自己的广播回环）；发送失败数≈公告轮次（每轮有一条目标失败）；本机地址与「Wi-Fi 网卡」都是 VPN 隧道地址，`wlan0` 的 `192.168.1.110` 不在列表里。

**根因**
- `crates/lanpipe-net/src/discovery.rs` 的接口选择只在 `start_discovery()` 里执行一次：`android_preferred_ipv4()`、`local_ipv4_ifaces()`、`android_announce_targets()` 都是启动瞬间的快照。App 启动时 Wi-Fi 往往还没连上（或先走了 VPN/蜂窝），之后 Wi-Fi 上线也不会刷新，于是公告一直从 VPN 地址发出、子网广播按错误掩码计算。
- `android_preferred_ipv4()` 的虚拟网卡排除列表只有 `rmnet/ccmni/pdp/tun/ipsec`，`vgate0`（VPN 隧道）不在其中，fallback 会把它当成局域网地址；`/32` 点对点地址也没有被排除。
- `MainActivity.kt` 的 `bindToWifiNetwork()` 只在 `onCreate` 调一次，Wi-Fi 尚未就绪时无法重试。

**修复**
- `android_preferred_ipv4()`：按名字排除 `tun/tap/vpn/vgate/wg/ipsec/clat/dummy/p2p/rmnet/ccmni/pdp/ppp/sit/gre`，跳过 `/31`、`/32` 点对点地址，优先 `wlan*`/`eth*`/`wifi*`。
- 公告循环每轮重新计算首选接口与公告目标：接口变化时重设 `IP_MULTICAST_IF`、重新加入多播组、重建公告 payload（供单播回执复用）、刷新诊断快照，并打印 `discovery: android multicast iface` / `discovery: android announce targets`。
- `DiscoveryHandle` 的本机地址与 Wi-Fi 网卡改为共享状态（`Arc<Mutex<(Vec<String>, Option<String>)>>`），诊断页看到的是刷新后的实时值。
- `MainActivity.kt`：新增 `watchWifiNetwork()`，用 `NetworkRequest(TRANSPORT_WIFI)` + `registerNetworkCallback` 监听 Wi-Fi；`onAvailable` 时重新 `bindProcessToNetwork(network)`，`onLost` 记录日志。启动时的 `bindToWifiNetwork()` 保留作为快速路径。
- 新增真机排障提示词 `docs/mobile/ANDROID-DEBUG-PROMPT.md`：交给具备 adb 权限的测试环境 AI 收集诊断页字段、应用日志、`ip addr`、连接性 dumpsys 与主动探测结果。

**判读表（供后续真机复测）**
- 收包 0：网络层不通（AP 客户端隔离、不同子网、手机/路由防火墙）。
- 收包增长、已解析不增长：端口被占或收到杂包。
- 收包/已解析都增长但在线设备 0：看日志 `peer up`；只有本机 id 说明是自身回环。
- 发送失败持续增长：出口接口仍错误（看 `android multicast iface` 是否为 `192.168.x.x`）。

### 16.20 Android 17 本地网络权限（Local Network Protection，2026-12-01）

**真机结论（OnePlus PJZ110 / Android 17 / SDK 37）**
- 网络层本身正常：手机 tcpdump -i wlan0 能看到电脑的公告包与多播包，但应用收包计数为 0；向 127.0.0.1/本机 wlan0 地址注入包立即能收到。
- 根因：Android 17 引入 Local Network Protection（LNP）。应用若未持有 android.permission.ACCESS_LOCAL_NETWORK（dangerous 运行时权限），内核对本 UID 的局域网报文直接拒绝：UDP sendto 返回 EPERM、入站包被丢弃。
- 表现：诊断页「发送失败」= 公告轮次 × 3（多播 + 子网广播 + 受限广播三条目标全部失败），「收包」= 0，但接口选择与公告目标日志都正确。
- 注意：pm grant / appops set 对该权限不生效，必须走运行时授权弹窗；API 35 及以下无此限制（模拟器表现为「无需」）。

**实现**
- gen/android/app/src/main/AndroidManifest.xml：声明 `<uses-permission android:name="android.permission.ACCESS_LOCAL_NETWORK" />`。
- MainActivity.kt：PERM_LOCAL_NETWORK = "android.permission.ACCESS_LOCAL_NETWORK"；onCreate 与 onResume 调用 
efreshLocalNetworkPermission()（API < 36 记 
ot_required，否则按 checkSelfPermission 记 granted/denied 并写日志 ACCESS_LOCAL_NETWORK=...）；
equestLocalNetworkPermissionIfNeeded() 在未授权时弹运行时授权。
- 状态经 LanPipeNativePlugin 的 localNetworkStatus 命令暴露，Rust 侧命令 android_local_network_status（桌面返回 
ot_required），诊断页新增「本地网络权限」行：已授予 / 未授予（局域网收发会被系统拦截） / 无需。
- crates/lanpipe-net/src/discovery.rs：公告与回执发送失败时，前 3 次打印 discovery: 公告发送失败 <target>: <err>（含 errno），便于直接看出权限/路由问题。

**验证**
- 模拟器（API 35）：诊断页「本地网络权限」显示「无需（系统版本低于 Android 17）」，发现/收发回归通过。
- 真机待用户复测：授权弹窗允许后，公告发送失败应归零、「收包」应开始增长并出现在线设备。

### 16.21 Android 接收目录选择（2026-12-01）

**问题**：Android 上点「接收保存目录 → 选择…」没有任何反应。原因是 `chooseDownloadDir` 走的是 `@tauri-apps/plugin-dialog` 的 `open({ directory: true })`，该插件在移动端不支持目录选择，Promise 直接返回空。

**方案**：Android 无法像桌面一样选任意路径（SAF 的 `content://` 与 Rust 的 `std::fs` 不互通，且整目录拷贝对大文件不可接受），改为两个可写位置：
- 应用专属目录（默认，无需授权）：`/storage/emulated/0/Android/data/com.lanpipe.desktop/files/Download/LanPipe`；
- 公共下载目录（系统文件管理器可见）：`/storage/emulated/0/Download/LanPipe`，需要「所有文件访问」权限（`MANAGE_EXTERNAL_STORAGE`，由用户在系统设置页手动开启）。

**实现**
- AndroidManifest 增加 `<uses-permission android:name="android.permission.MANAGE_EXTERNAL_STORAGE" tools:ignore="ScopedStorage" />`（根元素补 `xmlns:tools`）。
- LanPipeNativePlugin 新增 `allFilesAccess`（`Environment.isExternalStorageManager()`）、`requestAllFilesAccess`（打开 `Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION`）、`publicDownloadDir`（`Environment.getExternalStoragePublicDirectory(DIRECTORY_DOWNLOADS)/LanPipe`）。
- Rust：`mobile::android_all_files_access` / `android_request_all_files_access` / `android_public_download_dir`；`settings::default_download_dir_path`。
- 前端：Android 分支用底部 ActionSheet 呈现两个选项；选公共目录时先查权限，未授权则跳系统授权页并 toast 提示，已授权则 `check_download_dir` 校验可写后写入设置。
- 顺带修复：`src/api/tauri.ts` 的 `checkDownloadDir` 传参键由 `dir` 改为 `path`（与 Rust 命令参数名一致，之前桌面端选目录同样会报 `missing required key path`）。

**验证（模拟器 API 35）**
- 设置页点「选择…」弹出底部面板两项；选择「公共下载目录」→ toast「目录可用」，输入框变为 `/storage/emulated/0/Download/LanPipe`（截图 `docs/mobile/android-dir-picker.png`）。
- 保存设置后命令行发送 204,800 B → 落盘 `/storage/emulated/0/Download/LanPipe/LanPipe-1796058799/android-dir-test.bin`（截图 `docs/mobile/android-receive-public.png`）。
- 另外发现并修复：保存设置会重启网络服务，重启时旧 UDP socket 可能尚未释放导致 `bind` 偶发 `EADDRINUSE`；`start_discovery` 现在对 `UdpSocket::bind` 做 20 次 × 100ms 重试并记录日志。

### 16.22 旧版 WebView 兼容与系统分享接入（2026-12-03）

**现象**
- Android 10 / MIUI 12.0.6（System WebView 83.0.4103.101）打开应用整页白，前端没起来。
- 文件管理器长按文件 → 分享，列表里没有 LanPipe，用户无法把文件直接送进待发送区。

**白屏根因**
- `vite.config.ts` 的 `build.target` 是 `chrome105`，产物语法对 WebView 83 偏新。
- 代码使用 `Element.replaceChildren`（Chrome 86+，7 处）与 `String.prototype.replaceAll`（Chrome 85+，`src/i18n/index.ts`），WebView 83 上首屏渲染直接抛 `TypeError`。
- CSS 里的 `color-mix()`（Chrome 111）与 flex `gap`（Chrome 84）不报错，只影响观感。

**兼容实现**
- 新增 `src/compat.ts`：缺失时补齐 `Element.prototype.replaceChildren`（先清空再 append，字符串转 TextNode）与 `String.prototype.replaceAll`（含 RegExp 分支）；`src/main.ts` 第一行 `import "./compat";`，保证在任何业务模块之前执行。
- `vite.config.ts`：`build.target = "chrome83"`，并新增 `cssTarget: "chrome83"`。
- `index.html`：内联 ES5 启动兜底——`window.onerror` / `unhandledrejection` 捕获 + 8 秒未渲染超时，渲染 `#boot-error` 面板，显示从 UA 解析出的内核版本、UA 与错误文本，并提示升级 Android System WebView；这样以后旧机白屏能直接看到原因，不必连电脑。
- `src/views/diagnostics.ts`：概览新增 WebView 行（Android 从 UA 解析 `Chrome/x.y.z`，桌面用 Rust 侧 `webviewVersion`），排障时一眼能对上。

**系统分享接入**
- `AndroidManifest.xml`：MainActivity 增加 `ACTION_SEND` / `ACTION_SEND_MULTIPLE`（`category.DEFAULT`、`mimeType="*/*"`）两个 intent-filter。
- `MainActivity.kt`：`handleShareIntent()` 读取 `Intent.EXTRA_STREAM`（单个或列表），用 `contentResolver.openInputStream` 拷到 `cacheDir/imports/shared-<ts>/`（文件名取 `OpenableColumns.DISPLAY_NAME`，非法字符替换为 `_`），路径放进 `pendingShared`；`onCreate` 与 `onNewIntent` 都会调用，因此冷启动分享也能先攒着。`takeSharedPaths()` 一次性取走并清空。
- `LanPipeNativePlugin.kt`：新增 `takeSharedPaths` 命令。
- `apps/desktop/src-tauri/src/mobile.rs`：新增 `android_take_shared_paths`（Android 调插件；桌面返回空数组），注册进 `lib.rs`。
- `src/main.ts`：`setupShareIntake()` 在首屏、`visibilitychange`、`focus` 与 2 秒轮询时调用 `androidTakeSharedPaths()`，取到就 `stagePaths()` 并切到发送页，toast `toast.shareStaged`（已从系统分享加入待发送：{count} 项）。

**测试提示词**
- `docs/mobile/ANDROID-COMPAT-PROMPT.md`：可直接交给测试环境的 AI，含设备信息采集、白屏取证（截图 + boot-error 面板 + `logcat chromium/console` + 应用日志）、分享验证（手动分享与 adb 拉起两种方式）、回传清单与已知降级边界。

**验证**
- `npm run build`（`tsc --noEmit` + vite，输出 `dist/assets/index-BvagpqOv.js` 70.89 kB）通过；`cargo check -p lanpipe` 通过；`check-i18n` missing none。
- Android release APK 重建 + zipalign + apksigner → `artifacts\LanPipe_0.1.2_arm64-android.apk` **8,322,281 B**（SHA256 `7D4999A368E91D4CEB7963467AB5EA528043A5EE36F2E51BECC12424FC9CBD74`）。
- 桌面端 release 重建 `target\release\lanpipe.exe` 10,598,400 B，部署后 CDP 检查正常（`版本 0.1.2`、`acrylic`、`platform=desktop`、`Element.prototype.replaceChildren` 为 function），截图 `docs/screenshots/check-desktop.png` 与改前一致——Chrome 83 构建目标不影响现代 WebView2。
- 旧内核（WebView 83）与真机分享入口尚未实测——测试环境当前无可用设备，交由用户按提示词文档复测。
- 产物（`artifacts/`，与本次源码一致）：`LanPipe_0.1.2_arm64-android.apk` 8,322,281 B（SHA256 `7D4999A3…`）、`LanPipe_0.1.2_x64_zh-CN.msi` 4,452,352 B（SHA256 `9276AB3D…`，已重签 `.msi.sig`）、`LanPipe_0.1.2_x64-windows.exe` 10,598,400 B（SHA256 `B793384B…`）。

**已知边界**
- 旧内核下 `color-mix()` 不生效、`gap` 不生效，次要文字颜色偏浅、卡片间距仅靠 margin 兜底；不追求像素一致，保证可读可点。
- 分享只会出现在「分享到」列表；文件先复制到应用缓存，大文件需要等复制完成才进入待发送区。

### 16.23 Android 10 存储限制与存储能力上报（2026-12-03）

**现象**
- MIUI 12 / Android 10（API 29）上界面已正常渲染（WebView 83 兼容生效），但：
  - 选择「公共下载目录」后无法创建文件，也没有任何权限申请；
  - 用户反馈「无法选择文件」。

**根因**
- 「所有文件访问」（`MANAGE_EXTERNAL_STORAGE`）是 **Android 11（API 30）** 才有的能力。Android 10 起分区存储（Scoped Storage）对 `targetSdk >= 29` 的应用生效，普通应用**无法**直接写 `/storage/emulated/0/Download`，给 `WRITE_EXTERNAL_STORAGE` 也没用。
- 旧实现里 `allFilesAccess()` 对 API < 30 直接返回 `true`，于是前端误以为已授权，设置里能选中公共目录，但实际写入必然失败（接收报错），也没有任何权限提示。
- 「选择文件」失败时前端在 `catch` 里静默回退到桌面 dialog 插件（Android 上不可用），表现为点了完全没反应。

**修复**
- `LanPipeNativePlugin.kt`：`allFilesAccess` 改为返回 `{granted, supported, sdk}`，`supported = SDK >= 30`；`requestAllFilesAccess` 在 API < 30 时直接 resolve（不再尝试打开不存在的系统页）。
- Rust `mobile::android_all_files_access` 返回 `StorageAccess { granted, supported, sdk }`；桌面端固定 `granted/supported = true`。
- 前端 `choosePublicDownloadDir()`：`supported === false` 时 toast 说明 Android 10 及以下不能写公共目录、请用应用专属目录（`Android/data/com.lanpipe.desktop/files/Download/LanPipe`，文件管理器可见）；支持但未授权时才跳授权页。
- `pickFiles` / `pickFolder` 的原生失败不再静默回退，直接 toast 具体错误，避免「点了没反应」。
- 诊断页「网络」卡片新增「存储权限」行：已授予 / 未授予 / Android 10 及以下不支持公共目录。

**说明**
- Android 10 的默认接收目录（应用专属 `Android/data/<包名>/files/Download/LanPipe`）无需任何权限即可写入，也是该版本的推荐用法；需要把文件放到公共下载目录只能靠 Android 11+ 的「所有文件访问」，或后续用 MediaStore 导出（暂未实现）。

**产物（Android 10 存储修复）**
- `artifacts\LanPipe_0.1.2_arm64-android.apk`：8,322,281 B（SHA256 `EB37CA3BFC844E8049D51EBCE1FF24838A6629A9C9503E1C16C9215AA84A938D`）
- `artifacts\LanPipe_0.1.2_x64_zh-CN.msi`：4,452,352 B（SHA256 `8DD90FA1C725DFA7…`，已重签 `.msi.sig`）
- `artifacts\LanPipe_0.1.2_x64-windows.exe`：10,598,912 B（SHA256 `FCA4863A35ADA791…`）

### 16.24 Android 低版本用户存储目录调研（2026-12-03）

见 `docs/mobile/ANDROID-STORAGE.md`。要点：

- API ≤ 28：`WRITE_EXTERNAL_STORAGE` + 直接路径可写公共目录（已实现，选「公共下载目录」会先申请权限）。
- API 29（Android 10）：分区存储禁止直接路径写公共目录，`requestLegacyExternalStorage` 在 `targetSdk=37` 下被忽略；正确做法是 `MediaStore.Downloads` 插入（无需权限）或 SAF 目录树。
- API ≥ 30：可用「所有文件访问」直接路径写，或用 `MediaStore` / SAF。
- 计划：接收仍写应用专属目录，传输结束后提供「保存到」导出——下载目录走 MediaStore（29+）或直接路径（≤28），自选文件夹走 SAF `ACTION_OPEN_DOCUMENT_TREE` 持久化授权。

### 16.25 Android「保存到下载」导出与读取权限（2026-12-03）

**需求**
- Android 10 无法直接写公共下载目录，Android 9 及以下需要旧版写权限；用户还反馈「用户存储目录里有要发的文件，但应用里啥都看不到，没有读取权限」。

**实现（接收仍写应用专属目录，导出按需触发）**
- 原生 `LanPipeNativePlugin`：
  - `pickReceiveTree` / `pickReceiveTreeResult`：`ACTION_OPEN_DOCUMENT_TREE` 选择导出文件夹，`takePersistableUriPermission` 持久化，uri 存 SharedPreferences（`lanpipe` / `receive_tree_uri`）。
  - `exportReceived(src, mode, treeUri)`：后台线程复制整棵目录，返回 `{files, bytes, dest}`；三种模式：
    - `downloads`：`MediaStore.Downloads` + `RELATIVE_PATH=Download/LanPipe/<目录>`，`IS_PENDING` 1→0（Android 10+ 无需权限）；
    - `legacy`：API ≤28 申请 `WRITE_EXTERNAL_STORAGE` 后直接写 `Download/LanPipe`；
    - `tree`：`DocumentsContract` 在 SAF 树里递归建目录/写文件。
- Rust：`mobile::android_pick_receive_tree`、`mobile::android_export_received`（桌面端返回「仅 Android 支持」）、`settings::latest_received_dir`（下载目录下 mtime 最新的子目录）。
- 前端：接收页「保存到下载」「保存到文件夹…」两个按钮 → `actions.exportReceivedTo("downloads" | "tree")`；无内容时提示「还没有可保存的接收内容」，导出中/完成/失败都有 toast，`tree` 模式取消选择则静默返回。
- 读取权限：`MainActivity.requestReadStorageIfNeeded()` 在 Android 12 及以下申请 `READ_EXTERNAL_STORAGE`（清单已带 `maxSdkVersion=32`），让文件管理器/媒体库里的文件对选择流程可见；Android 13+ 由 SAF 按需授权。

**说明**
- 应用专属目录仍然是默认接收位置（无需任何权限）；「保存到下载」只是把已接收的内容再导出到公共位置，避免传输过程中因权限/MediaStore 写入失败影响接收本身。

### 16.26 传输时界面闪烁：入场动画重复触发（2026-12-03）

**现象**
- 传输文件时双端界面持续闪烁刷新，像整页在反复重绘。

**根因**
- 路由切换时 `navigate()` 给 `.content` 加上 `view-enter` 类以播放入场动画，但**只移除了 `view-slide-*`，从未移除 `view-enter`**。
- `motion.css` 里的 `.content.view-enter .card {... animation: lp-fade-in / lp-rise ... both}` 会对**新建的卡片**重新播放动画；而传输进度事件（每 200ms 一次）会触发 `subscribe` 全量重建视图，于是每张卡片每 200ms 重新从透明/下移开始播 400–500ms 动画（还带 60–220ms 延迟）→ 视觉上整页闪烁。

**修复**
- `src/main.ts`：入场动画结束（750ms）后同时移除 `view-enter`，保证入场动画每次导航只播一次。
- `src/state/store.ts`：`notify()` 改为按帧合并（`requestAnimationFrame`，无 rAF 时 16ms 定时器），避免同一帧内多次重建。
- `src/views/send.ts`、`src/views/receive.ts`：重绘前后保存/恢复 `container.scrollTop`，进度刷新不再把页面滚回顶部。

**验证**
- 桌面 CDP：导航后 60ms 时 `.content` 带 `view-enter` 且 6 张卡片处于动画中；1.2s 后 `view-enter` 已移除、动画数 0，此后进度重绘不再触发入场动画。

**附注**：本机 Windows 的默认 %TEMP%（C:\Users\ADMINI~1\AppData\Local\Temp\1）ACL 受限时，MSVC link.exe 会报 LNK1104: 无法打开文件 ...\lnk{...}.tmp；跑 cargo test/clippy 前把 TEMP/TMP 指到 	arget\tmp 即可（CI 不受影响）。

### 16.27 接收目录不再套会话目录（2026-12-03）

**问题**
- 接收完成后，用户设定的保存目录里总是多出一层 `LanPipe-<时间戳>/` 目录，文件都写在它下面。

**根因**
- 发送端清单里的相对路径本来就是「顶层项名字/子路径」，但接收端用 `dest_root.join(root_name)` 当会话根，`root_name` 固定是 `LanPipe-<unix秒>`，于是多包了一层。

**修复**
- 接收端直接把文件写进用户设定目录：`<接收目录>/文件名` 或 `<接收目录>/文件夹名/...`（`crates/lanpipe-net/src/transfer.rs` 的 `let root = dest_root.clone()`）。`root_name` 仅用于 journal 标识与日志。
- 接收完成时写 `<状态目录>/last-receive.json`：`{"root": <接收目录>, "files": [相对路径...]}`。
- 「保存到下载 / 保存到文件夹…」改为读取该清单，只导出本次接收的文件（不再整目录拷贝），Android 端三种目标（MediaStore、旧版直写、SAF）都保持相对目录结构。
- 兼容：清单缺失（旧版本接收的历史会话或异常退出）时回退到旧的「扫描下载目录最新子目录 + 整树拷贝」逻辑。

**验证**
- `cargo test -p lanpipe-net --all-targets` 全绿：e2e（单文件/目录树直接落在 dest 下）、resume、resync 断言改为 `snapshot(&dest)`。
- 桌面端接收回归：CLI → 桌面端发送，文件直接落到设定的下载目录，无 `LanPipe-*` 目录。

**产物（本地重建，2026-12-03）**
- `LanPipe_0.1.2_arm64-android.apk` 8,375,529 B，SHA256 `9737758A4D0BD3ECE3E439B9BE2E8D172F29F8EC61E8A52CF731D575E782EC97`
- `LanPipe_0.1.2_x64_zh-CN.msi` 4,472,832 B，SHA256 `0F655059631915AC4E75AE6393EC4FEBDB93C0C46526000134B8F24DDA846AE8`
- `LanPipe_0.1.2_x64-windows.exe` 10,651,136 B，SHA256 `A7332AA53D1C13B42C8DA7589E1341512C28748C4DCB47530B647F1EA6AE97B1`

**实机回归（桌面，CLI → GUI）**
- 发送 `layout-single.txt` + `layout-dir/{a.txt,sub/b.txt}`：`SENT files=3 bytes=37`，落盘为
  `Downloads\LanPipe\layout-single.txt`、`Downloads\LanPipe\layout-dir\a.txt`、`Downloads\LanPipe\layout-dir\sub\b.txt`，**没有** `LanPipe-<时间戳>` 目录。
- `<状态目录>\last-receive.json` = `{"files":["layout-dir/a.txt","layout-dir/sub/b.txt","layout-single.txt"],"root":"C:\\Users\\Administrator\\Downloads\\LanPipe"}`，内容与相对路径正确。

### 16.28 停止发送/接收与逐文件进度（2026-12-04）

**需求**：发送与接收都要有「停止」按钮；发送页进度条放到待发送区每个文件行的底部，直观看到每个文件传到哪。

**位置设计**（Fluent 2 规范，按破坏性操作靠右、不与主操作竞争）
- 「停止发送」放发送卡片头部右侧，与「清空」同一行，样式 `btn ghost small danger`；发送中隐藏「清空/移除」并禁用主按钮，避免重复操作。
- 「停止接收」放接收卡片头部「来自 xxx」之后，同一行同一样式；停止后卡片标题变「已停止」，提示「已接收的文件保留；对方重新发送可断点续传」，不算失败。
- 待发送每个条目在行底部加 2px 进度轨（Android 触摸端 3px），宽度 = 该文件已完成字节 / 该文件总字节；整体百分比仍显示在卡片标题（`正在发送 56% · 5598/10000 文件`）。

**后端契约**（`crates/lanpipe-net/src/transfer.rs`）
- `CancelHandle(Arc<AtomicBool>)`：`new/cancel/is_cancelled/same_as`；`TRANSFER_CANCELLED = "传输已取消"`。
- `send_paths_cancellable(target, paths, streams, events, cancel)`；`send_paths` 保持不变、内部委托。
- `ReceiverHandle::cancel_active()`：只取消当前会话，不中断监听与发现。
- 新事件：`FileProgress { session_id, direction, path, done, size }`（同文件 ≥120ms 节流，完成必发 `done = size`）、`Cancelled { session_id, direction, files_done, bytes_done }`。
- 取消语义：只发 `cancelled`、不发 `failed`；保留 `.lp-part` 与 journal，因此之后同一清单重发会续传；发送端收到的是连接被关闭（`os error 10054`）后转为 `TRANSFER_CANCELLED`。
- Tauri 命令：`stop_send`、`stop_receive`（无活动时返回中文错误）；事件 JSON 增加 `kind: "fileProgress" | "cancelled"`。

**前端实现**
- `src/state/store.ts`：`TransferView.state` 增 `stopped`；`files: Record<string, FileProgress>` 累积逐文件进度；新增 `stagedDetail: Record<string, StagedEntrySize>`（暂存时按顶层条目统计 `{files, bytes}`，作为每行进度条分母——只用事件里的 size 会导致比例提前到 100%）。
- `src/views/send-staged.ts`：`buildStagedCard()`、`aggregateProgress()`（把后端相对路径按顶层名归并，兼容 `(2)` 去重后缀）；`src/views/receive-current.ts`：接收卡片（active/done/failed/stopped）。
- 停止按钮点击后先 toast「正在停止…」，后端确认后 `cancelled` 事件再 toast「已停止」，状态栏同步。

**调试结论（重要）**
- 取消必须在 **Offer 之后**（会话建立后）调用：发送端要先算完清单/哈希（1 万小文件约 4 秒）才发 Offer，提前点停止无效（日志表现为 `cancel_active: no active session` 早于 `recv: active session set`）。
- 实测（10,000 × 1 KiB，CLI → 桌面 GUI）：发送中停止 → 接收端「已停止」、保留 2 个 `.lp-part`；再次发送同清单 → `SENT files=10000`、`.lp-part` 0，续传成功。
- 发送端单方面停止时，接收端 `sessions` 表可能残留条目（不写盘、不影响后续传输）；不在控制连接结束时统一清理，否则会破坏 0 号流复用 Done 的握手。

**产物（v0.1.2，含本次功能）**
- `artifacts\LanPipe_0.1.2_arm64-android.apk` 8,396,009 B（SHA256 `033FF2FB6309A6C3705BCE429676C0CF1ED61F1CB4894D1BA4C25827E81FDC92`）
- `artifacts\LanPipe_0.1.2_x64_zh-CN.msi` 4,481,024 B（SHA256 `20619522F6E33841ED9F1A9191BBC502314C46CBFB2021DB7CB3EA0395C1387F`）
- `artifacts\LanPipe_0.1.2_x64-windows.exe` 10,674,688 B（SHA256 `333AE4167363EF70A6B0740D344E87F8FC0A9B3002A5E3D46471ABA3EFBB2850`）
- `.msi.sig` 436 B、`latest.json` 868 B 已用开发密钥重签/生成。

### 16.29 仓库清理与临时文件约定（2026-12-04）

**背景**：仓库根目录曾长期堆积调试日志（`android-build*.log`、`check-win*.log`、`gradle-diag.log`、`android-pluginprobe.log`）、源码/工程备份（`*.bak`）、临时截图（`docs/**/_*.png`）与一个名字只由私有区字符构成的空目录；`.gitignore` 末尾 3 行还是 GBK/乱码。本次统一清理并补全忽略规则。

**清理工具**
- `tools\clean.ps1`：默认只清轻量构建缓存（`node_modules\.vite*`、`tools\__pycache__`、`gen\schemas`），**不动 `target\`**；`-All` 才删 `target\`、`target-linux\`、`dist\`、`dist-linux\`、`dist-bin\`、Android 构建中间产物（含 `jniLibs`）与 Tauri/Android 构建状态；`-Stale` 清根目录 `*.log`/`*.idsig`、未被 git 跟踪的 `*.bak`/`*.orig`、`docs` 下 `_*.png`、空标题目录；`-Artifacts` 清空 `artifacts\` 内容（保留目录）；`-DryRun` 只演练。脚本不删 `.git`、源码、锁文件、`.keys\`、`artifacts\` 目录本身；大目录删除必须显式 `-All`，避免打断并行构建。
- `tools\clean-check.ps1`：提交前检查，列出未被 `.gitignore` 覆盖的临时/缓存文件、未被忽略的缓存目录、被跟踪的日志/备份，发现问题非零退出。

**约定**
- 根目录不再保留任何调试日志；需要留档的构建日志放 `target\` 或 `docs/mobile\`（如被文档引用的 `docs/mobile/build-android.log`），不要放仓库根目录（`*.log` 已被忽略）。
- 不提交 `*.log`、`*.bak`、`*.orig`、`*.idsig`、`_*.png`、`target\`、`dist*\`、`artifacts\`、`.keys\`。
- 正式截图（`docs/screenshots`、`docs/ui`）必须与文档引用同步：删除图片前先 `git grep` 确认无引用；新增截图命名不要以 `_` 开头。
- 临时/调试产生的备份文件不允许留在仓库；确需保留的请移出版本库。

### 16.30 日志分级约定（2026-12-04）

**目标**：debug 构建保留完整排障日志，release 构建只写关键日志且不为详细日志产生 I/O 开销；Android 真机 release 日志仍能定位发现/传输问题。

**release 关键日志（始终输出）**
- 启动与版本/实例/端口偏移、设置加载结果、`setup: net started|failed`。
- 网络层：`discovery: recv loop started`、`net: discovery ready`、`net: receiver ready`、`net: local ipv4 ...`（本机地址/接口摘要）。
- 错误与回退：所有绑定/发送/接收失败原因（含 `errno`/`os error`）、`config.json` 解析回退、PANIC + backtrace、tray/窗口/材质失败原因。
- 会话与 peer：peer up/down、发送/接收失败原因、取消原因。
- Android 专用：多播接口选择、未找到 Wi-Fi 网卡、公告/回执发送失败前 3 次（带 errno）、net start watchdog。

**debug-only 详细日志（release 不输出、不求值参数）**
- 网络层：逐包 `discovery: rx {n}B from`、逐网卡多播加入失败、UDP 绑定重试（attempt n/20）、Android 每轮 announce targets 变化。
- 桌面端：CLI 自测逐文件进度、`page_load`、`setup: tray ok`、`backdrop: {name} applied`、移动端 `net task running`。
- 前端：`console.warn` 只在 `import.meta.env.DEV` 输出（release 仍用 toast 展示用户可见错误）。
- Kotlin：业务代码统一 `Log.i`/`Log.w`（当前 24 + 28 处，无 `Log.v/d`）；Tauri 自动生成的 `generated/Logger.kt` 自带 `BuildConfig.DEBUG` 门控，勿手改。

**实现**
- `crates/lanpipe-net/src/lib.rs`、`apps/desktop/src-tauri/src/lib.rs` 各定义内部 `debug_log!` 宏：`#[cfg(debug_assertions)]` → `log(&format!(...))`；`#[cfg(not(debug_assertions))]` → 空块（release 既不求值也不写日志）。
- 仅被 debug 日志使用的变量在 release 会触发 `unused_variables`：相关函数加 `#[cfg_attr(not(debug_assertions), allow(unused_variables))]` 并注释原因。
- 新增日志先分级：排障细节用 `debug_log!`，release 必需用 `log(...)`；禁止把逐包/逐文件日志写成 `log`。

**临时开启详细日志**
- 直接跑 debug 构建：`cargo run -p lanpipe`、`npm run tauri dev`；CLI 用 `cargo build -p lanpipe-cli` 后 `target\debug\lanpipe-cli.exe recv ...`。
- 日志位置：桌面 `%TEMP%\LanPipe\lanpipe.log`、Android `Android/data/com.lanpipe.desktop/files/lanpipe.log`；CLI 未注册 logger 回调时写 stderr。
- 已装 release 包、无法换包时：本地临时把目标站点 `debug_log!` 改回 `log(...)` 重编译（仅排障，勿提交）。

**验证**（2026-12-04）
- 命令：`cargo test --workspace --all-targets`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo check -p lanpipe`、`npm run build` 全绿（`CARGO_PROFILE_DEV_DEBUG=0`，TEMP/TMP 指向 `target\tmp`）。
- release 日志量（CLI recv 空闲 10s + send 3 个 4B 文件，Windows）：修改前 recv.stderr 22 行（1 行逐网卡加入失败 + 1 行 `recv loop started` + 20 行逐包 `rx`），修改后 1 行（仅 `recv loop started`）；send.stderr 前后均 0 行；传输结果不变（`RECEIVED files=3 bytes=18`）。
- 同一 recv 命令用 debug 构建跑 8s：stderr 22 行（1 行加入失败 + 1 行 recv loop + 20 行逐包 `rx`），详细日志按预期只在 debug 出现。
### 16.31 一键构建命令与产物（2026-12-04）

**背景**：`build.bat` 原为 357 行交互菜单 + `tools\package.ps1 -Bundles` 组合参数，入口分散；Android 产物未签名、MSI 需额外手工签名。本次重构为「动作命令」式入口 `build.bat <命令>`，统一产物命名并集中输出到 `artifacts\`；Android debug/release 都由 SDK build-tools 的 zipalign + apksigner（debug keystore）签名；`msi` 自动生成 `.msi.sig` 与 `latest.json`。

**入口与命令**
- `build.bat` 只是薄封装：`chcp 65001` → `powershell.exe -NoProfile -ExecutionPolicy Bypass -File tools\package.ps1 %*`，并把 `%ERRORLEVEL%` 原样透传（便于 CI/脚本判断）。
- 命令：`clean`（清缓存并清空 artifacts 旧产物，保留目录）、`windows`、`linux`（静态 CLI + WSL 桌面）、`android-debug`、`android-release`、`msi`（含签名与 latest.json）、`all`（windows → msi → linux → android-debug → android-release，失败即停）。
- 无参数或 `help` 打印中文命令菜单。
- 保留参数：`-SkipFrontend`（跳过前端构建，要求 `dist\index.html` 已存在）、`-Version <版本>`（默认读 `apps\desktop\src-tauri\tauri.conf.json`）、`-Clean`（构建前清理）、`-OutDir`（默认 `artifacts`）、`-Publish` / `-Url` / `-Notes`（MSI 签名与更新源）；旧 `-Bundles msi,exe` 用法仍兼容。

**产物命名**
| 命令 | 产物（`artifacts\`） |
| --- | --- |
| `windows` | `LanPipe_<version>_x64-windows.exe` |
| `msi` | `LanPipe_<version>_x64_zh-CN.msi` + `.msi.sig` + `latest.json` |
| `linux` | `lanpipe-cli_<version>_x86_64-linux`（static musl）、`LanPipe_<version>_x86_64-linux`（桌面，WSL 构建） |
| `android-debug` | `LanPipe_<version>_arm64-android-debug.apk`（zipalign + apksigner 签名） |
| `android-release` | `LanPipe_<version>_arm64-android.apk`（release 构建；本地仍用 debug keystore 签名） |

**环境变量自动设置**（`package.ps1` 内部，无需手工 export）
- `ANDROID_HOME` / `ANDROID_SDK_ROOT` = `F:\Android\android-sdk`（可回退 `%LOCALAPPDATA%\Android\Sdk`）
- `NDK_HOME` = `...\ndk\30.0.14904198`（缺失时取 `ndk\` 下最高版本）
- `JAVA_HOME` = `C:\Program Files\Java\jdk-17`
- `CARGO_HOME` / `GRADLE_USER_HOME` / `ANDROID_USER_HOME` / `TEMP` / `TMP` 指向项目内 `target\cache\{cargo-home,gradle-home,android-home,tmp}`（2026-12-18 起；此前在 `F:\Projects\.lanpipe-build`，见 §16.40）
- build-tools 自动取最高版本（要求同时存在 `zipalign.exe` 与 `apksigner.bat`）；缺项时给出中文可读错误。

**实现要点**
- 版本号唯一来源 `apps\desktop\src-tauri\tauri.conf.json`：`Get-Content -Raw -Encoding UTF8` + `ConvertFrom-Json`，禁止硬编码。
- 编码：所有 `.ps1` 保存为 **UTF-8 with BOM**（PowerShell 5.1 读无 BOM 中文脚本会按 ANSI 解析出乱码/语法错）；`latest.json` 必须 UTF-8 **无** BOM（供 updater 解析）。
- `$ErrorActionPreference = 'Continue'` + 统一 `Invoke-Native` 包装：显式检查 `$LASTEXITCODE`，避免 PS5.1 把 vite/cargo/gradle 写 stderr 当成 `NativeCommandError` 而误判失败（实测外层 `2>&1` 捕获仍会打印该文本，但脚本不中断、退出码正确）。
- 删除重试：`Remove-PathWithRetry` 对 `target` 等目录最多重试 3 次（杀毒/索引器瞬时占用会报 `Access to the path ... is denied`）。
- `tools\build-linux.ps1 -Command cli|desktop|bundle|deps`：CLI 用 `x86_64-unknown-linux-musl` + rust-lld（`-C link-self-contained=yes -C linker-flavor=ld.lld`），host triple 从 `rustc -vV` 推导；桌面经 WSL（`-Distro` 可选，自动匹配 Ubuntu/lanpipe），WSL 不可用时 **exit 3**，`package.ps1` 据此只完成 CLI 并提示安装方式；WSL 内结果经 rsync 直接写回宿主 `dist-linux\`。
- `tools\publish-release.ps1`：同样 EAP=Continue + 显式退出码；用 `npx tauri signer sign` 生成 `.msi.sig`，并写 `latest.json`（version/notes/pub_date/platforms.windows-x86_64）。

**实测（2026-12-04，v0.1.2；Windows + WSL2 `lanpipe-build`；node v22.15.1、cargo 1.100.0、JDK 17.0.12、build-tools 37.0.0、NDK 30.0.14904198）**

| 步骤 | 耗时 | 产物 | 大小（字节） | SHA256 |
| --- | --- | --- | --- | --- |
| `clean`（首次，失败） | 7.3s | — | — | 首次因 `target` 内 DLL 被瞬时占用失败，已加删除重试 |
| `clean`（第二次） | 7.8s | — | 释放约 2.14 GB，artifacts 原不存在 | — |
| `windows` | 447.4s | `LanPipe_0.1.2_x64-windows.exe` | 10,672,640 | `859ec3f50d8db8dacc0a5fe9ab25566fb11f72718347c9d9ffffb2887f38c371` |
| `msi` | 360.6s（步骤 359.6s） | `LanPipe_0.1.2_x64_zh-CN.msi` | 4,476,928 | `f79696b5e38177ec2a28a1f641a2aa5074b67db26fe4959117b9d69a098e6fce` |
|  |  | `.msi.sig` | 436 | `7c887eb4c02d07e33b3b314e92ec15c56e033152ce7bddf385a525499860fe70` |
|  |  | `latest.json` | 882 | `6a58fa2b24f8f870da583e8f5c3ee5b4e18db252068e698a467fe0f1b311d765` |
| `linux` | 294.1s（CLI 2.4s 增量 + WSL 桌面 289s） | `lanpipe-cli_0.1.2_x86_64-linux` | 1,110,448 | `8656ec2be57470d21447af5066df74619ac95d2bec0390732d6460084c5d7cf9` |
|  |  | `LanPipe_0.1.2_x86_64-linux` | 8,728,152 | `9e91b05964649c3b8fe533f1e4e3ff6502d77eb82f2f4414d5dd9817e9407dcc` |
| `android-debug` | 238.6s | `LanPipe_0.1.2_arm64-android-debug.apk` | 179,257,841 | `6dd2b349ffaf3910a4748b2fe1a206a9d670fc5b1660bef12bc4b79c7a0377b6` |
| `android-release` | 321.2s | `LanPipe_0.1.2_arm64-android.apk` | 8,396,009 | `fa36c6ed6c1ce61e02f3a8fd6d0b534b9f8ce72383593acbf7fd2c7885f7efb5` |
| `clean`（最终） | 33.0s | — | 释放约 11.35 GB；`artifacts` 清空 10 项（204.22 MB），目录保留 | 清空前后：10 个文件/214,137,102 B → 0 个/0 B |

- apksigner 会在 APK 旁生成 `.idsig`（debug 1,418,627 B、release 75,139 B），随产物保留但不提交。
- debug APK 体积大（170.95 MB）是 aarch64 debug 未裁剪 + universal 包所致；正常侧载用 release 包（8.01 MB）。
- `build.bat all` 未整体跑一遍（各子命令已逐一验证；`all` 仅按序调用并汇总）。

**注意/限制**
- `android-release` 虽是 release 构建，但本地流程仍用 `%USERPROFILE%\.android\debug.keystore` 签名，**仅供安装测试，不能用于应用商店**；正式发布应在 CI 用正式 keystore 并配置 Gradle signingConfig。
- `build.bat linux` 的桌面二进制依赖 WSL 内已有的 Rust/Node 工具链（`tools\build-linux.sh deps` 可安装依赖）；首次 `npm ci` / `cargo` 编译较慢。
- `clean` 默认保留各平台编译缓存（`target\*_target\` 与 `target\cache\`），只清产物、旧布局残留与 Android 增量产物；`clean -All` 才删除整个 `target\`。执行前确认没有并行的 cargo/tauri/gradle 构建（本次曾导致他人 release 构建失败，已确认并重跑）。
- 前端必须先构建（`frontendDist = ../../../dist`）；所有命令默认构建前端，只有显式 `-SkipFrontend` 才复用现有 `dist\`。

### 16.32 推送前检查与 AI/贡献者清理约定（2026-12-04，2026-12-05 修订）

**推送前检查（pre-push 钩子）**
- 新增 `.githooks/pre-push`：调用 `tools/clean-check.ps1`，发现未被 `.gitignore` 覆盖的临时/缓存文件（`*.log`、`*.bak`、`docs` 下 `_*.png`、`node_modules/.vite` 等）时以非零退出、阻止推送。
- 启用方式（每份 clone 一次）：`git config core.hooksPath .githooks`。本机已启用。
- 跳过钩子（仅确需时）：`git push --no-verify`。

**AI / 贡献者清理约定（不做系统定时任务）**
- 不注册任何 Windows 计划任务；清理由 AI/贡献者在流程中主动执行。
- 每次提交、推送前：`powershell -ExecutionPolicy Bypass -File tools\clean-check.ps1`（`pre-push` 钩子会自动执行同一检查并阻止不合规推送）。
- 任务收尾时：`powershell -ExecutionPolicy Bypass -File tools\clean.ps1 -Stale`（只清临时日志/未跟踪备份/docs 临时图/空标题目录，不删 `target`、不动已跟踪文件）。
- 产物与缓存不入库：`artifacts\`、`target\`、`dist\`、`dist-bin\`、`dist-linux\` 均在 `.gitignore` 内，仓库只保留源码、文档与必要截图。

**Windows 脚本编码约定**
- `.ps1` / `.bat` 统一 **ANSI（GBK）+ CRLF、无 BOM**：PowerShell 5.1 与 `cmd.exe` 都按本地 ANSI 解析；UTF-8 BOM 会打坏 `cmd` 批处理（首行 `@echo off` 变成带 BOM 的标记）并影响部分旧工具。
- 中文 `.ps1` 用 ANSI 保存后，PS 5.1 默认按 ANSI 读取，注释与字符串正常；不得再写 BOM。
- `.sh` / `.yml` / `.json` / `.ts` / `.css` 等仍为 LF（由 `.gitattributes` 约束）。

### 16.33 `build.bat` 交互菜单与产物策略（2026-12-05）

- 双击 `build.bat`（无参数）显示编号菜单，输入数字后回车执行对应命令，结束后 `pause`；带参数时（如 `build.bat windows`）按原样直接执行并把退出码传给调用方，便于 CI/脚本调用。
- 菜单命令：`clean`、`windows`、`linux`、`android-debug`、`android-release`、`msi`、`all`，编号 1–7，0 退出。
- `build.bat` 只做 `chcp 936` + 转调 `tools\package.ps1`，不承载构建逻辑；编码为 ANSI（GBK）+ CRLF、无 BOM。
- 产物统一输出到 `artifacts\`，该目录整体不入库（`/artifacts/` 在 `.gitignore`），仓库中不提交 exe/MSI/APK/二进制/`latest.json`/签名；需要产物时本地运行 `build.bat` 相应命令。
### 16.34 增量更新渲染、停止发送与 Android 设备名（2026-12-05）

**问题**
- 发送时鼠标悬停控件闪烁、点击「停止发送」无反应；接收端开始接收前一秒也闪烁。
- Android 端设备名一直是 `LanPipe-Device`，没有取系统手机名称。

**根因**
- 传输进度事件每 200ms 触发一次状态通知，旧实现里 `send`/`receive` 视图在通知时**整页/整卡重建 DOM**：悬停中的节点被替换 → hover 态丢失（闪烁）；点击时 mousedown 与 click 之间节点被替换 → click 不派发（停止按钮无效）。
- 组件样式里的 `display` 覆盖了 UA 的 `[hidden]`，导致用 `hidden` 做显隐的常驻节点（横幅、停止按钮）仍然可见——修复过程中先暴露为「两个空白横幅框」「已完成状态仍显示停止接收」。
- `settings.rs` 的默认设备名取 `COMPUTERNAME`，Android 上不可用，于是兜底成 `LanPipe-Device`。

**修复**
- `src/views/send.ts` / `src/views/receive.ts` 改为「构建一次 + 就地更新」：`mountSend()`/`mountReceive()` 返回 `build()` 的 `{ el, update }`，`subscribe(view.update)`；设备列表、最近接收列表只在这些集合的签名变化时重建。
- `src/views/send-staged.ts` 改为 `createStagedCard(): { el, update() }`：标题、停止/清空按钮、主按钮常驻；行节点按 `staged` 签名复用，进度只改文本与条宽；停止按钮点击时读 `getState().transfer` 的当前 sessionId（不闭包旧值）。
- `src/views/receive-current.ts` 改为 `createReceiveCurrent(): { el, update() }`：idle 卡与传输卡只建一次，只切 `hidden`、改文本与条宽。
- `src/views/receive.ts` 的横幅改为常驻，只切 `hidden` 与文案。
- 全局规则 `[hidden] { display: none !important; }`（`src/styles/components.css`），避免组件 `display` 覆盖。
- 发送开始时用暂存统计（`stagedDetail`/`stagedSummary`）预填 `filesTotal/bytesTotal`，不再显示 `0/0`；发送中行内进度文案固定为「已完成 / 该条目总字节」。
- Android 设备名：`LanPipeNativePlugin.kt` 新增 `deviceName` 命令（`Settings.Global.DEVICE_NAME` → `Settings.Secure bluetooth_name` → `Build.MODEL`）；Rust 增加 `android_device_name`；`src/actions.ts` 的 `adoptAndroidDeviceName()` 只在显示名为空或仍为 `LanPipe-Device` 时覆盖，并写回配置、刷新本机信息、重启网络服务。

**验证**
- 发送 4 万个小文件期间，跨 5 次进度更新的 `.staged-card` 与停止按钮节点引用不变（`stableCard/stableBtn: true`），标题从 0% 递增，行内「1.32 MiB / 9.77 MiB」与整体百分比一致。
- 点击「停止发送」后回到待发送清单；接收端「停止接收」后进入「已停止」并提示可续传。
- 空闲接收页不再出现空白横幅；`[hidden]` 规则下完成态不显示停止按钮。

### 16.35 设备名多来源读取、按字节估算进度与速度/ETA（2026-12-05）

**设备名（Android）**
- 现象：ColorOS / HyperOS 等国产 ROM 上仍显示默认 `LanPipe-Device`。
- 根因：只读了 `Settings.Global.DEVICE_NAME` 与 `Settings.Secure "bluetooth_name"`，这两处在不少国产 ROM 上是空的；真正的「关于本机」名称在各厂商自己的属性里。
- 读取顺序（`LanPipeNativePlugin.deviceName`）：
  1. `Settings.Global.DEVICE_NAME`（AOSP 标准，Android 7.1+）
  2. `Settings.Secure "bluetooth_name"`、`Settings.System "device_name"`
  3. 厂商市场名属性（一次性 `getprop` 后按 key 取）：`ro.product.marketname`（[小米 HyperOS 官方推荐](https://dev.mi.com/xiaomihyperos/documentation/detail?pId=1635)、vivo/三星等亦使用）、`ro.product.vendor.marketname`、`ro.product.odm.marketname`、`ro.vendor.oplus.market.name`（OPPO/OnePlus/realme ColorOS）、`ro.oppo.market.name`、`ro.vivo.market.name`、`ro.config.marketing_name`（华为 EMUI）
  4. `Build.MODEL` 兜底
- 返回 `{ name, source, sdk, manufacturer, model }`，`source` 是命中的 key（如 `ro.vendor.oplus.market.name`），诊断页新增「设备名」「设备名来源」两行。
- `adoptAndroidDeviceName` 仍只在显示名为空或仍为 `LanPipe-Device` 时覆盖一次；Kotlin 侧 `Log.i(TAG, "deviceName name=… source=…")` 便于 logcat 定位。
- 验证提示词：`docs/mobile/ANDROID-DEVICE-NAME-PROMPT.md`。

**进度条按字节估算**
- 接收卡片整体百分比改为优先按字节（`bytesDone / bytesTotal`），字节总数未知时才退回文件数；发送侧标题百分比原本就是字节口径，保持不变。
- 逐文件行内进度本就是该文件字节比，不动。

**速度与剩余时间**
- 旧实现只在「事件间隔 > 200ms」时算瞬时速度，且首帧直接为 0；剩余时间用了 `fmtTime()`（日期格式化）显示成「1/1 08:00」。
- `store.ts` 改为：瞬时速度 EMA（0.5 权重）+ 本次会话平均速度（`bytesDone / 已用时间`）兜底；`receive-current.ts` 的 ETA 用 `fmtSeconds((bytesTotal - bytesDone) / speed)`，速度不足 1 KiB/s 时显示「—」。

**窄屏停止按钮**
- 「停止发送」「停止接收」改为图标 + 文字；`@media (max-width: 430px)` 下隐藏文字只留停止图标，避免手机窄屏挤压标题。

### 16.36 接收端会话结束语义、发送方名称与 MSI 去除 lanpipe_lib.dll（2026-12-09）

**问题**
- 接收来自 Android 的文件时，对端停止发送后接收端仍停在「正在接收」，进度不动；「来自设备」显示未知；窗口被遮挡/最小化后界面看起来卡住不刷新（手动右键刷新恢复）。
- MSI 安装后 `C:\Program Files\LanPipe\` 会多出 `lanpipe_lib.dll`（cdylib 产物）。

**根因与修复**
- 接收端会话生命周期：控制连接 EOF/读错误时旧代码直接 `return`，既不 `end_session` 也不发终止事件。但控制连接会被复用为 0 号数据流、Done 又走新连接，不能一断就判结束，因此引入 `Session.open_conns: AtomicUsize` + `ConnGuard`：每个连接 +1，`Drop` 时 -1；减到 0 后再等 1500ms 宽限，若仍为 0 则 `abort_remote()`（仍在会话表中才 `emit_cancelled()` + `end_session()`），日志 `recv: 对端断开，会话 … 结束（可续传）`。
- 发送方名称：协议 `Offer` 增加 `#[serde(default)] sender_name`（旧版本为空串）；`TransferEvent::Incoming` 增加 `peer_name`；发送端导出 `send_paths_cancellable_named(...)`（桌面用配置里的显示名，CLI 用 `COMPUTERNAME`→`HOSTNAME`→`lanpipe-cli`）；前端 `store` 的 incoming 事件写 `peerName`，接收卡片显示真实名称。
- UI 刷新：`requestAnimationFrame` 在被遮挡/最小化的 WebView2 中可能不触发，`store.notify()` 增加 `setTimeout(flush, 48)` 兜底（flush 幂等），避免界面看似卡死。
- MSI：`[lib] crate-type` 含 `cdylib`（Android 需要），Windows 构建会生成 `lanpipe_lib.dll` 并被 Tauri 一起打包。`tools/package.ps1` 的 msi 步骤改为 `tauri build --no-bundle` → 删除 `target\release\lanpipe_lib.dll` → `tauri bundle --bundles msi`；实测安装目录只剩 `lanpipe.exe` + 卸载快捷方式。

**验证**
- 新增回归测试 `crates/lanpipe-net/tests/receiver_abort.rs`：收 Offer（`sender_name: "断线的手机"`）→ 读 Accept → drop 控制连接 → 5s 内收到 `Cancelled { direction: "receive" }` 且 `peer_name` 正确。
- 端到端：CLI 发送 4 GiB、接收页显示「来自 WIN-2H1782KNJDF」；中途 kill CLI 后约 1.5s 变「已停止」并显示可续传提示，日志出现 `recv: 对端断开`。
- 门禁：`cargo test --workspace --all-targets` 16 passed（lib 6、e2e 2、resume 1、resync 1、cancel 1、send_cancel 1、receiver_abort 1、proto 3）；clippy `-D warnings` 通过；`check-i18n` missing none。
- 构建环境注意：若本机已有 LanPipe 实例占用单实例与 `%LOCALAPPDATA%\com.lanpipe.desktop\EBWebView`，新进程会静默退出或 `window build FAILED: HRESULT(0x800700AA)`（资源占用）。测试前先结束所有 `lanpipe.exe`/`LanPipe.exe` 并等待数秒；救急可临时设置 `WEBVIEW2_USER_DATA_FOLDER` 指向独立目录。
### 16.37 版本 0.1.3（2026-12-10）

- 版本号统一到 `0.1.3`：`Cargo.toml`（workspace）、`package.json`、`apps/desktop/src-tauri/tauri.conf.json`、`docs/INSTALL.md`（适用版本与最后更新日期）、Android 提示词/设计文档中的示例文件名。
- 本版内容：0.1.2 之后的界面与协议修复汇总（增量渲染防闪烁、停止发送/接收、逐文件进度、按字节进度与速度/ETA、Android 设备名与权限/接收目录/分享/WebView 83 兼容、接收端对端断开结束会话与发送方名称、窗口后台刷新兜底、MSI 去除 `lanpipe_lib.dll`），详见 `CHANGELOG.md` 的 `[0.1.3]` 段。
- 发布：`.github/workflows/release.yml` 的 Windows 打包步骤改为 `tauri build --no-bundle` → 删除 `target/release/lanpipe_lib.dll` → `tauri bundle --bundles msi`，Release 资产与本地 `tools/package.ps1 -Bundles msi` 行为一致（安装目录不含 dll）。
- README 由用户自行维护，本版未改动（其中版本号可能仍显示 0.1.2）。
### 16.38 v0.1.3 Release 发布记录（2026-12-10）

- Release 工作流在 `v0.1.3` 首跑失败于「收集 Windows 产物」：`tauri build --no-bundle` + `tauri bundle --bundles msi` 只产出 MSI，`.msi.sig` 由 `tools/publish-release.ps1` 在后续步骤生成，收集步骤提前复制 `.sig` 时源文件不存在 → 修复为「收集 msi/exe → 生成 latest.json 时签名 → 校验四项齐全」（提交 `e3819b1`），随后删除并重建 tag `v0.1.3` 重新触发。
- 发布结果：run `48360616963` 两个 job 均 success；Release `v0.1.3` 资产 6 项——`LanPipe_0.1.3_x64_zh-CN.msi` 4,194,304 B、`.msi.sig` 436 B、`LanPipe_0.1.3_x64-windows.exe` 10,706,944 B、`LanPipe_0.1.3_x86_64-linux` 8,750,168 B、`lanpipe-cli_0.1.3_x86_64-linux` 1,131,336 B、`latest.json` 881 B。
- 校验：`releases/latest/download/latest.json` 返回 200、无 BOM、`version=0.1.3`、URL 指向 `v0.1.3` 的 MSI；安装该 MSI 后 `C:\\Program Files\\LanPipe\\` 只有 `lanpipe.exe`（`ProductVersion=0.1.3`）与卸载快捷方式，**无 `lanpipe_lib.dll`**，卸载干净。
- 本地 `artifacts/` 同步为 0.1.3（MSI/exe/sig/两个 Linux 二进制/Android arm64 APK/latest.json）；README 仍为 0.1.2 文案（用户要求不改）。

### 16.39 多架构构建：Linux ARM64、Android x86_64、Windows ARM64（2026-12-17）

**目标**：`tools/package.ps1` / `build.bat` 增加 Linux ARM64、Android x86_64、Windows ARM64 三套产物；CI `release.yml` 同步扩产。

**脚本（保持 ANSI/GBK(CP936)+CRLF 编码，勿改 UTF-8/BOM；`build-linux.sh` 为 UTF-8 LF）**
- `tools/build-linux.sh`：新增 `ARCH=x64|arm64`（默认 x64）。`arm64` 时：
  - 输出名追加 `-arm64`：`dist-linux/lanpipe-arm64`、`dist-linux/lanpipe-cli-arm64`；
  - `cmd_deps` 检查 `aarch64-linux-gnu-gcc/ar`、arm64 `pkg-config` 模块（`PKG_CONFIG_PATH=/usr/lib/aarch64-linux-gnu/pkgconfig:/usr/share/pkgconfig` + `PKG_CONFIG_LIBDIR=...`，只设 LIBDIR 会漏检）、Rust target `aarch64-unknown-linux-gnu`；
  - `build_cli`：交叉默认 `CLI_TARGET=aarch64-unknown-linux-musl`（可覆盖）；
  - `build_desktop`：`PKG_CONFIG_ALLOW_CROSS=1` + 上述 PKG_CONFIG 变量 + `CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc`、`CC_aarch64_unknown_linux_gnu`、`AR_aarch64_unknown_linux_gnu`，`CARGO_TARGET_DIR=$ROOT/target/Linux_arm64_target`（2026-12-18 起统一到项目 `target/`，见 §16.40）；
  - `deps` 失败时按架构打印 `ports.ubuntu.com` + `dpkg --add-architecture arm64` 安装提示。
  - `pkg_ok` 同时传 `PKG_CONFIG_PATH` 和 `PKG_CONFIG_LIBDIR`；Rust target 检测用 `libstd*.rlib` 通配（不存在 `libstd.rlib`）。
- `tools/build-linux.ps1`：新增 `-Arch x64|arm64`；按架构设置 `OutSuffix`、`ExpectedMachine`（x86-64 `0x3E` / AArch64 `0xB7`）、`CliTarget`、`LinkerEnv`、`WslArchPrefix`；`Test-RustTarget`/`Ensure-RustTarget` 用 `libstd*.rlib`；`Invoke-InWsl` 排除 `target-linux`/`target-arm64` 并传 `ARCH=arm64`；arm64 桌面回拷 `dist-linux\lanpipe-arm64` 并校验 ELF e_machine；头注释说明编码为 ANSI/GBK。
- `tools/package.ps1` 新命令：
  - `windows-arm64` → `LanPipe_<version>_arm64-windows.exe`；
  - `linux-arm64` → `LanPipe_<version>_aarch64-linux` + `lanpipe-cli_<version>_aarch64-linux`；
  - `android-x86-debug` / `android-x86-release` → `LanPipe_<version>_x86_64-android[-debug].apk`；`Build-Android -Abi x86_64`，用 `Test-ApkAbi`（Zip 内 `lib/<abi>/` 前缀，Rust 目标名先映射到 APK 的 ABI 目录：`aarch64`→`arm64-v8a`、`x86_64`→`x86_64`；2026-12-18 修正，见 §16.40）确认 ABI 正确、`Find-AndroidApk` 按时间倒序 + ABI 匹配避免拿到上一次构建的 APK；`apksigner` 统一加 `--v4-signing-enabled false`（不产出 `.idsig`）；
  - `all` 仍只做原 5 步（windows/msi/linux/android-debug/android-release）；`-Bundles` 别名新增 `exe-arm64`、`linux-arm64`、`android-x86`；`help` 同步。
- `build.bat` 菜单 11 项：1 clean / 2 windows / 3 windows-arm64 / 4 linux / 5 linux-arm64 / 6 android-debug / 7 android-release / 8 android-x86-debug / 9 android-x86-release / 10 msi / 11 all / 0 退出。

**本机验证（Windows Server 2022 x64 + WSL lanpipe-build）**
- `build-linux.ps1 -Command cli -Arch arm64`：`dist-linux\lanpipe-cli-arm64` 1,027,112 B，ELF aarch64（e_machine 0xB7），SHA256 `c9ad13e2…e81102`。
- `build-linux.ps1 -Command desktop -Arch arm64`（WSL 交叉，8m03s）：`dist-linux\lanpipe-arm64` 8,067,728 B，ELF 64-bit ARM aarch64，SHA256 `cc0efce2…0b9a84`。
- `package.ps1 android-x86-debug`：`artifacts\LanPipe_0.1.3_x86_64-android-debug.apk` 183,378,414 B（debug 含全量符号；APK 内仅 `lib/x86_64/liblanpipe_lib.so`），V3 签名校验通过。
- `package.ps1 windows-arm64`：本机可构建，产物 `LanPipe_0.1.3_arm64-windows.exe`（PE machine `0xAA64`，≈9.35 MB）。

**Windows ARM64 本机构建要点（踩坑记录）**
- MSVC ARM64 工具链：`VS BuildTools` 需装 `Microsoft.VisualStudio.Component.VC.Tools.ARM64`（`VC\Tools\MSVC\14.44.35207\bin\Hostx64\arm64\cl.exe` + `lib\arm64\{msvcrt,vcruntime,libcmt}.lib`；安装期间 `download.visualstudio.microsoft.com` 极慢，可能反复超时重试，装完 CRT 库才齐全）。
- 依赖 `ring 0.17.14` 在 `target.os == windows && target.arch == aarch64` 时强制 `clang` 编译 C/汇编（`build.rs` `configure_cc`），MSVC `cl.exe` 不行。
- 本机无 LLVM，但 **Android NDK 自带 `clang.exe`（21.0.0）可替代**：设 `CC_aarch64_pc_windows_msvc=<ndk>\...\clang.exe`、`CXX_aarch64_pc_windows_msvc=clang++.exe`、`AR_aarch64_pc_windows_msvc=llvm-lib.exe`，并给 `CFLAGS_aarch64_pc_windows_msvc` 传 MSVC/SDK 头目录：`-isystem<MSVC>\include -isystem<SDK>\ucrt -isystem<SDK>\um -isystem<SDK>\shared`（用 8.3 短路径或任意无空格路径；`-imsvc` 在 NDK clang 上不支持，`-isystem` 支持）；`TEMP/TMP` 指向可写目录（否则 clang 报 `unable to make temporary file: Permission denied`）。`tools/package.ps1` 的 `Get-WindowsArm64Toolchain` / `Initialize-WindowsArm64Env` 已按此自动探测（PATH → LLVM → VS Llvm → Android NDK clang）并设置上述环境变量，链接仍用 MSVC `link.exe`（rustc 自动找到 arm64 库）。
- 交叉编译不依赖 `CARGO_TARGET_AARCH64_PC_WINDOWS_MSVC_LINKER`（默认 MSVC linker 可链接）。

**CI（`.github/workflows/release.yml`）**
- `windows-arm64` 作业：`runs-on: windows-11-arm`（公开仓库公共 ARM64 runner，现为 VS2026 镜像），`continue-on-error: true`；`检查 Clang` 使用 pwsh 在 PATH、LLVM 安装目录、Visual Studio 各版本、hostedtoolcache 中递归查找 clang（缺失时 Chocolatey 安装 LLVM）；自动探测 MSVC ARM64 与 Windows SDK 并注入 ring 所需环境变量；构建 `aarch64-pc-windows-msvc` 并追加发布 `LanPipe_<ver>_arm64-windows.exe`。
- `linux` 作业改为矩阵：`x64`/`ubuntu-22.04` 与 `arm64`/`ubuntu-24.04-arm`，`ARCH` 传入 `build-linux.sh`，产物 `LanPipe_<ver>_{x86_64,aarch64}-linux`、`lanpipe-cli_<ver>_{x86_64,aarch64}-linux`。
- `android` 作业：Rust targets 加 `x86_64-linux-android`；一次循环 `aarch64`/`x86_64` 构建 + zipalign + apksigner（`--v4-signing-enabled false`），产出 `LanPipe_<ver>_arm64-android.apk` 与 `LanPipe_<ver>_x86_64-android.apk`，并打印 `unzip -l` 的 `lib/<abi>/liblanpipe_lib.so` 校验行。

**WSL 构建环境注意（2026-12-17 实测）**
- 同一 WSL 发行版里 `libwebkit2gtk-4.1-dev` / `libayatana-appindicator3-dev` 的 **amd64 与 arm64 开发包不能共存**（安装其中一个会替换另一个）：切到 `ARCH=arm64` 前需装 `:arm64` 版本，切回 x64 桌面构建前需重装 `:amd64` 版本；`deps` 失败提示里已给出两条命令。`-Command deps` 会按 `ARCH` 显示正确的库目录标题（x64 显示「本机 x86_64」）。
- `build-linux.ps1` 的 WSL 同步已 `--exclude 'apps/desktop/src-tauri/gen/android'`：Android 构建产生的 `buildSrc/.gradle/*.lock` 在 `/mnt/f` 上会让 rsync 报 `Input/output error (5)` 并以退出码 23 失败。
- 本机 `windows-arm64` 的 MSVC ARM64 工具链（VS BuildTools `VC.Tools.ARM64`）与 NDK clang 已就位；`tools/package.ps1 windows-arm64` 可自动探测并构建成功。
- Linux 桌面二进制为 GLIBC 动态链接，运行依赖系统 WebKitGTK 4.1 / GTK3（`libwebkit2gtk-4.1-0` 等）；ARM 设备缺库时按 `docs/INSTALL.md` §2.2 安装（Debian 12+/Ubuntu 22.04+ 源均提供 arm64 包），无桌面环境可用静态 musl CLI。

### 16.40 构建缓存统一、清理与发布流程收尾（2026-12-18）

**目标（用户要求）**：把所有平台的构建缓存统一收进项目 `target/`；`clean` 默认保留编译缓存、只清产物与 Android 增量产物；修复 Android 增量构建打包旧 `.so` 的问题；本轮脚本改动合并为一个提交（不新增版本 tag），随后重发布既有 `v0.1.3`（更新日志正文指向 CHANGELOG，并补充 ARM 产物）。

**缓存与产物布局**
- 各平台编译缓存：`target/Windows_x86_64_target/`、`target/Windows_arm64_target/`、`target/Linux_x86_64_target/`、`target/Linux_arm64_target/`、`target/Android_arm64_target/`、`target/Android_x86_64_target/`（`CARGO_TARGET_DIR`）。
- 共享缓存与临时目录：`target/cache/{cargo-home,gradle-home,android-home,tmp}`（`CARGO_HOME`、`GRADLE_USER_HOME`、`ANDROID_USER_HOME`、`TEMP`/`TMP`）；`target/cache/tmp` 下再分 `win-arm64`、`apk`、`wsl` 子目录，避免并发构建互相删文件。
- 最终产物仍统一复制到仓库根 `artifacts/`（`package.ps1` 的 `Publish-Artifact`），来源路径随平台 target 目录变化。
- 2026-12-18 之前各平台缓存直接放在 `target/` 根（`release/`、`debug/`、`aarch64-linux-android/` 等）或 `F:\Projects\.lanpipe-build\`；本次已迁移复用，旧目录不再被脚本引用。WSL 构建使用 `/mnt/f/Projects/lanpipe/target/Linux_{x86_64,arm64}_target`（`build-linux.sh` 默认 `$ROOT/target/Linux_<arch>_target`），`build-linux.ps1` 通过 `CARGO_TARGET_DIR` 传入。
- 本机实测统一后首次构建会重编一次（路径与 `CARGO_HOME` 变化导致 fingerprint 失效，属一次性迁移成本）；之后热构建正常。

**脚本改动（保持 ANSI/GBK+CRLF；`build-linux.sh` UTF-8 LF；修改请用 Python 读写再回写编码）**
- `tools/package.ps1`：新增 `Get-PlatformTargetDir`/`Get-BuildCacheDir`；`Initialize-Toolchain` 设 `CARGO_HOME=target\cache\cargo-home`；`Ensure-Frontend` 支持 `-ForceFrontend`（`Test-FrontendFresh` 判断 `dist\index.html` 是否比 `apps/desktop/src`、`index.html`、`vite.config.*`、`package.json` 新）；`Build-Windows`/`Build-WindowsArm64`/`Build-Msi`/`Build-Linux*`/`Build-Android` 改用新缓存目录；`Build-Msi` 不再依赖 `apps\desktop\src-tauri\target`；新增 `Reset-AndroidBuildProducts`（每次 Android 构建前清 `gen\android\app\build`、`gen\android\build`、`.gradle`、`.kotlin`、`buildSrc\{build,.gradle}`、`app\src\main\jniLibs`，保留 `target\Android_*_target` 与 `target\cache`）；`Test-ApkAbi` 把 Rust 目标名映射为 APK 内 ABI 目录（`aarch64`/`arm64`→`arm64-v8a`、`x86_64`→`x86_64`、`armv7`→`armeabi-v7a`、`i686`→`x86`）；`Invoke-Clean` 新增 `-IncludeCache`（对应 `-All`），默认保留平台 target 与 `target\cache`（仅清 `cache\tmp\{apk-tmp,work}` 等临时物），清 `dist`、`dist-linux`、`dist-bin`、旧布局缓存目录、旧 `*.log`、`artifacts\` 内容（保留 `.keys`）；帮助文案更新。
- `tools/build-linux.ps1`：`CARGO_TARGET_DIR=target/Linux_<arch>_target`；`Build-Cli` 交叉时传 `CARGO_HOME`；WSL 共享缓存 `target/cache/cargo-home`（`CARGO_HOME` 传入）；WSL 脚本按架构生成到 `target\cache\tmp\wsl-build-<arch>.sh`、源码目录按架构独立为 `/root/lanpipe-src-<arch>`（避免并发构建互相覆盖）；`-SkipFrontend` 已构建前端时 `SKIP_FRONTEND=1` 并跳过 rsync 的 `dist`；`Invoke-InWsl` 排除 `target`、`target-linux`、`target-arm64`、`dist-linux`、`dist-bin`、`artifacts` 等。
- `tools/build-linux.sh`：`CARGO_HOME` 默认 `$ROOT/target/cache/cargo-home`；`CARGO_TARGET_DIR` 按 `ARCH` 指向 `target/Linux_*_target`；`cmd_bundle`/`cmd_clean` 路径同步；`SKIP_FRONTEND=1` 跳过前端构建。
- `tools/clean.ps1`：`-All` 清理增加 `jniLibs` 与 Android 构建中间目录；头注释更新「默认保留编译缓存」（仍不删 `.git`/源码/锁文件/`.keys`/`artifacts` 目录）。
- `tools/clean-check.ps1`：允许的缓存目录列表加入 `jniLibs` 等新路径。
- `tools/make-portable.ps1` / `tools/publish-release.ps1`：默认路径改为 `target\Windows_x86_64_target\release\lanpipe.exe`、`artifacts\latest.json`。
- `build.bat`：`clean` 菜单文案与新行为一致，底部提示 `build.bat clean -All` 才会清空缓存。
- `.gitignore`：新增 `gen/android/app/src/main/jniLibs/` 等 Android 构建产物；`.gitattributes` 修正为 `*.bat -text`、`*.ps1 -text`（脚本为 GBK+CRLF，禁止 git 自动换行转换）。

**增量构建修复（`apps/desktop/src-tauri/build.rs`）**
- 旧代码 `cargo:rerun-if-changed=../../dist` 解析到不存在的 `apps/dist`，且 `built_at.txt` 每次构建重写、被 `lib.rs` 的 `include_str!` 引用，导致 **每次构建都重编 `lanpipe`**（release LTO 下约 4 分钟）。
- 修复：`rerun-if-changed=../../../dist`、`src`、`../../../crates`、`../Cargo.toml`、`tauri.conf.json`；保留 `built_at.txt` 作为单次运行内的构建时间戳。实测：未改动时 `build.bat windows` 3.1s（cargo 1.2s）、`build.bat linux` 28.4s（WSL cargo 22s）；改前端/源码仍会重编 `lanpipe`（约 4 分钟，LTO 单 codegen unit 的预期代价）。

**CI 与发布**
- `tools/release-notes.mjs`：从 `CHANGELOG.md` 读取指定版本的「变更/修复/新增」生成 Release 正文（含重发布说明与 CHANGELOG 链接，`--out` 输出文件；无该版本时回退说明）。
- `.github/workflows/release.yml`：各构建作业改用统一缓存目录与 `artifacts/` 路径；`release`/`windows-arm64`/`linux`/`android` 在 `push` 时以 `body_path: release-notes.md`、`generate_release_notes: false` 创建/追加资产；`android` 作业在循环内清 `app/build` 与 `jniLibs`、读取 `universal/release` 下 APK，并校验 `lib/<abi>/liblanpipe_lib.so`；新增 `finalize` 作业（`needs` 全部构建作业），删除 `.idsig`、检查关键资产是否存在、用 `gh release edit --notes-file` 统一回写正文（`GH_TOKEN` 用 `secrets.GITHUB_TOKEN`）。
- 重发布既有 `v0.1.3` 不新增 tag：把 `v0.1.3` 指向合并后的新提交并 `git push --force origin refs/tags/v0.1.3`，由 tag 触发 Release 工作流；`CHANGELOG.md` 的 `[0.1.3]` 改为 `2026-12-18` 并合并原 `[未发布]` 条目，Release 正文指向 CHANGELOG。

**CI 重发布运行与修复记录（run 50143186684 → 50149547450 → 50153378319）**
- 首轮（run 50143186684，commit a6b36dd）：`release`（Windows x64）、`linux`（x64 + arm64 桌面与 CLI）成功；`windows-arm64` 失败（`检查 Clang` 步骤退出码 1，当时无日志权限未能确认具体原因）；`android` 失败（日志不可下载；本地 Android release 构建正常，疑与覆写 `CARGO_TARGET_DIR` 相关）；`finalize` 因 `needs` 失败被跳过。
- 第二轮（run 50149547450，commit 77c98da）：`release`/`linux` 成功；`android`、`windows-arm64` 仍失败，`检查 Clang` 注解仅显示「Process completed with exit code 1」，日志需登录无法读取。查证：`windows-11-arm` 镜像已切换为 **VS2026**（`C:\Program Files\Microsoft Visual Studio\18\Enterprise`，LLVM 22.1.8 由 `Install-LLVM.ps1` 装到 `C:\Program Files\LLVM` 并加入机器 PATH），旧步骤的 `vswhere`/固定路径思路在 VS2026 新布局下不可靠。
- 最终修复（commit b45b4ea）：
  - `windows-arm64` 的 `检查 Clang` 改用 `shell: pwsh`：`Get-Command clang.exe` → 递归搜索 `C:\Program Files\LLVM`、`C:\Program Files (x86)\LLVM`、`C:\LLVM`、`C:\Program Files\Microsoft Visual Studio`、`C:\Program Files (x86)\Microsoft Visual Studio`、`C:\hostedtoolcache`；仍找不到时 `choco install llvm -y` 兜底；失败时输出 `::error::` 与目录/PATH 诊断。MSVC 根按 VS 版本目录嵌套扫描（兼容 `18\Enterprise\VC\Tools\MSVC\<ver>`），SDK 取 Windows Kits 10，`AR` 取 `llvm-lib.exe`（回退 `lib.exe`）；通过 `GITHUB_ENV` 注入 `CC_aarch64_pc_windows_msvc`/`CXX_...`/`AR_...`、`CFLAGS_...`（MSVC include + Windows SDK ucrt/um/shared 短路径 `-isystem`）与 clang 目录 `PATH`，并输出 `::notice::Clang/MSVC/SDK/AR` 便于注解排障。
  - `android` 作业：打印 `df -h`；构建步骤 `set -euo pipefail` + `tee "$RUNNER_TEMP/android-<label>.log"` + `PIPESTATUS` 判失败；新增 `上传 Android 构建日志`（`if: always()`，artifact `LanPipe-android-logs-<ref>`）；不再覆写 `CARGO_TARGET_DIR`（使用默认 `target/`，与 `swatinem/rust-cache` 恢复路径一致）。
  - `finalize` 改为 `if: always() && github.event_name == 'push'`。
- 本地 Android release 验证：`build.bat android-release` 5 分 03 秒（Rust release 3m06s，Gradle 0.6m），产物 `artifacts\LanPipe_0.1.3_arm64-android.apk`（8,428,777 B），`apksigner verify` 通过（debug keystore，仅安装测试），APK 内仅 `lib/arm64-v8a/liblanpipe_lib.so`。
- 最终运行（run 50153378319，commit b45b4ea，tag `v0.1.3` → annotated `2de72e8`）：**5 个作业全部成功**（`release`、`windows-arm64`、`linux` x64/arm64、`android`、`finalize`）。Release `v0.1.3` 资产共 11 个：`LanPipe_0.1.3_x64_zh-CN.msi`（4,194,304 B）+ `.msi.sig`、`LanPipe_0.1.3_x64-windows.exe`（10,706,944 B）、`LanPipe_0.1.3_arm64-windows.exe`（9,351,168 B）、`LanPipe_0.1.3_x86_64-linux`（8,750,168 B）、`LanPipe_0.1.3_aarch64-linux`（8,067,728 B）、`lanpipe-cli_0.1.3_x86_64-linux`（1,131,336 B）、`lanpipe-cli_0.1.3_aarch64-linux`（1,052,984 B）、`LanPipe_0.1.3_arm64-android.apk`（8,424,681 B）、`LanPipe_0.1.3_x86_64-android.apk`（8,961,254 B）、`latest.json`（881 B）；无 `.idsig` 残留。Release 正文由 `tools/release-notes.mjs` 从 `CHANGELOG.md` 生成（含重发布说明，并链接到 `CHANGELOG.md`），`finalize` 校验通过。

**验证记录（本机 Windows Server 2022 x64 + WSL lanpipe-build）**
- `clean -DryRun` 解析成功；默认 `clean` 4.4s 清 54 项/释放 1.22 GB，`artifacts` 12 项/232.71 MB 清空；保留 `target\*_target`、`target\cache`、`dist`。
- `clean` 后 `build.bat windows` 3.1s（缓存命中，未重编）；`build.bat linux` 首次 430.9s（WSL 重编部分 GTK/tauri 与 lanpipe，增量缓存随后生效），复测 28.4s。
- `clean` 后 `build.bat android-debug`：284.6s（Rust 2m39s，Gradle 首次重建）；第二次（保留 cargo 缓存、清 Gradle 产物）50.2s，APK 签名校验通过，产物 `artifacts\LanPipe_0.1.3_arm64-android-debug.apk`（debug 含符号约 180 MB）。
- `android-x86-debug`：205.6s，产物 `artifacts\LanPipe_0.1.3_x86_64-android-debug.apk`（183,390,702 B，SHA256 `4d871448…6c9a`，APK 内仅 `lib/x86_64/liblanpipe_lib.so`），V3 签名校验通过。
- 本地 APK 路径说明：`tauri android build --apk --target <abi>` 产出 `gen\android\app\build\outputs\apk\universal\{debug,release}\`（单 ABI 的 universal 包），与 CI 一致。
- `release.yml` YAML 校验通过（jobs: release/windows-arm64/linux/android/finalize）；`release-notes.mjs` 渲染 `0.1.3` 正文通过；最终运行 50153378319 全部作业成功并完成 Release 校验（详见上文「CI 重发布运行与修复记录」）。

### 16.41 Linux 桌面（Wayland / Denial ARM）窗口不显示修复（2026-12-18）

**用户反馈**：Linux ARM 设备（NVIDIA Tegra 平板 + Denial 合成器，DSI-1 1800x2880@2 → 逻辑 1152x720）运行 Linux 桌面二进制时「命令行无回显、无界面」。

**日志分析（`C:\Users\Administrator\Downloads\log (3).txt`，193 行 `WAYLAND_DEBUG` 客户端跟踪，14:18:53.949–14:18:54.256）**
- 14:18:54.137–.138：`wl_surface#28` → `xdg_surface#29` → `xdg_toplevel#30`（`set_title("LanPipe")`、`set_app_id("LanPipe")`）→ 一次不带 buffer 的 `wl_surface#28.commit()`。
- 之后只有客户端发出的 WebKitGTK/Mesa EGL/DMABUF 探测（`wl_surface#31`、`wl_display#1` 的 Mesa EGL display queue `get_registry`、`wp_presentation`、dmabuf feedback、`wl_surface#36` 创建/销毁），14:18:54.256 最后一条为 Default Queue 的 `get_registry(wl_registry#37)`，日志到此结束。
- **没有** `xdg_surface#29.configure` → `ack_configure` → attach buffer → 再次 commit；即窗口从未 mapped，合成器没有可显示的内容。

**原因判断**
- LanPipe 是 Tauri v2 + GTK3/WebKitGTK，xdg-shell 序列由 GDK/GTK 产生，程序并未手写协议；缺少 `configure` 不是「没注册回调」——`configure` 由 GTK 主循环派发并驱动后续 ack/attach，因此更可能是窗口对象创建后约 0.1 s 内进程卡死/崩溃在 WebKitGTK 的 EGL/DMABUF 初始化，主循环来不及处理 `configure`，与「无回显无界面」现象吻合（用户转来的分析只覆盖了协议现象，没有覆盖为什么没有 configure）。
- 两个高概率触发点：① ARM/NVIDIA/自研合成器（Denial 为 Smithay + Flutter）上 WebKitGTK 的 DMABUF/加速合成路径（Tauri 官方 Linux 图形排查首推 `WEBKIT_DISABLE_DMABUF_RENDERER=1`，NVIDIA 环境常见）；② `desktop_setup` 在 `setup` 钩子内、GTK 主循环开始前同步创建 libappindicator 托盘（GTK 菜单）与窗口并执行 `apply_backdrop`，任一阻塞都会卡住建窗流程。
- 次要问题：Linux 上沿用 Windows 的 `transparent(true)`（RGBA visual）没有材质可透出，却会放大合成兼容问题；自定义 panic hook 吞掉默认输出且只写 `/tmp/LanPipe/lanpipe.log`，导致终端「无回显」。

**修复（`apps/desktop/src-tauri/src/lib.rs`）**
- 新增 Linux 启动环境准备 `prepare_linux_environment()`（在创建 tokio 运行时与 GTK/WebKit 初始化前执行）：
  - 默认 `WEBKIT_DISABLE_DMABUF_RENDERER=1`；`LANPIPE_LINUX_DMABUF=1` 可恢复。
  - 默认保留 WebKitGTK 的 GL 加速合成（2026-12-24 起不再按 NVIDIA/Tegra/Denial 自动回退软件合成，原因与效果见 §16.44）；「禁用硬件加速」（`LANPIPE_DISABLE_HW_ACCEL=1`）或 `LANPIPE_LINUX_SOFTWARE=1` 时设 `WEBKIT_DISABLE_COMPOSITING_MODE=1`；`LANPIPE_LINUX_GL=1` 强制保留 GL。
  - `LANPIPE_GDK_BACKEND=x11` 透传给 `GDK_BACKEND`（强制 XWayland 的逃生开关）。
  - 启动时向日志写入 `linux env: session/wayland/display/gdk_backend/dmabuf_disabled/compositing_disabled`。
- 窗口构建：`transparent(true)` 改为仅 `#[cfg(target_os = "windows")]`；`decorations(false)` 与自绘标题栏保留，Linux 窗口为不透明。
- Linux 托盘推迟到 `on_page_load` 首次触发（首屏加载、主循环已运行）后在 GTK 主线程创建，`Arc<AtomicBool>` 防重复；`LANPIPE_NO_TRAY=1` 完全跳过。`build_tray` 签名改为 `&tauri::AppHandle`（`AppHandle::default_window_icon()` 可用，托盘菜单/事件 API 均接受 `&AppHandle`）；Windows 等平台仍在 `setup` 内同步创建并写日志。
- 无回显修复：`log()` 在 Linux 额外 `eprintln!("[lanpipe] {msg}")`；panic hook 在 Linux 同样回显 `PANIC: ...` 与 backtrace（写文件行为不变）。

**验证**
- Windows：`cargo check --release --features custom-protocol`（`CARGO_TARGET_DIR=target\Windows_x86_64_target`）通过。
- Linux x86_64：WSL `lanpipe-build` 内 `cargo check --release --features custom-protocol`（`CARGO_TARGET_DIR=/mnt/f/Projects/lanpipe/target/Linux_x86_64_target`、`CARGO_HOME=.../target/cache/cargo-home`）4m15s 通过，Linux 条件编译分支全部参与编译；release 构建 9m42s 产出 `target/Linux_x86_64_target/release/lanpipe`（8,767,192 B）。
- 运行（WSL + Xvfb `:99`，`DISPLAY=:99 GDK_BACKEND=x11 LANPIPE_STATE_DIR=/tmp/lanpipe-test-state`）：终端完整输出 `[lanpipe]` 日志；`linux env: session=None wayland=Some("wayland-0") display=Some(":99") gdk_backend=Some("x11") dmabuf_disabled=true compositing_disabled=false`；`setup: window built, url=Ok(tauri://localhost/…), visible=Ok(true)`；`setup: tray ok (after page load)`；X11 窗口树出现 `LanPipe` 1040x760 窗口并截图验证渲染正常（`docs/screenshots/linux-render-check.png`）；日志写入 `/tmp/LanPipe/lanpipe.log`（`$TMPDIR/LanPipe/lanpipe.log`）；仅 WSL 无 D-Bus 会话的 libayatana 警告。
- 运行（WSLg Wayland，`DISPLAY` 未设、`WAYLAND_DISPLAY=wayland-0`）：进程与 `WebKitWebProcess` 存活 >10s，`setup: window built … visible=Ok(true)`、`setup: tray ok`；`WEBKIT_DISABLE_DMABUF_RENDERER=1` 生效（Mesa ZINK 报错后回退，不影响建窗）。
- 本地产物（含本次修复，未上传 Release，供设备测试）：`artifacts\LanPipe_0.1.3_x86_64-linux`（8,767,192 B，SHA256 `6B2D2AF4…F2C7`）；WSL 交叉构建 `ARCH=arm64 bash tools/build-linux.sh desktop`（安装 arm64 开发库后，`SKIP_FRONTEND=1`，14m49s）产出 `artifacts\LanPipe_0.1.3_aarch64-linux`（8,133,264 B，SHA256 `ABC81AF5…E867`，ELF aarch64）。
- 未在 Denial/ARM 设备实测（本机无该环境）；修复基于日志与该环境的已知 WebKitGTK/合成器兼容问题，并保留环境变量开关与日志供现场确认。

**现场排查步骤（给用户）**
1. 直接运行 `./LanPipe_0.1.3_aarch64-linux`，终端应出现 `[lanpipe]` 日志；查看 `/tmp/LanPipe/lanpipe.log`（或 `$TMPDIR/LanPipe/lanpipe.log`）。
2. 若仍不显示：依次尝试 `LANPIPE_LINUX_SOFTWARE=1`、`LANPIPE_GDK_BACKEND=x11`、`LANPIPE_NO_TRAY=1`，并把 `lanpipe.log`（含 `linux env:`、`setup:`、`PANIC:` 行）与 `ls /sys/module | grep -Ei 'nvidia|nvgpu|tegra'`、`echo $XDG_CURRENT_DESKTOP` 一并反馈。
3. 若日志止于 `setup: enter` 且无 `setup: window built`，说明卡在窗口构建/网络初始化；若出现 `setup: window built` 但无 `page_load`，则偏向 WebKitGTK 进程/合成问题（配合上面的软件合成开关定位）。

**说明**：本轮不新增版本 tag；修复以普通提交推送 `dev`/`master`（`v0.1.3` 资产不重发）。

### 16.42 Linux/macOS 默认设备名与「未知设备」（2026-12-23）

**用户反馈**：「Linux下需要从设备上获取主机名或者用户名，当前还是未知设备」

**原因**
- `settings.rs` 的 `default_display_name()` 只读取 `COMPUTERNAME`，Linux/macOS 下缺失即回退 `LanPipe-Device`，新装或未改名的 Linux 设备向对端显示为占位名。
- CLI 自测发送（`run_cli_send`）走 `send_paths`，`sender_name` 为空；接收端 `peer_name` 为空，前端「来自」显示「未知设备」。

**修复**
- `settings.rs`：
  - 新增 `clean_device_name`（取首行、去引号与域后缀、排除 `localhost`、限 64 字符）与 `env_device_name`。
  - `system_hostname()`（Linux：`/proc/sys/kernel/hostname` → `HOSTNAME` → `/etc/hostname` → `hostname` 命令）、`system_username()`（`USER` → `LOGNAME` → `whoami`），仅在非 Android 的 Unix 编译。
  - `default_display_name()`（`pub(crate)`）：Windows 沿用 `COMPUTERNAME` → `USERNAME`；Linux/macOS 用系统主机名 → 当前用户名；Android 保持原占位（由设备名探测/用户修改覆盖）；最终兜底 `LanPipe-Device`。
  - `is_legacy_placeholder()`：空名与「未知设备」各平台均视为未设置；Linux/macOS 的旧占位 `LanPipe-Device` 也迁移；Windows/Android 的 `LanPipe-Device` 不自动改写（可能是用户主动命名）。`normalize()` 调用它，加载配置时即写回真实名称；用户自定义名称保留。
- `lib.rs`：`run_cli_send` 改用 `send_paths_cancellable_named(addr, paths, streams, tx, CancelHandle::new(), settings::default_display_name())`，CLI 发送方也携带设备名。
- 新增 7 个单元测试（`settings::tests`）：清理规则、平台占位判定、保留自定义名、未知占位替换、Linux 占位迁移、默认名可用、Unix 优先主机名。
- 文档：`docs/INSTALL.md` §2.2 补充默认设备名说明；截图 `docs/screenshots/linux-devname.png`。

**验证**
- Windows：`cargo test --release -p lanpipe settings::tests`（`CARGO_TARGET_DIR=target\Windows_x86_64_target`）5 passed（2 个 unix-only 测试不参与）。
- Linux x86_64（WSL `lanpipe-build`）：`cargo test --release -p lanpipe settings::tests` 7 passed（编译 5m06s；需 `libwebkit2gtk-4.1-dev:amd64`，与 arm64 开发包互斥）。
- Linux 运行（Xvfb `:99`、`GDK_BACKEND=x11`、全新配置）：`config.json` 生成 `displayName: "WIN-2H1782KNJDF"`；窗口标题栏显示 `本机 · WIN-2H1782KNJDF · #169`；日志 `setup: window built … visible=Ok(true)`、`setup: tray ok`（`docs/screenshots/linux-devname.png`；WSL 内主机名取自宿主机，Denial 设备上即其自身 `hostname`）。
- 迁移：把配置中的 `displayName` 改回 `LanPipe-Device` 后重启，自动恢复为 `WIN-2H1782KNJDF`（写回配置）。
- 产物（本地重建，未上传 Release、不新增 tag，普通提交推送 `dev`/`master`）：
  - `artifacts\LanPipe_0.1.3_x86_64-linux`：8,768,856 B，SHA256 `B9F1CD67976F0D338645DF2F1D2EAB5A1398D78D1D1835B403BD3D108B247FBA`；
  - `artifacts\LanPipe_0.1.3_aarch64-linux`：8,133,264 B，SHA256 `FA0917C42BD248F7FF78E3EC8BCDCFA50FF1D2294745C375593453859E417455`（WSL 交叉编译，`File: ELF 64-bit LSB pie executable, ARM aarch64`，10m39s）。

### 16.43 禁用硬件加速开关（2026-12-24）

**用户需求**：设置项增加「禁用硬件加速」，默认关闭（即默认开启硬件加速）。

**配置与语义**
- `settings.rs`：`AppConfig.disable_hardware_acceleration: bool`（camelCase `disableHardwareAcceleration`，默认 `false`，旧配置缺省按 `false`）；`env_disables_hardware_acceleration()` 读取 `LANPIPE_DISABLE_HW_ACCEL`（`1/true/yes/on`）作为临时强制开关；`current_hardware_acceleration_disabled(&AppHandle)` = 配置或环境变量；`peek_disable_hardware_acceleration(instance_name())` 供 Linux 在 Gtk/WebKit 初始化前预读配置（候选：`$XDG_CONFIG_HOME/LanPipe[-实例]/config.json`、`$HOME/.config/LanPipe[-实例]/config.json`、exe 同目录 `config.json`）。
- 桌面端保存后需**重启应用**生效（Windows 需重建 WebView2；Linux 需在 Gtk/WebKit 初始化前设置环境变量，无法热切换）；Android 立即切换 WebView 图层。

**各端实现**
- Windows（`lib.rs` `desktop_setup`）：禁用时 `builder.transparent(false)`；WebView2 追加 `--disable-gpu` 并保留 wry 默认 `--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection`（wry 传入自定义参数会替换默认参数）；跳过 DWM 材质（`backdrop` 为 `none`，`backdrop_apply` 也返回 `none`）；`LANPIPE_CDP` 的 `--remote-debugging-port` 与上述参数合并为一条 `additional_browser_args`。
- Linux（`lib.rs` `run()`）：`prepare_linux_environment(disable_hw_accel)` 在 Gtk/WebKit 初始化前调用；默认（未禁用）保留 GL 加速合成并仅关闭 DMABUF 渲染，禁用时强制 `WEBKIT_DISABLE_COMPOSITING_MODE=1` 并强制关闭 DMABUF（见 §16.44）；`LANPIPE_LINUX_GL=1` 仍可覆盖回加速；日志 `linux env: ... compositing_disabled=true hw_accel_disabled=true`。
- Android：`MainActivity` 保存 WebView 引用，`setHardwareAcceleration(enabled)` 设置 `LAYER_TYPE_NONE` / `LAYER_TYPE_SOFTWARE`（WebView 创建后若已禁用立即应用）；`LanPipeNativePlugin` 暴露 `@Command setHardwareAcceleration`；Rust 命令 `android_set_hardware_acceleration`（`mobile.rs`）；前端 `actions.ts` 启动时按配置调用一次、保存后立即调用并 toast `toast.savedHwAccel`。
- UI：设置 →「外观与语言」卡片新增开关 `#set-disable-hwaccel`（提示「默认开启硬件加速；关闭后保存并重启应用生效」）；`saveSettings`/接收页内联保存均携带 `disableHardwareAcceleration`；桌面端切换时 toast `toast.savedRestart`；诊断页「概览」新增「硬件加速」行（启用/已禁用），`diagnostics` 返回 `hardwareAcceleration: "enabled" | "disabled"`。

**验证**
- Windows（release 构建）：`cargo test --release -p lanpipe settings::tests` → 7 passed（2 个 unix-only 不参与；新增 `hardware_acceleration_defaults_to_enabled`、`hardware_acceleration_flag_round_trips_camel_case`）；新 exe 部署到 `%LOCALAPPDATA%\Programs\LanPipe\LanPipe.exe` 后以 `LANPIPE_CDP=9333` 验证：默认 `hardwareAcceleration=enabled`、`backdrop=acrylic`；设置页打开开关并保存 → toast「已保存，重启应用后生效」；重启后诊断 `hardwareAcceleration=disabled`、`窗口材质 none`，日志 `setup: hardware acceleration disabled (software rendering)`、`backdrop: skipped (hardware acceleration disabled)`；再关闭开关重启恢复 `enabled`/`acrylic`。截图 `docs/screenshots/hwaccel-settings.png`、`docs/screenshots/hwaccel-disabled-diagnostics.png`。
- Linux x64（WSL `lanpipe-build`，Xvfb `:99`，`GDK_BACKEND=x11`、`LANPIPE_NO_TRAY=1`）：默认配置 `hw_accel_disabled=false`、`compositing_disabled=false`、`setup: hardware acceleration enabled`；配置 `disableHardwareAcceleration: true` 时 `compositing_disabled=true hw_accel_disabled=true`、`setup: hardware acceleration disabled (software rendering)`、`backdrop: skipped`、窗口 `visible=Ok(true)`；`LANPIPE_DISABLE_HW_ACCEL=1` 同样生效。截图 `docs/screenshots/linux-hwaccel-disabled.png`。
- Android：arm64 release APK 重新构建成功（`apksigner verify` 通过、ABI 校验通过）；未在真机/模拟器重新安装验证开关行为（本机无可用设备），原生调用路径与 Android 侧既有插件机制一致。
- 产物（本地重建，未上传 Release、不新增 tag，普通提交推送 `dev`/`master`）：
  - `artifacts\LanPipe_0.1.3_x64-windows.exe`：10,725,376 B，SHA256 `0734630e1cf073051990e244c662013256009c953386edce912f188587e30470`；
  - `artifacts\LanPipe_0.1.3_x86_64-linux`：8,780,376 B，SHA256 `6814ebef58ddd4ed1f93e9044d8e337167cb46b3300e2f1fa4f21c6d6a5a573b`；
  - `artifacts\LanPipe_0.1.3_aarch64-linux`：8,133,264 B，SHA256 `72bb20fd2a2e104cf2a6bd21bb4f3d86e0298d4d6f383a274a3dff6d1f9d527a`；
  - `artifacts\LanPipe_0.1.3_arm64-android.apk`：8,445,161 B，SHA256 `4e1990f5e66d829f55d77a9bcc1a2471b52da8564764559a0611f5af666940d6`；
  - `artifacts\lanpipe-cli_0.1.3_x86_64-linux`：1,122,640 B，SHA256 `83477279870fd2fe4e5dfb46ebd1b1b466de42342f2c3189d34f1c2986129711`；
  - `artifacts\lanpipe-cli_0.1.3_aarch64-linux`：1,028,072 B，SHA256 `630479766a2fb26c136c230d7e292fc9a4a184c6bf198db8d0fad023b356876b`；
  - debug APK（`arm64`/`x86_64`）未随本轮重编，仍为 2026-12-18 构建。

**环境注意（重要，验收必读）**
- 本工作区 `F:\Projects` 被 DSH 沙箱附加了 `Everyone:(CI)(DENY)(S,DC)`、沙箱 SID 与 `Low Mandatory Level` ACL。把 LanPipe exe 放在 `F:\Projects` 及其子目录下运行时，WebView2 浏览器进程无法启动，`setup: window build FAILED: WebView2 error: WindowsError(Error { code: HRESULT(0x800700AA), message: "请求的资源在使用中。" })`；把同一 exe 放到 `%LOCALAPPDATA%\Programs\LanPipe\` 或 `F:\zztest2\` 等沙箱外目录即正常。**验收/日常运行请使用安装目录或工作区外路径**，勿据此判断程序缺陷。
- `LANPIPE_STATE_DIR` 只重定向状态目录（journal 等），配置文件仍是 `%APPDATA%\LanPipe\config.json`；测试后已恢复 `disableHardwareAcceleration: false`。
- WSL 中 `libwebkit2gtk-4.1-dev` / `libayatana-appindicator3-dev` 的 amd64 与 arm64 包互斥：切到 arm64 构建前需安装 arm64 包，切回 x64 构建前需重装 `:amd64`（`tools\build-linux.ps1 -Command deps` 只检查、不自动安装）。

### 16.44 Linux 渲染默认恢复 DMABUF 合成与轻量动效（2026-12-24/25 更新）

**背景与用户反馈**
- 2026-12-24：`禁用硬件加速` 默认关闭时，用户在 Linux ARM（NVIDIA Tegra 平板 + Denial 合成器）反馈界面反而变卡；补充「不管开不开都卡」。第一次修复（`ba73933`）去掉了 Denial 自动软件回退，但默认仍关闭 DMABUF，用户仍反馈「还是很卡」。
- 2026-12-25：测试端在小米平板 6（Arch Linux ARM、Denial/Wayland、Adreno、2880×1800@120Hz scale 2）用 5 种模式各测 60 秒逐秒帧率（`outputs.zip` 的《LanPipe_渲染模式测试记录》，25fps 为测试采样上限）：
  - `LANPIPE_LINUX_DMABUF=1`（GL 合成 + DMABUF 开启，即测试记录里的「最优模式」）：4/5、~25fps、交互 CPU 5.6s（其余 9.1–10.1s）——唯一流畅组合；
  - 默认（GL 合成 + DMABUF 关闭）：3/5，切换/滚动 ~12–14fps，使用 10.0s；
  - 软件合成（默认 + `LANPIPE_LINUX_SOFTWARE=1` / 开启禁用硬件加速）：2/5；`LANPIPE_GDK_BACKEND=x11`：2–3/5（启动最快但滚动 ~9fps）。
  - Denial 的 `settings.json` 给 `LanPipe.desktop` 注入了 `LANPIPE_LINUX_SOFTWARE=1`、`WEBKIT_DISABLE_COMPOSITING_MODE=0`、`GDK_BACKEND=wayland`、`LD_LIBRARY_PATH=/home/liang/.local/lib/lanpipe`，从桌面图标启动会强制软件模式；测试统一用 `/tmp/lp-test/LanPipe_0.1.3_aarch64-linux` 绕开。
- 结论：卡顿来自两处——(1) 默认关闭 DMABUF；(2) 页面入场动画（400–500ms fade/rise/scale + 100–220ms 延迟）在 WebKitGTK/ARM 上整页重绘掉帧（最优模式首帧 169ms、过渡 668ms；数据页 ~398ms 异步重绘后动画到 ~730ms）。

**修复（`apps/desktop/src-tauri/src/lib.rs`、`src/platform.ts`、`src/styles/motion.css`）**
- `prepare_linux_environment(disable_hw_accel)`（GTK/WebKit 初始化前调用）新语义：
  - 默认（硬件加速开启且非 NVIDIA/Tegra）：保留 GL 合成 + **开启 DMABUF**（不设置 `WEBKIT_DISABLE_DMABUF_RENDERER`，并清除外部注入的 `WEBKIT_DISABLE_*`，其中 `=0/false/no/off` 视为未禁用）；不再因 Denial 环境变量自动软件合成。
  - `nvidia_or_tegra()` 仅看 `/sys/module/nvidia|nvgpu`、`/proc/driver/nvidia/version`、`/sys/module/tegra_drm` 自动回退软件合成；`LANPIPE_LINUX_GL=1` 可强制 GL。
  - 软件合成：`disable_hw_accel`（设置 / `LANPIPE_DISABLE_HW_ACCEL=1`）或 `LANPIPE_LINUX_SOFTWARE=1` → 设置 `WEBKIT_DISABLE_COMPOSITING_MODE=1` 并关闭 DMABUF。
  - 关闭 DMABUF：`LANPIPE_LINUX_DMABUF=0` 或 `LANPIPE_LINUX_DMABUF_OFF=1`（旧 `LANPIPE_LINUX_DMABUF=1` 强制开启仍生效）。
  - 新增 `software_rendering_active(disable_hw_accel)`：Linux 额外检查 `WEBKIT_DISABLE_COMPOSITING_MODE` 是否已设置；`setup:` 日志与诊断页「硬件加速」据此显示实际渲染状态。
- 前端：`src/platform.ts` 新增 `isLinux`（非 Android 且 UA 含 Linux），`applyPlatform()` 设置 `<html data-motion="lite">`；`motion.css` 在 `:root[data-motion="lite"]` 下关闭页面入场与滑动动画（`animation: none !important`），保留 hover、进度条、导航指示条等小过渡。

**验证**
- WSL Ubuntu 24.04 + Xvfb `:99`（`GDK_BACKEND=x11`、`LANPIPE_NO_TRAY=1`、x86_64 release）：
  - 默认：`linux env: ... dmabuf_disabled=false compositing_disabled=false hw_accel_disabled=false`、`setup: hardware acceleration enabled`、窗口 `visible=Ok(true)`；
  - `LANPIPE_LINUX_SOFTWARE=1`：`dmabuf_disabled=true compositing_disabled=true`（`hw_accel_disabled=false`，因设置项未禁用）、`setup: hardware acceleration disabled (software rendering)`；`LANPIPE_DISABLE_HW_ACCEL=1` 与配置 `disableHardwareAcceleration:true`：另 `hw_accel_disabled=true`；窗口 `visible=Ok(true)`；
  - 模拟 Denial 注入 `XDG_CURRENT_DESKTOP=Denial XDG_SESSION_DESKTOP=Denial WEBKIT_DISABLE_COMPOSITING_MODE=0`：保持 `compositing_disabled=false`（不再自动软件，`=0` 被清除）；
  - `LANPIPE_LINUX_DMABUF=0` / `LANPIPE_LINUX_DMABUF_OFF=1`：仅 `dmabuf_disabled=true`；`LANPIPE_LINUX_GL=1` + 软件：`compositing_disabled=false`；外部 `WEBKIT_DISABLE_DMABUF_RENDERER=1` 被清除后 `dmabuf_disabled=false`；
  - arm64 产物 qemu 冒烟（无显示环境，tao 在 `event_loop.rs:219` 预期 panic 前已打印 env）：默认 `dmabuf_disabled=false compositing_disabled=false hw_accel_disabled=false`；`LANPIPE_DISABLE_HW_ACCEL=1` → `true/true/true`。
  - 模拟 NVIDIA：`/sys/module/nvidia` 不存在时由单元测试覆盖判定函数；真机 NVIDIA/Tegra 未实测。
- 产物（本地重建，未新增 tag、不重发 Release）：`artifacts\LanPipe_0.1.3_x86_64-linux`、`artifacts\LanPipe_0.1.3_aarch64-linux` 见下方哈希；`lanpipe-cli_0.1.3_*` 未重编。
- Windows/Android 二进制未重编（本次仅 Linux 分支与前端；`motion.css`/`platform.ts` 影响桌面端，Windows 上 `data-motion="full"` 行为不变）。
- 真机 Denial 建议：移除桌面快捷方式环境里的 `LANPIPE_LINUX_SOFTWARE` 与 `WEBKIT_DISABLE_COMPOSITING_MODE`（`=0` 现已自动忽略，`=1` 仍会强制软件），或设置 `LANPIPE_LINUX_GL=1`；确认日志 `linux env: ... dmabuf_disabled=false compositing_disabled=false hw_accel_disabled=false`。

**产物 SHA256（2026-12-25 重建）**
- `artifacts\LanPipe_0.1.3_x86_64-linux`：8,781,144 B，`5460351e4658622b5de4e27f3b658c6e793cf0a2ad84b27d2fbf93e492b98c10`
- `artifacts\LanPipe_0.1.3_aarch64-linux`：8,133,264 B，`4b3a57624995b7077664ddbaf12d46cf2319083015e28b56173c2463ddaac2ab`
- `lanpipe-cli_0.1.3_*` 未重编（x86_64 `83477279…9711`、aarch64 `63047976…876b`）。

### 16.45 Android 大文件夹导入重写（零拷贝 + 后台流式拷贝 + 清单校验，2026-12-30）

**问题（用户反馈）**：安卓端选择大文件夹时可能加载过慢/应用无响应被系统杀、加载文件不完整、多次导入每次结果不同（哈希对不上）；原实现把所有文件复制到 `cacheDir/imports/<ts>/`，且在 SAF 回调主线程上同步递归，失败静默跳过、无完整性校验。

**实现（`LanPipeNativePlugin.kt`、`mobile.rs`、`lib.rs`、`settings.rs`、`src/actions.ts`、`src/api/tauri.ts`、`src/views/send-staged.ts`、`public/i18n/zh-CN.xml`）**
- 直读零拷贝：具备共享存储访问权时（Android 11+ `MANAGE_EXTERNAL_STORAGE`；Android 9- `READ_EXTERNAL_STORAGE`；Android 10 不直读）`pickFiles`/`pickFolder` 直接返回真实 `/storage/...` 路径（`directFileForUri`/`directPathForDocId`，canonical 校验防越界），不复制缓存、不占额外空间。
- 后台导入：`runImport()` 把扫描/拷贝放到单线程 `importWorker`（`lanpipe-import`），完成后回主线程 resolve/reject，不再阻塞 Activity 回调；取消选择立即返回空列表。
- 目录导入（无直读权限时）：
  1) `collectTree` 只读元数据（documentId/displayName/mime/size/mtime），按「name 小写 → 原名 → docId」稳定排序，深度 >24 直接报错；每层 `uniqueName` 生成确定性安全名（大小写不敏感去重 `name (2).ext`）；`sanitizeName` 改为按 UTF-8 ≤180 字节截断（原按 120 字符截断，中文名可超 255 字节导致创建失败）。
  2) 以清单（`rel\tdocId\tsize\tmtime` 行）SHA-256 前 16 位为导入目录 `filesDir/imports/<key>/<rootName>`；若已有目录通过 `verifyExisting`（逐文件存在+大小）且 `.lanpipe-import` 内容一致则直接复用。
  3) 否则检查可用空间（保留 5%），拷贝到 `imports/<key>.tmp`：`copyTreeEntries` 256KB 缓冲、逐文件字节进度、失败重试 1 次、大小校验；`verifyTree` 逐项核对；写入 `.lanpipe-import` 后 `renameTo` 原子改名为 `<key>`；任何失败删除 `.tmp` 并整体失败，绝不返回半成品。
  4) `pruneImports` 删除旧 `.tmp` 并只保留最近 8 个已完成导入（当前导入始终保留）；`runImport` 开始前 `cleanupStaleImportTemps` 清理上次异常中断留下的 `.tmp`。
- 文件多选（无直读权限时）：按 256KB 流式写入 `cacheDir/imports/<ts>-n/`（避免同毫秒冲突），失败删除半成品并报错；`querySize` 用于进度。
- 进度：Kotlin `PickProgress{active,phase,files,totalFiles,bytes,totalBytes,message}`（`progressRef`）+ `@Command pickProgress`；Rust `mobile::android_pick_progress` 转发（桌面端返回默认）；前端 `startImportProgress()` 每 300ms 轮询，用 Toast 显示 `send.import.scan` / `send.import.copy`（`正在导入大文件夹 X% · n/total 个文件，请稍候…`）/ `send.import.verify`。
- 统计异步：`settings::summarize_paths` 改 `async` + `spawn_blocking`；`stagePaths` 只重新统计新增/重选条目、复用已有 `stagedDetail`，个别条目统计失败时回退整体统计。
- 同名暂存条目逐文件进度：`aggregateProgress` 按后端 `collect_entries` 的命名规则（`name`、`name(2)`…）建立「进度路径首段 → 暂存下标」映射，修复同名条目进度全部汇总到第一行（`done` 超过总字节数）的问题。

**验证（模拟器 `lianyu-api35`：Android 15/API 35、x86_64、软件模拟；APK 为本次重编的 debug 包）**
- 测试目录 `/sdcard/Download/bigtree`：2402 个文件、40 个目录、3,580,655 B；含中文名、空格名、大小写同名 `same.txt`/`Same.txt`、超长中文名。
- 拷贝路径（未授予「所有文件访问」）：`pickFolder: scan done: 2402 file(s), 40 dir(s), 3580655 byte(s)`；模拟器上逐文件经 SAF 拷贝共 10 分 28 秒（约 3.8 文件/秒），期间界面保持响应并显示 Toast `正在导入大文件夹 X% · n/2402 个文件`；结束日志 `verifyTree: 2402 file(s), 3580655 byte(s) ok`、`import: done`；导入目录 `files/imports/0148a8b4341c33e6/bigtree`（清单哈希前 16 位），暂存显示 1 项、2,402 文件、3.41 MiB（`docs/mobile/android-import-progress.png`、`android-import-staged.png`）。
- 重复导入：再次选择同一目录，扫描 0.5s 后直接 `pickFolder: reuse .../0148a8b4341c33e6/bigtree (2402 file(s))`，不重新拷贝；多次导入结果一致。
- 哈希校验：安卓端从导入目录发送到 PC（`lanpipe-cli recv --dest recv-test --udp 15310 --tcp 15311`）：`RECEIVED files=2402 bytes=3580655 elapsed_ms=25250`；接收树与原 `bigtree` 逐文件 SHA-256、相对路径、大小完全一致（2402/2402，0 缺失、0 多余）。
- 直读路径：`appops set com.lanpipe.desktop MANAGE_EXTERNAL_STORAGE allow` 后选择同一目录，日志 `pickFolder: direct path /storage/emulated/0/Download/bigtree`，立即 `import: done`，无拷贝、无等待。
- 同时发送「导入路径」与「真实路径」两项（同名去重）：接收端得到 `bigtree` 与 `bigtree(2)`，`RECEIVED files=4804 bytes=7161310 elapsed_ms=62428`；两棵接收树均与原树完全一致（2402 文件 / 3,580,655 B / 内容一致），验证了直读路径可读与同名条目后端去重。
- 同名条目逐文件进度修复复测（重编 debug APK）：暂存 `bigtree`（2,402 文件 / 3.41 MiB，直读 `Download/bigtree`）与 `bigtree`（60 文件 / 92.1 KiB，直读 `Download/alt/bigtree`）；发送中截图 `docs/mobile/android-same-name-progress.png` 显示两行各自独立进度（首行 390 KiB / 3.41 MiB 带进度条，第二行 0 B / 92.1 KiB）；接收 `INCOMING root=LanPipe-1798564838 files=2462 bytes=3674994`、`RECEIVED files=2462 bytes=3674994 elapsed_ms=56227`；`cmp_tree` 校验 `bigtree` 与原树一致、`bigtree(2)` 与原 `bigtree/dir00`（60 文件）内容集合/相对路径完全一致。
- 构建：`npm run build`、`tools/check-i18n.mjs`（used=225 defined=251 missing none）通过；`cargo check --release --features custom-protocol -p lanpipe`（Windows 目标）通过；Android 重新构建：`artifacts\LanPipe_0.1.3_x86_64-android-debug.apk`（SHA256 `fdae480305717c65560196d392bd22eeb87e24a27074c3138ad57ba45d4a8d9c`）、`artifacts\LanPipe_0.1.3_arm64-android.apk`（8,502,505 B，SHA256 `67111379fa98d21ee4d437277361c0d7e3cde2d10425f455ac41061c81137c86`；release APK 使用 debug keystore 签名，仅供安装测试）。
- 已知限制：未授予「所有文件访问」时只能逐文件经 SAF 读取，超大目录耗时且占用应用私有目录空间（仅保留最近 8 次导入）；建议大目录先在「设置」开启「所有文件访问」以走直读零拷贝。真机建议用新的 `arm64` release APK 复测。

### 16.46 Android 零暂存发送方案（2026-12-30）

**现状**：已实施并完成 x86_64 模拟器验证（直读零暂存 + SAF `content://` 按需 FD 均已发送到 PC 并校验树哈希一致）。§16.45 的 `files/imports`、`cache/imports` 拷贝/校验/复用逻辑已删除（旧目录在应用启动时清理），仅保留其后台扫描、确定性命名（`sanitizeName`/`uniqueName`）与进度上报经验。

**背景**：用户指出「暂存违背 0 暂存、直接传输大文件、高速的初衷」，要求 Android 端免暂存方案（最低 Android 10，核心是 0 暂存、压低存储与内存占用）。§16.45 的导入拷贝路径（未授「所有文件访问」时逐文件 SAF 拷贝到 `files/imports/`，模拟器 2402 文件/3.58 MB 耗时 10 分 28 秒）与分享 Intent 拷缓存（`cacheDir/imports/shared-*`）正是需要被取代的对象。

**方案（已定，按此实施）**：
- **选择侧**：`pickFiles`/`pickFolder` 不再拷贝——SAF 选择结果只保留 `content://` URI + 元数据；目录仅扫描元数据（`collectTree` 已按稳定顺序遍历），每个子文件用 `DocumentsContract.buildDocumentUriUsingTree(treeUri, docId)` 生成 URI；`size<0` 时用 `fstat(fd)` 补全，`mtime` 缺失取 0（清单摘要仍稳定，L1 续传可匹配）。直读路径（已授「所有文件访问」等）仍返回真实路径。分享 Intent 直接取 `EXTRA_STREAM` 的 `content://` URI，不再拷 cache。
- **传输核心**：Rust `crates/lanpipe-net/src/transfer.rs` 增加 `Source::{Path, ContentUri}`、`trait FdOpener`（`open(&uri) -> Result<RawFd, String>`）与 `send_entries_cancellable`；`send_paths_*` 保留给桌面/CLI。`spawn_data_streams` 中 `ContentUri` 经 resolver 取 FD → `std::fs::File::from_raw_fd` → `tokio::fs::File::from_std` 顺序流式读（RAII 关闭）；重试/Resync 重新打开 FD，续传跳过项不开 FD；读循环、DATA 帧、流式 xxh64、进度、取消点、`FileDone` 不变。每文件只需打开一次 FD（无需预哈希遍历）。
- **Android 桥**：Kotlin `SafBridge.openFd(context, uri)`（`ContentResolver.openFileDescriptor(uri,"r")` → `ParcelFileDescriptor.detachFd()`，所有权交 Rust）；Rust `android.rs` 用 `ndk_context::android_context()`（tao 已初始化）+ `jni 0.21`（已在 Cargo.lock）在 `spawn_blocking` 线程 `attach_current_thread` 调静态方法；不使用 `Webview::jni_handle().exec()`（它经 `MainPipe` 派发到 WebView 主线程，逐文件调用会排队阻塞主线程）。JNI/FD 仅在 Android 目标编译，桌面零影响。
- **暂存状态**：桌面/Android 的待发列表统一由 Rust 保管（结构化 selection/路径 + 摘要），JS 只持有摘要（label/文件数/字节数），不把大目录清单放在 JS 内存；`start_send` 从 Rust 状态构建 `SendItem`；减少内存与 IPC 体积。`files/imports`、`cache/imports` 的拷贝/校验/清单复用逻辑删除；应用启动时清理遗留的 `files/imports`、`cache/imports` 目录回收空间。
- **版本策略（最低 Android 10）**：SAF `content://` + 按需 FD 覆盖 Android 10–17，不需要任何存储权限，是所有版本的统一基线；真实路径直读仅作为 11+ 有权限时的加速（`MANAGE_EXTERNAL_STORAGE` 已实现；11–12 媒体文件可用 `READ_EXTERNAL_STORAGE` 直读、13+ `READ_MEDIA_*` 作为后续可选增强）。Android 10 的 `requestLegacyExternalStorage` 官方仅保证 targetSdk≤29，对 targetSdk 37 的表现不可靠，**不依赖**（失败即 SAF FD，不退回拷贝）。Android 17（API 37）存储/SAF/MediaStore 无行为变化。
- **风险与边界**：部分云盘 provider 返回非可 seek 的 pipe（我们顺序读，无影响）；`size=-1`/`mtime` 缺失（fstat/0）；FD 生命周期（所有权交 Rust，错误/取消/重试依赖 RAII 关闭，压测检查 `/proc/<pid>/fd` 无泄漏）；授权失效/文件移动 → 明确报错；小文件大量 open 开销（4 并发下每文件 0.2–1 ms，后续可优化）。
- **性能预估**：读取与直读同量级（无用户态拷贝）；2402 文件打开开销约 0.5–2 s，对比现拷贝 10 分 28 秒；选择阶段仅扫描（2402 文件约 1 s）；零额外磁盘占用。
- **调研依据**：完整调研笔记（含外部实现核对与链接）按 §0 红线保存在仓库外本地工作目录（不进入 git）。
- **实施状态（2026-12-30）**：Kotlin（`LanPipeNativePlugin.kt`/`MainActivity.kt`/`SafBridge.kt`）、Rust（`crates/lanpipe-net/src/transfer.rs` 的 `Source`/`SendItem`/`FdOpener`/`send_items_cancellable_named`、`apps/desktop/src-tauri/src/{staging.rs,android.rs,net.rs,lib.rs,mobile.rs}`）、前端（`src/api/tauri.ts`、`src/state/store.ts`、`src/actions.ts`、`src/main.ts`、`src/views/send-staged.ts`）全部改完；启动时 `cleanupStaleImportTemps` 删除遗留 `files/imports`、`cache/imports`。JNI 细节：附着的原生线程上 `FindClass` 走系统类加载器找不到应用类（实测报 `ClassNotFoundException: com.lanpipe.desktop.SafBridge`），`android.rs` 改为经 `Context.getClassLoader().loadClass("com.lanpipe.desktop.SafBridge")` 取得 `JClass` 后 `call_static_method("openFd", ...)`。
- **验证（x86_64 模拟器，Android 15/API 35，debug APK）**：
  - 直读零暂存（已授「所有文件访问」）：`Download/alt` → `pickFolder: direct path` + `import: done`，`run-as` 确认无 `files/imports`；发送到 PC `RECEIVED files=60 bytes=94339 elapsed_ms=2306`，接收目录 `alt/bigtree` 的 SHA-256 清单与设备原树一致（`75b6629e…`）。
  - 直读多选：`alt`（60 文件）+ `bigtree`（2402 文件）= 2462 文件 3,674,994 B → `RECEIVED files=2462 bytes=3674994 elapsed_ms=86572`；两树清单 SHA-256 与设备原树一致（`fe84380b…`、`75b6629e…`）；`bigtree` 选择后暂存耗时数秒（只扫描元数据）。
  - SAF 非直读（撤销 MANAGE）：`Download/alt/bigtree` → `scan done: 60 file(s), 0 dir(s), 94339 byte(s)` + `import: done (1 item(s))`（无复制）；首次发送因上述 JNI 问题报 `打开 bigtree/file 含空格 0.txt 失败: …ClassNotFoundException`（`android.rs` 已改为经 `Context` 类加载器加载 `SafBridge` 并重建 APK 复测）；复测 `RECEIVED files=60 bytes=94339 elapsed_ms=9862`，接收树 `recv-saf/bigtree` 清单 SHA-256 与设备原树一致（`75b6629e…`）。SAF 逐文件 `content://` 打开比直读慢（模拟器 60 文件约 10 s vs 直读 2.3 s），符合预期。
  - 模拟器注意：低内存/软件渲染下 `WryActivity.getAppClass`（Tauri/Wry 生成代码在主线程 `Class.forName`）启动类加载超过 5 s 会触发系统 ANR 弹窗，非本次改动逻辑；释放内存或重启应用后正常。更改 `MANAGE_EXTERNAL_STORAGE` 会被系统杀进程（Android 行为），需重启应用。
- **构建产物（2026-12-30 重编，均含上述 JNI 修复）**：`artifacts\LanPipe_0.1.3_arm64-android.apk`（8,596,713 B，SHA256 `1a9687d90adbf3d2973be5f93875cfea2bb48ec00345cf072eb99ba8cf91f31e`，仅 `lib/arm64-v8a`）、`artifacts\LanPipe_0.1.3_arm64-android-debug.apk`（182,129,137 B，SHA256 `646b8b0c4cf7a1c7b2736a32641e68cb77491d4e60464752782fdae18ddfe40c`）、`artifacts\LanPipe_0.1.3_x86_64-android-debug.apk`（185,729,518 B，SHA256 `906d894660d7cfbc03bd749984a296c218747360fee7ad49d234b205cc3b6410`）；release APK 仍用 debug keystore 签名（仅供安装测试）。本轮改动仅 Android 目标与前端构建产物，Windows/Linux 二进制无需重编。
