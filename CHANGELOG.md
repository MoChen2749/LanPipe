# 更新日志

本项目遵循语义化版本（`MAJOR.MINOR.PATCH`）。格式参考 Keep a Changelog。

## [未发布]

### 修复

- 修复 Linux 上「禁用硬件加速」开关关闭（默认）时界面仍然卡顿的问题：此前会在 NVIDIA/Tegra 或 Denial 合成器环境下自动强制软件合成，且默认关闭 DMABUF 渲染，导致默认模式在 ARM 设备上掉帧明显。现在默认保留 WebKitGTK 的 GL 加速合成并**默认开启 DMABUF 渲染**（`LANPIPE_LINUX_DMABUF=0` 或 `LANPIPE_LINUX_DMABUF_OFF=1` 可关闭）；仅 NVIDIA/Tegra 驱动仍自动回退软件合成（`LANPIPE_LINUX_GL=1` 可强制 GL），仅在开启「禁用硬件加速」（或 `LANPIPE_DISABLE_HW_ACCEL=1`、`LANPIPE_LINUX_SOFTWARE=1`）时才关闭加速合成。启动时清除外部注入的 `WEBKIT_DISABLE_*=0/false/off` 与残留的禁用变量，避免桌面快捷方式环境变量强制软件渲染。详见 `AGENT.md` §16.44。
- 修复 Linux 桌面（Wayland 合成器，ARM64 的 Denial 等）下窗口不显示、命令行无回显的问题：Linux 不再启用 Windows Mica/Acrylic 专用的透明窗口；托盘初始化推迟到首屏加载之后（`LANPIPE_NO_TRAY=1` 可跳过）；启动日志与 panic 同时回显到 stderr，并把渲染相关环境写入日志便于排查。详见 `AGENT.md` §16.41。
- 优化 Linux 桌面动效：页面入场动画（整页 fade/rise/scale）在 Linux 上关闭（`<html data-motion="lite">`），页面切换直接呈现；hover、进度条、导航指示条等小过渡保留，缓解 WebKitGTK 在 ARM/低端 GPU 上整页重绘导致的掉帧。详见 `AGENT.md` §16.44。
- Linux/macOS 默认设备名改为读取系统主机名（兜底当前用户名），不再是占位名 `LanPipe-Device`：旧配置中的占位名会在首次启动时自动迁移并写回；CLI 自测发送（`--send`）也携带主机名，接收端「来自设备」不再显示「未知设备」。详见 `AGENT.md` §16.42。
- 修复同时启动 WSL Linux 构建（如 `build.bat linux` 与 `build.bat linux-arm64`）时共用同一个临时构建脚本与源码目录、导致脚本被覆盖或源码被重写而构建失败/重编的问题：不同架构改用独立的 WSL 源码目录（`/root/lanpipe-src-<arch>`）与构建脚本（`target/cache/tmp/wsl-build-<arch>.sh`）。
- 修复安卓端选择大文件夹时加载过慢/无响应被系统杀掉、文件不完整、多次导入结果不一致（哈希对不上）的问题：目录树扫描移到后台线程执行，只读元数据并按稳定顺序排序、生成确定性的安全文件名；不再把所有文件复制到应用目录（见下方「安卓端零暂存发送」）；大文件夹选择期间界面保持可响应并显示进度 Toast。详见 `AGENT.md` §16.45。
- 修复原生线程 JNI `FindClass` 找不到应用类导致 `content://` 发送失败（`ClassNotFoundException: com.lanpipe.desktop.SafBridge`）的问题：改为经 `Context.getClassLoader().loadClass(...)` 取得类后调用 `SafBridge.openFd`。详见 `AGENT.md` §16.46。
- 修复安卓端导入文件名/目录名含中文且过长时可能创建失败的问题：安全名改为按 UTF-8 字节截断（≤180 字节）；导入文件名冲突按确定性规则改为 `name (2).ext`。
- 修复同名待发条目（如 `bigtree` 与 `bigtree(2)`）的逐文件进度被汇总到同一行、首行 `done` 超过总字节数而第二行为 0 的问题：改为按后端去重命名规则映射到各自条目。
- 修复 `summarize_paths` 在大目录上阻塞主线程的问题：改为异步 + 阻塞线程池；前端暂存只重新统计新增/重选条目，不再重复遍历已有大目录。

