# 更新日志

本项目遵循语义化版本（`MAJOR.MINOR.PATCH`）。格式参考 Keep a Changelog。

## [未发布]

### 变更

- 日志分级：debug 构建保留逐包/逐轮/逐文件/逐目标等详细日志，release 构建只写关键日志（启动与版本、会话建立、错误含 errno、本机地址/接口摘要、peer 上下线、收发失败原因）；网络层与应用层新增内部 `debug_log!` 宏（release 空展开），前端 `console.*` 仅在开发构建输出，Android release 关键日志继续通过 `Log.i` 输出。

### 修复

- 接收文件直接写入设定的保存目录，不再额外生成 `LanPipe-<时间戳>` 会话目录；「保存到下载/文件夹」只导出本次接收的文件。

- 传输时界面反复闪烁：入场动画在每次进度重绘时重复播放；改为入场只播一次，并合并按帧通知、保留滚动位置。

### 新增

- 停止发送/接收：发送页与接收页卡片头新增「停止发送」「停止接收」（破坏性样式），停止后保留 `.lp-part` 与 journal、可断点续传；接收卡片显示「已停止」并提示对方重发可续传。
- 逐文件进度：发送页待发送区每个条目行底显示 2px 进度条（Android 3px），实时反映该文件已传字节/总字节；新增 `fileProgress` 事件（同文件 ≥120ms 节流）。
- Android 客户端：复用 Rust 传输核心与前端，Fluent 2 观感 + 底部 5 项导航；系统文件选择器（SAF）多选文件/目录后拷贝到缓存再发送；前台服务、通知权限、多播锁、edge-to-edge 与系统返回键适配。
- 打包产物统一目录：`tools/package.ps1` 支持 `-Bundles msi,exe,linux,android,portable,all`，所有最终文件复制到仓库根目录 `artifacts/` 并按 `<应用>_<版本>_<平台>.<扩展名>` 固定命名；新增 `-Clean`；`release.yml` 同步使用 `artifacts/`。
- 设备发现刷新按钮：点击后立即广播并进入「搜索中…」旋转态（2.6 s 超时），新增 `announce_now` 命令与 `refreshPeersNow()`。
- Android 17 本地网络权限：Manifest 声明并运行时申请 `ACCESS_LOCAL_NETWORK`（Local Network Protection），诊断页新增「本地网络权限」行；公告/回执发送失败前 3 次打印 errno 便于排障。
- Android 发现修正：多播出口与公告目标固定到 Wi-Fi 网卡，优先 `wlan*` 并跳过蜂窝/VPN 接口；公告同时发多播、子网广播与受限广播。
- 网络层日志回调 `lanpipe_net::set_logger`，Android 日志写入 `cache/LanPipe/lanpipe.log`（含发现接口/公告目标/本机地址），便于真机排障。
- 兼容旧版 WebView：构建目标降到 Chrome 83，新增 `src/compat.ts` 兜底 `Element.replaceChildren` 与 `String.prototype.replaceAll`，启动失败时显示 `#boot-error` 面板（内核版本/UA/错误）；诊断页概览新增 WebView 版本行。
- 系统分享接入：文件管理器「分享」列表可见 LanPipe，`ACTION_SEND`/`ACTION_SEND_MULTIPLE` 的文件先拷到应用缓存，再自动加入待发送区并切到发送页。

### 修复

- 接收文件直接写入设定的保存目录，不再额外生成 `LanPipe-<时间戳>` 会话目录；「保存到下载/文件夹」只导出本次接收的文件。

- Android：Android 9 及以下选公共下载目录时会申请 `WRITE_EXTERNAL_STORAGE` 权限，授权后可直接写入；存储能力按版本上报（≤28 旧版权限 / 30+ 所有文件访问 / 29 暂只支持应用目录），诊断页「存储权限」行同步展示。
- Android：Android 10 及以下无法写公共下载目录时不再静默失败——选择公共目录会提示改用应用专属目录；「所有文件访问」能力按系统版本上报（API 30+ 才支持），诊断页新增「存储权限」行；文件选择/目录选择失败时直接提示具体错误而不是无反应。

- Android 上 `net::start` 卡死（UDP socket 交给 tokio 注册时挂起）：改用 tokio 建 socket 后用 `SockRef` 设置广播/复用选项，并跳过逐网卡重复多播加入。
- 短 ID 扫描后整页重绘导致输入被清空、页面跳顶：改为就地更新提示并保留输入；只有 1 台设备且已选文件时直接发送。
- Android 设置页保存按钮外的背景遮罩带、主页 IP 直连卡宽度不齐、卡片阴影生硬。
- Android 发现日志在 release 包不可读：日志改写到应用外部私有目录 `Android/data/<包名>/files/lanpipe.log`，`run-as` 不可用时也能取。
- 无法判断「搜不到」原因：诊断页新增「局域网发现」卡片（收包/已解析计数、公告轮次、在线设备、本机地址、Wi-Fi 网卡），并把发现数据纳入复制诊断信息。
- 真机开着 VPN/代理时局域网不可用：Android 启动时把进程网络绑定到 Wi-Fi（排除 VPN 传输）；发现服务对收到的公告单播回执，并在诊断页新增「发送失败」计数。
- Android 接收目录：设置页「选择…」改为底部面板（应用专属目录 / 公共下载目录 Download/LanPipe），后者需「所有文件访问」权限并会跳系统授权页；修复 check_download_dir 参数名不匹配导致的 missing required key path，以及保存设置重启网络时偶发的 UDP 绑定失败（短重试）。
- 真机发现仍失败（诊断显示「Wi-Fi 网卡」为 VPN 地址）：发现服务的接口选择与公告目标改为每轮动态刷新；`android_preferred_ipv4()` 排除 `vgate/vpn/wg/tap` 等虚拟网卡与 `/31`、`/32` 点对点地址；Android 注册 Wi-Fi `NetworkCallback`，Wi-Fi 上线或切换时重新绑定进程网络。
- Android 10 / WebView 83 打开后整页白屏：产物使用了 WebView 83 不支持的 `replaceChildren`/`replaceAll` 等新 API（且构建目标为 Chrome 105），已降级构建目标并加运行期兜底，同时内联启动失败面板便于旧机自查。