### 新增

- 安卓端零暂存发送：选择文件/文件夹或经分享进入的内容不再先复制到应用目录，选择结果只保存 `content://` 引用与元数据（已授「所有文件访问」等直读权限时直接使用 `/storage/...` 真实路径）；发送时 Rust 后端逐文件经 JNI 按需打开只读 FD、边读边发（`ContentResolver.openFileDescriptor` → `detachFd`，Rust 侧 RAII 关闭），重试/续传重新打开；待发列表与统计由后端保管，前端只持有摘要；应用启动时自动清理旧版本遗留的 `files/imports`、`cache/imports` 目录。Android 10–17 统一以 SAF `content://` 为基线，无需存储权限。详见 `AGENT.md` §16.46。
- 安卓端选择文件/文件夹优先使用共享存储真实路径（零拷贝）：在 Android 11+ 已授予「所有文件访问」权限（或 Android 9 及以下有读取权限）时，`pick_files`/`pick_folder` 直接返回 `/storage/...` 真实路径，不复制缓存、不占额外空间；未授权时后台拷贝并校验。新增 `android_pick_progress` 命令与 Android 导入进度 Toast（扫描/导入/校验）。
- 设置 →「外观与语言」新增「禁用硬件加速」开关（默认关闭，即默认开启硬件加速）：桌面端保存后重启应用生效——Windows 改用不透明窗口与纯色背景，WebView2 追加 `--disable-gpu` 并跳过 DWM 材质；Linux 在 GTK/WebKit 初始化前设置 `WEBKIT_DISABLE_COMPOSITING_MODE=1` 关闭加速合成（仅禁用时；默认保留 GL 合成）；Android 立即切换 WebView 软件图层（`LAYER_TYPE_SOFTWARE`）。诊断页新增「硬件加速」状态行；另支持 `LANPIPE_DISABLE_HW_ACCEL=1` 临时强制禁用。详见 `AGENT.md` §16.43。

## [0.1.3] - 2026-12-18

> 本次为 v0.1.3 重发布：在原有 Windows x64 资产基础上，补充 Windows ARM64、Linux aarch64 与 Android x86_64 构建产物；同时统一构建缓存目录、改进清理与发布流程。原有 0.1.3 的变更与修复一并保留在下文。

### 变更