## [0.1.2] - 2026-11-27

### 变更

- 发行形态调整为单文件二进制优先：Release 只发布 Windows MSI、Windows 独立 exe、Linux 桌面二进制、Linux 静态 CLI 四类资产；不再构建或发布便携 zip、deb、AppImage。
- Linux 构建脚本新增 `CLI_TARGET`，可在 Linux / CI 内直接产出 musl 静态 CLI；`release.yml` 的 Linux 作业改为构建桌面二进制与静态 CLI 并追加到同一 Release。
- 文档同步新的发行形态与构建命令（README、`docs/INSTALL.md`、`AGENT.md`）。

## [0.1.1] - 2026-11-26

### 新增

- 项目正式化：`master` / `dev` 分支模型、贡献指南、分工与交接文档。
- CI 与 Release 工作流：提交检查 clippy/test/i18n；打 tag 自动校验版本与签名 Secret，构建 MSI、便携版，签名并生成 `latest.json`，创建 GitHub Release。
- 自动更新端点改为仓库 Release 的 `latest.json` 永久地址，自动更新链路打通，v0.1.0 发布后「检查更新」实测通过。
- 打包集成：`build.bat package` / `tools/package.ps1` 一条命令产出安装包。
- 协议文档 `docs/PROTOCOL-LP1.md`、多端部署文档 `docs/INSTALL.md`。
- Linux 支持：`tools/build-linux.sh`（deps/cli/desktop/bundle）、`tools/build-linux.ps1`（Windows 端交叉编译静态 CLI，或用 WSL 构建桌面端与 deb）；桌面端代码完成平台隔离，可在 Linux 编译运行；deb 依赖补 `fonts-noto-cjk`。
- CI / Release 增加 Linux 作业：校验依赖、构建静态 CLI 与桌面端、测试，发布时构建 deb 并追加到同一 Release。

### 修复

- 接收文件直接写入设定的保存目录，不再额外生成 `LanPipe-<时间戳>` 会话目录；「保存到下载/文件夹」只导出本次接收的文件。

- 修复接收端 `Offer.root_name` 未校验导致的路径穿越风险（仅接受单层目录名，且拒绝反斜杠与冒号）。
- 修复续传时残留 `.lp-part` 不会被清理的问题（删除目标文件后重发可正确重建）。
- 修复大量小文件传输时的校验竞态：接收端在数据连接尚未处理完就发 `Verify`，导致发送端误重传、与在途帧并发写同一文件（表现为 `rename 拒绝访问`、残留 `.lp-part`、连接被重置）。现在接收端等所有文件落地后再出校验清单，并新增 6,000 文件回归测试。

### 变更

- journal 增加 30 天保留期，接收会话开始时后台清理过期记录。

## [0.1.0] - 2026-11-22

### 新增

- 局域网发现（UDP 多播 + 子网广播）与 IP 直连（短 ID 尾号扫描全部子网）。
- 多流 TCP 传输（1–8 条，默认 4），零暂存直写：`.lp-part` → flush → rename。
- xxh64 逐文件校验、Verify/Resync 纠错重传。
- 断点续传 L1：journal 记录已完成文件，重发同一清单自动跳过。
- Tauri v2 + WinUI 3 / Fluent 2 前端（发送/接收/历史/诊断/设置五页，中英留位）。
- Mica/Acrylic 材质、级联入场动效、无边框自绘标题栏、深浅色与窄窗布局。
- 系统集成：防火墙一键放行、托盘常驻、开机自启、单实例。
- 诊断页：网卡/端口/防火墙/材质/续传状态与一键复制。
- MSI 中文安装包、便携版 zip、自动更新骨架（`tauri-plugin-updater`）。

### 修复

- 接收文件直接写入设定的保存目录，不再额外生成 `LanPipe-<时间戳>` 会话目录；「保存到下载/文件夹」只导出本次接收的文件。

- 25 GB / 43,594 文件全量传输验证通过（22.3 分钟，逐文件清单一致）。
- 控制帧上限提升到 64 MiB，修复大清单序列化爆栈。
- 接收端目录延迟创建，修复 6,699 目录阻塞 Accept；DATA 写超时 900 s。
- 单连接错误隔离，避免单流异常拖垮整个会话。
- Android：接收页新增「保存到下载」「保存到文件夹…」导出（Android 11+ 走 MediaStore、Android 9- 直写公共目录、SAF 自选目录）；Android 12 及以下申请读取存储权限，文件选择更可靠。