- 日志分级：debug 构建保留逐包/逐轮/逐文件/逐目标等详细日志，release 构建只写关键日志（启动与版本、会话建立、错误含 errno、本机地址/接口摘要、peer 上下线、收发失败原因）；网络层与应用层新增内部 `debug_log!` 宏（release 空展开），前端 `console.*` 仅在开发构建输出，Android release 关键日志继续通过 `Log.i` 输出。
- 构建缓存统一到项目 `target/` 目录：各平台编译缓存为 `target/Windows_x86_64_target/`、`target/Windows_arm64_target/`、`target/Linux_x86_64_target/`、`target/Linux_arm64_target/`、`target/Android_arm64_target/`、`target/Android_x86_64_target/`；Cargo/Gradle/Android 共享缓存与临时文件为 `target/cache/`（`cargo-home`、`gradle-home`、`android-home`、`tmp`）。构建脚本、清理脚本与文档同步更新，最终产物仍统一输出到 `artifacts/`。
- `build.bat clean` / `tools\package.ps1 clean`：默认清理构建产物、旧缓存残留与 Android 增量产物（Gradle 中间产物、`jniLibs` 等）并清空 `artifacts\`，同时保留各平台编译缓存与 `target\cache\`；新增 `-All` 才会删除整个 `target\`。`tools\clean.ps1` 保持轻量清理（默认不动 `target\`，`-All` 才全清）。
- `apksigner` 统一关闭 v4 签名（不产出 `.idsig`）；Android 构建与签名后校验 APK 内 ABI 目录与文件名一致。
- Release 流程：各构建作业统一使用由 `tools/release-notes.mjs` 从本文件生成的 Release 说明（`release.yml` 新增收尾作业，清理 `.idsig`、校验关键资产并统一回写说明）。

### 修复

- 修复发送进度更新导致界面闪烁、悬停态丢失：发送/接收视图改为构建一次后就地更新，不再每 200ms 重建 DOM。
- 修复「停止发送」按钮点击无效（节点在 mousedown 与 click 之间被重建，click 未派发）。
- 修复接收页横幅与停止按钮在不应显示时仍可见（`[hidden]` 被组件 `display` 覆盖，新增全局 `[hidden] { display: none !important; }`）。
- 发送开始时用暂存统计预填文件数与总字节，避免进度事件到达前显示 0/0。
- Android 设备名改为读取系统手机名称（`Settings.Global.DEVICE_NAME` → 蓝牙名 → 机型），仅在显示名为空或仍为默认值时覆盖。
- 接收文件直接写入设定的保存目录，不再额外生成 `LanPipe-<时间戳>` 会话目录；「保存到下载/文件夹」只导出本次接收的文件。
- 传输时界面反复闪烁：入场动画在每次进度重绘时重复播放；改为入场只播一次，并合并按帧通知、保留滚动位置。
- 接收进度条改为按字节估算（字节总数未知时才退回文件数）；发送/接收速度改为「瞬时 EMA + 会话平均」兜底，剩余时间按字节与速度计算并格式化（修复早期 0 B/s 与「剩余 1/1 08:00」）。
- Android 设备名按「系统设置 → 各厂商市场名属性（小米/OPPO/OnePlus/realme/vivo/华为）→ 机型」多来源读取，诊断页新增「设备名」「设备名来源」；修复 ColorOS/HyperOS 上仍显示默认名的问题。
- 窄屏下停止按钮只保留图标，避免挤压卡片标题。
- 接收端在对端异常断开（停止发送/进程退出/网络中断）后正确结束会话：按活跃连接计数并在 1.5s 宽限期后判定，发 `cancelled` 并结束会话，接收页显示「已停止」与可续传提示，不再卡在「正在接收」。
- 接收页「来自设备」显示真实发送方名称：`Offer` 新增 `sender_name`，桌面端取本机显示名、CLI 取主机名。
- 修复窗口被遮挡/最小化时界面停止刷新（`requestAnimationFrame` 暂停）：通知增加 48ms 定时器兜底。
- 构建：MSI 不再安装 `lanpipe_lib.dll`（打包前删除 cdylib 产物，安装目录只保留 exe）。
- 修复每次构建都重编主程序的问题：`build.rs` 的 `rerun-if-changed` 路径指向不存在的 `apps/dist`，且每次重写 `built_at.txt` 并被 `include_str!` 引用，导致即使无改动也会重编 release 版（LTO 约 4 分钟）；改为监听 `dist`、`src`、`crates` 与配置文件后，未改动构建 Windows 约 3 秒、Linux WSL 约 28 秒。
- 修复本地 Android 构建找不到 APK 的问题：`Test-ApkAbi` 直接用 Rust 目标名拼 `lib/aarch64/`，实际 APK 内为 `lib/arm64-v8a/`；现按 ABI 目录映射校验，并确认 `android-debug` 一键构建可产出签名 APK（清理 Gradle 产物后约 50 秒）。
- 修复 Android 增量构建仍打包旧 `liblanpipe_lib.so` / 旧资源的问题：每次 Android 构建前自动清理 Gradle 中间产物、APK 输出与 `jniLibs`（保留 `target\Android_*_target\` 与 `target\cache\` 编译缓存）。
- 发布流水线加固：`windows-arm64` 作业（`windows-11-arm` runner）自动探测 Clang（搜索 PATH、LLVM 安装目录、Visual Studio 各版本与 hostedtoolcache，缺失时用 Chocolatey 安装 LLVM）以及 MSVC ARM64 与 Windows SDK 路径并注入编译环境；`android` 作业保留并上传构建日志，便于失败时排障；收尾作业在部分平台构建失败时仍会执行，统一回写 Release 说明并列出缺失资产。

### 新增

- 停止发送/接收：发送页与接收页卡片头新增「停止发送」「停止接收」（破坏性样式），停止后保留 `.lp-part` 与 journal、可断点续传；接收卡片显示「已停止」并提示对方重发可续传。
- 逐文件进度：发送页待发送区每个条目行底显示 2px 进度条（Android 3px），实时反映该文件已传字节/总字节；新增 `fileProgress` 事件（同文件 ≥120ms 节流）。
- Android 客户端：复用 Rust 传输核心与前端，Fluent 2 观感 + 底部 5 项导航；系统文件选择器（SAF）多选文件/目录后拷贝到缓存再发送；前台服务、通知权限、多播锁、edge-to-edge 与系统返回键适配。
- 打包产物统一目录：`tools/package.ps1` 支持 `-Bundles msi,exe,linux,android,portable,all`，所有最终文件复制到仓库根目录 `artifacts/` 并按固定命名；新增 `-Clean`；`release.yml` 同步使用 `artifacts/`。
- 设备发现刷新按钮：点击后立即广播并进入「搜索中…」旋转态（2.6 s 超时），新增 `announce_now` 命令与 `refreshPeersNow()`。
- Android 17 本地网络权限：Manifest 声明并运行时申请 `ACCESS_LOCAL_NETWORK`（Local Network Protection），诊断页新增「本地网络权限」行；公告/回执发送失败前 3 次打印 errno 便于排障。
- Android 发现修正：多播出口与公告目标固定到 Wi-Fi 网卡，优先 `wlan*` 并跳过蜂窝/VPN 接口；公告同时发多播、子网广播与受限广播。
- 网络层日志回调 `lanpipe_net::set_logger`，Android 日志写入应用外部私有目录，便于真机排障。
- 兼容旧版 WebView：构建目标降到 Chrome 83，新增 `src/compat.ts` 兜底 `Element.replaceChildren` 与 `String.prototype.replaceAll`，启动失败时显示 `#boot-error` 面板（内核版本/UA/错误）；诊断页概览新增 WebView 版本行。
- 系统分享接入：文件管理器「分享」列表可见 LanPipe，`ACTION_SEND`/`ACTION_SEND_MULTIPLE` 的文件先拷到应用缓存，再自动加入待发送区并切到发送页。
- 多架构构建：`tools/package.ps1` 与 `build.bat` 新增 `windows-arm64`、`linux-arm64`、`android-x86-debug`、`android-x86-release` 命令；`tools/build-linux.sh`/`tools/build-linux.ps1` 支持 `ARCH=arm64`（`aarch64-unknown-linux-gnu` 交叉桌面端 + `aarch64-unknown-linux-musl` 静态 CLI）；产物统一输出到 `artifacts/`：`LanPipe_<ver>_arm64-windows.exe`、`LanPipe_<ver>_aarch64-linux`、`lanpipe-cli_<ver>_aarch64-linux`、`LanPipe_<ver>_x86_64-android[-debug].apk`。
- `tools/package.ps1` 的 `windows-arm64` 会自动探测 MSVC ARM64 工具链、Windows SDK 与 Clang（LLVM 或 Android NDK 自带的 clang 均可），并设置 ring 所需的编译环境。
- `release.yml`：Linux 作业改为 x64/arm64 矩阵；Android 作业同时构建并签名 arm64 与 x86_64 APK；新增 `windows-arm64` 作业（`windows-11-arm` runner，可选/非阻塞）。
- 文档：README / INSTALL 补齐 ARM64（Windows / Linux）与 Android x86_64 产物、Linux 桌面运行时依赖（WebKitGTK 4.1 / GTK3）与交叉构建说明；新增 `tools/release-notes.mjs` 由本文件生成 Release 正文。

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


- 25 GB / 43,594 文件全量传输验证通过（22.3 分钟，逐文件清单一致）。
- 控制帧上限提升到 64 MiB，修复大清单序列化爆栈。
- 接收端目录延迟创建，修复 6,699 目录阻塞 Accept；DATA 写超时 900 s。
- 单连接错误隔离，避免单流异常拖垮整个会话。
- Android：接收页新增「保存到下载」「保存到文件夹…」导出（Android 11+ 走 MediaStore、Android 9- 直写公共目录、SAF 自选目录）；Android 12 及以下申请读取存储权限，文件选择更可靠。
