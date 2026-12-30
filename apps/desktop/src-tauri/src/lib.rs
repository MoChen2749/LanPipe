//! LanPipe 应用核心：桌面 bin 与 Android/iOS 原生库共用的 Tauri 装配入口。
//!
//! 平台隔离约定：
//! - 桌面端（Windows/Linux/macOS）：窗口、托盘、Mica/Acrylic、无边框自绘标题栏、
//!   单实例、自更新、CLI 自测入口全部保留，用 `cfg(desktop)` 门控；
//! - 移动端（Android/iOS）：由 [`run`] 上的 `tauri::mobile_entry_point` 生成原生入口
//!   `start_app`，建窗/初始化走 [`mobile`] 模块，不调用 `transparent`/`decorations`。
//!
//! 所有 `#[tauri::command]` 在两个平台都注册（`generate_handler!` 不支持按条目 cfg），
//! 平台差异在函数体内用 cfg 分支兜底，保证前端调任意命令都不会返回「命令不存在」。

/// 详细诊断日志：debug 构建写入应用日志文件，release 构建整条语句展开为空、不求值参数。
///
/// 只用于逐文件进度、页面加载、托盘/材质成功这类细节。release 需要保留的关键日志
/// （启动/版本、设置与网络建立、错误与回退原因、peer 上下线）直接调用 [`log`]。
#[cfg(debug_assertions)]
macro_rules! debug_log {
    ($($arg:tt)*) => {
        $crate::log(&format!($($arg)*))
    };
}

/// release 构建下 [`debug_log!`] 不产生任何输出，也不求值 format 参数。
#[cfg(not(debug_assertions))]
macro_rules! debug_log {
    ($($arg:tt)*) => {{}};
}

#[cfg(windows)]
mod firewall;
#[cfg(not(windows))]
mod firewall {
    //! 非 Windows 平台没有 netsh 防火墙规则，前端据此显示「无需放行」。

    pub fn status() -> bool {
        true
    }

    pub fn is_elevated() -> bool {
        true
    }

    pub fn allow(_program: &std::path::Path, _udp: u16, _tcp: u16) -> Result<bool, String> {
        Ok(true)
    }
}

mod android;
mod mobile;
pub mod net;
pub mod settings;
mod staging;

use std::io::Write;

use lanpipe_net::{send_paths_cancellable_named, CancelHandle, TransferEvent};

static LOG_FILE: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// 编译时间（Unix 秒），用于排查用户运行的是哪一版。
const BUILT_AT_SECS: &str = include_str!(concat!(env!("OUT_DIR"), "/built_at.txt"));

fn log_path() -> std::path::PathBuf {
    // Android：写到应用外部私有目录，用户用文件管理器/数据线就能取到日志（release 包不可 run-as）
    #[cfg(target_os = "android")]
    {
        let dir = std::path::PathBuf::from("/storage/emulated/0/Android/data/com.lanpipe.desktop/files");
        if std::fs::create_dir_all(&dir).is_ok() {
            return dir.join("lanpipe.log");
        }
    }
    let name = LOG_FILE
        .get()
        .map(String::as_str)
        .unwrap_or("lanpipe.log");
    std::env::temp_dir().join("LanPipe").join(name)
}

pub(crate) fn log(msg: &str) {
    let path = log_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = writeln!(file, "{msg}");
    }
    // Linux 桌面端常从终端或脚本启动：同时回显到 stderr，避免「命令行无回显」，
    // 也方便窗口未显示时直接看到启动阶段日志与 panic 原因。
    #[cfg(target_os = "linux")]
    {
        eprintln!("[lanpipe] {msg}");
    }
}

/// 读取布尔环境变量（`1 / true / yes / on` 视为开启）。
pub(crate) fn env_flag(name: &str) -> bool {
    matches!(
        std::env::var(name).as_deref().map(str::trim),
        Ok("1" | "true" | "TRUE" | "True" | "yes" | "YES" | "Yes" | "on" | "ON" | "On")
    )
}

/// 环境变量显式为关闭（`0 / false / no / off`）。
#[cfg(target_os = "linux")]
fn env_off(name: &str) -> bool {
    matches!(
        std::env::var(name).as_deref().map(str::trim),
        Ok("0" | "false" | "FALSE" | "False" | "no" | "NO" | "No" | "off" | "OFF" | "Off")
    )
}

/// 是否 NVIDIA/Tegra 显卡（这些设备的 WebKitGTK GL 合成容易在建窗后卡死或崩溃）。
#[cfg(target_os = "linux")]
fn nvidia_or_tegra() -> bool {
    [
        "/sys/module/nvidia",
        "/sys/module/nvgpu",
        "/proc/driver/nvidia/version",
        "/sys/module/tegra_drm",
    ]
    .iter()
    .any(|path| std::path::Path::new(path).exists())
}

/// Linux 启动前设置 WebKitGTK 渲染相关环境变量（必须在 GTK/WebKit 初始化之前调用）。
///
/// 默认（硬件加速开启）：
/// - 保留 WebKitGTK 的 GL 加速合成与 DMABUF 渲染（实测 ARM 平板 + Adreno 上比软件合成 /
///   关闭 DMABUF 快约一倍，交互期 CPU 少约 40%）；
/// - 仅在 NVIDIA/Tegra 上自动回退软件合成（`LANPIPE_LINUX_GL=1` 可强制保留加速合成）。
///
/// 设置项「禁用硬件加速」（或 `LANPIPE_DISABLE_HW_ACCEL=1`、`LANPIPE_LINUX_SOFTWARE=1`）开启时：
/// 关闭加速合成（`WEBKIT_DISABLE_COMPOSITING_MODE=1`）并强制关闭 DMABUF，走软件绘制。
///
/// 覆盖开关：`LANPIPE_LINUX_DMABUF_OFF=1`（或 `LANPIPE_LINUX_DMABUF=0`）关闭 DMABUF；
/// `LANPIPE_LINUX_GL=1` 强制保留加速合成；`LANPIPE_LINUX_SOFTWARE=1` 强制软件合成；
/// `LANPIPE_GDK_BACKEND=x11` 强制走 XWayland。
/// 外部注入的 `WEBKIT_DISABLE_*=0/false/off` 会被清掉，避免旧的排查脚本留下「值为 0 却仍被
/// WebKit 当成开启」的残留。
#[cfg(target_os = "linux")]
fn prepare_linux_environment(disable_hw_accel: bool) {
    if let Ok(backend) = std::env::var("LANPIPE_GDK_BACKEND") {
        let backend = backend.trim();
        if !backend.is_empty() {
            std::env::set_var("GDK_BACKEND", backend);
        }
    }
    for key in [
        "WEBKIT_DISABLE_DMABUF_RENDERER",
        "WEBKIT_DISABLE_COMPOSITING_MODE",
    ] {
        if env_off(key) {
            std::env::remove_var(key);
        }
    }
    let software = if env_flag("LANPIPE_LINUX_GL") {
        false
    } else {
        env_flag("LANPIPE_LINUX_SOFTWARE") || disable_hw_accel || nvidia_or_tegra()
    };
    let dmabuf_off =
        software || env_flag("LANPIPE_LINUX_DMABUF_OFF") || env_off("LANPIPE_LINUX_DMABUF");
    if dmabuf_off {
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    } else if std::env::var("WEBKIT_DISABLE_DMABUF_RENDERER").is_ok() {
        // 清理外部遗留的 WEBKIT_DISABLE_DMABUF_RENDERER=1（旧的排查脚本）
        std::env::remove_var("WEBKIT_DISABLE_DMABUF_RENDERER");
    }
    if software {
        std::env::set_var("WEBKIT_DISABLE_COMPOSITING_MODE", "1");
    } else if std::env::var("WEBKIT_DISABLE_COMPOSITING_MODE").is_ok() {
        std::env::remove_var("WEBKIT_DISABLE_COMPOSITING_MODE");
    }
}

/// 当前进程实际是否走软件渲染：设置/环境变量禁用了硬件加速，或 Linux 上已关闭 WebKit 合成
/// （NVIDIA/Tegra 自动回退、`LANPIPE_LINUX_SOFTWARE=1` 等）。用于日志与诊断页状态行。
fn software_rendering_active(disable_hw_accel: bool) -> bool {
    #[cfg(target_os = "linux")]
    {
        disable_hw_accel || std::env::var("WEBKIT_DISABLE_COMPOSITING_MODE").is_ok()
    }
    #[cfg(not(target_os = "linux"))]
    {
        disable_hw_accel
    }
}

/// 同机多实例自测：`LanPipe.exe --instance b`
fn instance_name() -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == "--instance" {
            return iter.next().cloned().filter(|s| !s.is_empty());
        }
        if let Some(rest) = arg.strip_prefix("--instance=") {
            return Some(rest.to_string()).filter(|s| !s.is_empty());
        }
    }
    None
}

/// 实例对应的默认端口偏移（间隔 10，避免同机冲突）。
/// `--scan <尾号>`：扫描本机各网段里最后一段等于该值的设备（无界面自测用）。
fn cli_scan_args() -> Option<u16> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let pos = args.iter().position(|a| a == "--scan")?;
    args.get(pos + 1)?.parse::<u16>().ok()
}

fn run_cli_scan(octet: u16) -> i32 {
    if octet > 255 {
        eprintln!("尾号必须在 0-255 之间（可输 5 或 005）");
        return 2;
    }
    let mut targets = net::scan_candidates(octet as u8, lanpipe_proto::DEFAULT_TCP_PORT);
    targets.extend(net::scan_candidates(
        octet as u8,
        lanpipe_proto::DEFAULT_TCP_PORT,
    ));
    targets.sort();
    targets.dedup();
    let short = format!("{octet:03}");
    println!(
        "扫描本机所有子网 *.{}:{}（{} 个候选，短 ID #{short}）",
        octet,
        lanpipe_proto::DEFAULT_TCP_PORT,
        targets.len()
    );
    let mut found = 0;
    for target in targets {
        let addr = std::net::SocketAddr::V4(target);
        if std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(700))
            .is_ok()
        {
            println!("found {addr} shortId=#{short}");
            found += 1;
        }
    }
    println!("共找到 {found} 台设备");
    0
}

fn port_offset(instance: Option<&str>) -> u16 {
    match instance {
        None => 0,
        Some(name) => match name.to_ascii_lowercase().as_str() {
            "a" => 0,
            "b" => 10,
            "c" => 20,
            "d" => 30,
            other => 10 * (((other.len() as u16) % 8) + 1),
        },
    }
}

/// 无界面发送模式（自测/脚本用）：
/// `LanPipe.exe --send 192.168.1.5:53311 <路径...> [--streams 4]`
fn cli_send_args() -> Option<(String, Vec<String>, usize)> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut target: Option<String> = None;
    let mut streams = 4usize;
    let mut paths = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--send" => {
                i += 1;
                target = args.get(i).cloned();
            }
            "--streams" => {
                i += 1;
                if let Some(v) = args.get(i).and_then(|s| s.parse::<usize>().ok()) {
                    streams = v.clamp(1, 8);
                }
            }
            other if other.starts_with("--") => {}
            other => paths.push(other.to_string()),
        }
        i += 1;
    }
    let target = target?;
    if paths.is_empty() {
        return None;
    }
    Some((target, paths, streams))
}

// release 下 debug_log! 为空，SendProgress 的解构字段只在 debug 日志里使用。
#[cfg_attr(not(debug_assertions), allow(unused_variables))]
fn run_cli_send(target: &str, paths: &[String], streams: usize) -> i32 {
    log(&format!("cli-send start target={target} streams={streams} paths={paths:?}"));
    let target = target.to_string();
    let paths: Vec<std::path::PathBuf> = paths.iter().map(std::path::PathBuf::from).collect();
    // 大目录（几万文件）的清单序列化/反序列化需要更深的栈，放到独立大栈线程里跑。
    let worker = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || -> i32 {
            let addr: std::net::SocketAddr = match target.parse() {
                Ok(addr) => addr,
                Err(err) => {
                    log(&format!("cli-send bad target: {err}"));
                    return 2;
                }
            };
            let started = std::time::Instant::now();
            let result = tauri::async_runtime::block_on(async move {
                let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<TransferEvent>();
                let drain = tokio::spawn(async move {
                    while let Some(ev) = rx.recv().await {
                        match &ev {
                            TransferEvent::SendProgress {
                                files_done,
                                files_total,
                                bytes_done,
                                bytes_total,
                                ..
                            } => debug_log!(
                                "cli-progress files={files_done}/{files_total} bytes={bytes_done}/{bytes_total}"
                            ),
                            TransferEvent::Sent {
                                files,
                                bytes,
                                elapsed_ms,
                                ..
                            } => log(&format!(
                                "cli-sent files={files} bytes={bytes} elapsed_ms={elapsed_ms}"
                            )),
                            TransferEvent::Failed { message, .. } => {
                                log(&format!("cli-failed {message}"))
                            }
                            _ => {}
                        }
                    }
                });
                // CLI 自测也带上发送方设备名（主机名/用户名），避免接收端显示「未知设备」。
                let res = send_paths_cancellable_named(
                    addr,
                    paths,
                    streams,
                    tx,
                    CancelHandle::new(),
                    settings::default_display_name(),
                )
                .await;
                let _ = drain.await;
                res
            });
            let elapsed = started.elapsed();
            match result {
                Ok(()) => {
                    log(&format!("cli-send ok in {:.3}s", elapsed.as_secs_f64()));
                    0
                }
                Err(err) => {
                    log(&format!("cli-send error: {err}"));
                    1
                }
            }
        })
        .expect("创建发送线程失败");
    worker.join().unwrap_or(1)
}

/// 应用入口：桌面 bin 调用它启动 GUI，移动端由 `mobile_entry_point` 生成 `start_app` 后调用。
///
/// CLI 自测（`--scan` / `--send`）只在桌面可用；两个平台共用同一套日志、运行时与插件装配。
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let cli = cli_send_args();
    let _ = LOG_FILE.set(if cli.is_some() {
        "cli-send.log".to_string()
    } else {
        "lanpipe.log".to_string()
    });
    log(&format!("LanPipe {} start", env!("CARGO_PKG_VERSION")));
    // Linux 必须在 GTK/WebKit 初始化前设置渲染相关环境变量；同时把环境写进日志便于排查。
    // 「禁用硬件加速」需要在窗口创建前生效，因此这里先按配置候选路径预读一次。
    #[cfg(target_os = "linux")]
    {
        let disable_hw_accel =
            settings::peek_disable_hardware_acceleration(instance_name().as_deref());
        prepare_linux_environment(disable_hw_accel);
        log(&format!(
            "linux env: session={:?} wayland={:?} display={:?} gdk_backend={:?} dmabuf_disabled={} compositing_disabled={} hw_accel_disabled={}",
            std::env::var("XDG_SESSION_TYPE").ok(),
            std::env::var("WAYLAND_DISPLAY").ok(),
            std::env::var("DISPLAY").ok(),
            std::env::var("GDK_BACKEND").ok(),
            std::env::var("WEBKIT_DISABLE_DMABUF_RENDERER").is_ok(),
            std::env::var("WEBKIT_DISABLE_COMPOSITING_MODE").is_ok(),
            disable_hw_accel,
        ));
    }
    std::panic::set_hook(Box::new(|info| {
        let message = format!("PANIC: {info}");
        log(&message);
        let trace = format!("{:?}", std::backtrace::Backtrace::force_capture());
        log(&trace);
        // 自定义 hook 会吞掉默认 panic 输出；Linux 终端启动时回显，否则窗口没出来就看不到原因。
        #[cfg(target_os = "linux")]
        {
            eprintln!("[lanpipe] {message}");
            eprintln!("{trace}");
        }
    }));

    // 大目录的清单可能几万条，统一提供更大的运行时栈（接收端解析 Offer 也受益）。
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .thread_stack_size(16 * 1024 * 1024)
        .enable_all()
        .build()
        .expect("创建 tokio 运行时失败");
    tauri::async_runtime::set(runtime.handle().clone());
    std::mem::forget(runtime);

    if let Some(octet) = cli_scan_args() {
        std::process::exit(run_cli_scan(octet));
    }

    if let Some((target, paths, streams)) = cli {
        let code = run_cli_send(&target, &paths, streams);
        std::process::exit(code);
    }

    let instance = instance_name();
    let offset = port_offset(instance.as_deref());
    log(&format!("instance={instance:?} port_offset={offset}"));

    let mut builder = tauri::Builder::default();

    // 桌面专属插件：单实例（第二次启动只把已有窗口叫到前台）与自更新。
    // 移动端不引入这两个 crate（见 Cargo.toml 的 target 依赖段），避免 Android 编译/运行问题。
    #[cfg(desktop)]
    {
        builder = builder
            .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
                show_main_window(app);
            }))
            .plugin(tauri_plugin_updater::Builder::new().build());
    }

    builder = builder
        .plugin(tauri_plugin_dialog::init())
        .manage(settings::SettingsState::default())
        .manage(net::NetState::default())
        .manage(staging::StagedState::default())
        .manage(BackdropState(std::sync::Mutex::new("none".to_string())))
        .setup(move |app| {
            log("setup: enter");
            #[cfg(desktop)]
            desktop_setup(app, instance.as_deref(), offset)?;
            #[cfg(mobile)]
            mobile::setup(app)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            firewall_status,
            firewall_allow,
            firewall_elevated,
            autostart_enabled,
            autostart_set,
            settings::get_settings,
            settings::save_settings,
            settings::reset_device_id,
            settings::config_location,
            settings::check_download_dir,
            settings::default_download_dir_path,
            settings::summarize_paths,
            staging::stage_paths,
            staging::stage_selection,
            staging::remove_staged,
            staging::clear_staged,
            staging::staged_info,
            net::list_peers,
            net::announce_now,
            net::discovery_diag,
            net::scan_last_octet,
            net::local_info,
            net::restart_net,
            net::start_send,
            net::stop_send,
            net::stop_receive,
            reveal_path,
            backdrop_info,
            backdrop_apply,
            window_shadow,
            check_update,
            diagnostics,
            // 移动端原生桥接（桌面端为返回错误的占位实现），见 `mobile.rs`。
            mobile::android_insets,
            mobile::android_local_network_status,
            mobile::android_all_files_access,
            mobile::android_request_all_files_access,
            mobile::android_public_download_dir,
            mobile::android_pick_files,
            mobile::android_pick_folder,
            mobile::android_pick_progress,
            mobile::android_take_shared_paths,
            mobile::android_pick_receive_tree,
            mobile::android_export_received,
            mobile::android_device_name,
            mobile::android_set_hardware_acceleration,
            settings::latest_received_dir,
            settings::latest_received_files,
            mobile::android_open_path,
            mobile::android_exit,
            mobile::android_foreground_start,
            mobile::android_foreground_stop,
        ]);

    // 移动端专属装配钩子（桌面端为 no-op），见 `mobile::init`。
    builder = mobile::init(builder);

    builder
        .run(tauri::generate_context!())
        .expect("failed to run LanPipe");
}

/// 桌面端 setup：配置/网络初始化 + 手动建窗（无边框透明）+ 托盘 + 材质。
// release 下 debug_log! 为空，page_load 的 payload 只在 debug 日志里使用。
#[cfg_attr(not(debug_assertions), allow(unused_variables))]
#[cfg(desktop)]
fn desktop_setup(
    app: &mut tauri::App,
    instance: Option<&str>,
    offset: u16,
) -> Result<(), Box<dyn std::error::Error>> {
    use tauri::Manager;

    match settings::bootstrap(app.handle(), instance, offset) {
        Ok(()) => log("setup: settings ok"),
        Err(err) => log(&format!("setup: settings failed: {err}")),
    }

    // 禁用硬件加速：Windows 下不启用透明窗口/DWM 材质并给 WebView2 加 --disable-gpu；
    // Linux 已在 GTK 初始化前通过环境变量关闭加速合成；Android 由 MainActivity 单独处理。
    let disable_hw_accel = settings::current_hardware_acceleration_disabled(app.handle());
    log(&format!(
        "setup: hardware acceleration {}",
        if software_rendering_active(disable_hw_accel) {
            "disabled (software rendering)"
        } else {
            "enabled"
        }
    ));

    match tauri::async_runtime::block_on(net::start(app.handle())) {
        Ok(()) => log("setup: net started"),
        Err(err) => log(&format!("setup: net failed: {err}")),
    }

    let title = match instance {
        Some(name) => format!("LanPipe ({name})"),
        None => "LanPipe".to_string(),
    };
    let builder = tauri::WebviewWindowBuilder::new(
        app,
        "main",
        tauri::WebviewUrl::App("index.html".into()),
    )
    .title(title)
    .inner_size(1040.0, 760.0)
    .min_inner_size(820.0, 560.0)
    // 自绘标题栏（WinUI 风格）：去掉系统标题栏，Mica/Acrylic 才能铺满整个窗口。
    .decorations(false)
    .center();

    // 透明窗口只服务于 Windows 的 Mica/Acrylic。Linux 上没有系统材质可透出，
    // RGBA visual 反而会放大 WebKitGTK/自研合成器（如 Denial）的合成兼容问题：
    // 窗口停在 xdg-shell 初始 commit 之后不映射，表现为「命令行无回显、无界面」。
    // 禁用硬件加速（Windows）时同样使用不透明窗口，走纯色背景。
    #[cfg(target_os = "windows")]
    let builder = builder.transparent(!disable_hw_accel);

    // Linux 托盘（libappindicator/GTK 菜单）推迟到首屏加载、主循环已开始后再建，
    // 避免窗口映射前被托盘初始化卡住；LANPIPE_NO_TRAY=1 可完全跳过。
    #[cfg(target_os = "linux")]
    let tray_built = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));

    let mut window = builder.on_page_load(move |_window, payload| {
        debug_log!("page_load {:?} {}", payload.event(), payload.url());
        #[cfg(target_os = "linux")]
        {
            use tauri::Manager;
            if !env_flag("LANPIPE_NO_TRAY")
                && !tray_built.swap(true, std::sync::atomic::Ordering::SeqCst)
            {
                match build_tray(_window.app_handle()) {
                    Ok(()) => log("setup: tray ok (after page load)"),
                    Err(err) => log(&format!("setup: tray failed: {err}")),
                }
            }
        }
    });

    // 仅用于自动化验收：设置 LANPIPE_CDP=<port> 时开放 DevTools 协议端口。
    // 禁用硬件加速时（Windows）追加 --disable-gpu；wry 在提供自定义参数时会替换其默认参数，
    // 因此一并保留默认的 --disable-features，避免 SmartScreen 等干扰。
    let mut browser_args: Vec<String> = Vec::new();
    if let Ok(port) = std::env::var("LANPIPE_CDP") {
        if !port.is_empty() {
            browser_args.push(format!("--remote-debugging-port={port}"));
            browser_args.push(format!(
                "--remote-allow-origins=http://127.0.0.1:{port}"
            ));
        }
    }
    #[cfg(target_os = "windows")]
    if disable_hw_accel {
        browser_args.push("--disable-gpu".to_string());
        browser_args.push(
            "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection".to_string(),
        );
    }
    if !browser_args.is_empty() {
        window = window.additional_browser_args(&browser_args.join(" "));
    }

    log("setup: building window");
    match window.build() {
        Ok(window) => {
            tune_window_frame(&window);
            let startup_theme = match window.theme() {
                Ok(tauri::Theme::Dark) => "dark",
                _ => "light",
            };
            let backdrop = if disable_hw_accel {
                log("backdrop: skipped (hardware acceleration disabled)");
                "none"
            } else {
                apply_backdrop(&window, startup_theme)
            };
            log(&format!(
                "setup: window built, url={:?}, visible={:?}, backdrop={backdrop}",
                window.url(),
                window.is_visible()
            ));
            if let Ok(mut guard) = app.state::<BackdropState>().0.lock() {
                *guard = backdrop.to_string();
            }
            // 关闭窗口 = 收进托盘（托盘菜单里才是真正退出）
            let win = window.clone();
            window.on_window_event(move |event| {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = win.hide();
                }
            });
            #[cfg(not(target_os = "linux"))]
            match build_tray(app.handle()) {
                Ok(()) => log("setup: tray ok"),
                Err(err) => log(&format!("setup: tray failed: {err}")),
            }
            #[cfg(target_os = "linux")]
            if env_flag("LANPIPE_NO_TRAY") {
                log("setup: tray skipped (LANPIPE_NO_TRAY=1)");
            }
        }
        Err(err) => log(&format!("setup: window build FAILED: {err}")),
    }
    Ok(())
}

/// 诊断页：一次性返回网卡、端口、发现状态、防火墙、材质、状态目录与附近设备。
#[tauri::command]
fn diagnostics(app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    use serde_json::json;
    use tauri::Manager;

    let cfg = settings::snapshot(&app)?;
    let local = net::local_info(app.clone())?;
    let peers = net::list_peers(app.clone());
    let backdrop = app
        .state::<BackdropState>()
        .0
        .lock()
        .map(|guard| guard.clone())
        .unwrap_or_default();
    let state_dir = lanpipe_net::journal::default_state_dir();
    let journal_dir = state_dir.join("journals");
    let journal_count = std::fs::read_dir(&journal_dir)
        .map(|dir| dir.flatten().count())
        .unwrap_or(0);
    let config_path = app
        .state::<settings::SettingsState>()
        .path_string();

    Ok(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "builtAt": BUILT_AT_SECS.trim().parse::<u64>().unwrap_or(0),
        "osBuild": os_build(),
        "webviewVersion": webview_runtime().unwrap_or_default(),
        "transparencyRegressed": transparency_regressed(),
        "backdrop": backdrop,
        "hardwareAcceleration": if software_rendering_active(
            settings::current_hardware_acceleration_disabled(&app),
        ) {
            "disabled"
        } else {
            "enabled"
        },
        "configPath": config_path,
        "stateDir": state_dir.to_string_lossy(),
        "journalCount": journal_count,
        "listen": { "udp": local.get("udpPort"), "tcp": local.get("tcpPort") },
        "discovery": cfg.network.discovery,
        "streams": cfg.transfer.streams,
        "downloadDir": cfg.download_dir,
        "shortId": local.get("shortId"),
        "deviceId": cfg.device_id,
        "interfaces": net::interface_details(),
        "peers": peers,
        "firewall": firewall::status(),
    }))
}

/// 托盘：左键显示主窗口，菜单可显示或退出。仅桌面端。
#[cfg(desktop)]
fn build_tray(app: &tauri::AppHandle) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItem};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

    let show = MenuItem::with_id(app, "show", "显示主界面", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出 LanPipe", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &quit])?;

    let mut builder = TrayIconBuilder::with_id("main-tray")
        .tooltip("LanPipe")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main_window(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }
    builder.build(app)?;
    Ok(())
}

/// 把主窗口叫到前台（单实例二次启动、托盘左键）。仅桌面端。
#[cfg(desktop)]
fn show_main_window(app: &tauri::AppHandle) {
    use tauri::Manager;
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

/// 开机自启：HKCU\Software\Microsoft\Windows\CurrentVersion\Run
#[tauri::command]
fn autostart_enabled() -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("reg")
            .args([
                "query",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                "/v",
                "LanPipe",
            ])
            .creation_flags(0x0800_0000)
            .output()
            .map(|out| out.status.success())
            .unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        false
    }
}

#[tauri::command]
fn autostart_set(enabled: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
        let status = if enabled {
            let exe = std::env::current_exe().map_err(|err| err.to_string())?;
            std::process::Command::new("reg")
                .args([
                    "add",
                    key,
                    "/v",
                    "LanPipe",
                    "/t",
                    "REG_SZ",
                    "/d",
                    &format!("\"{}\"", exe.display()),
                    "/f",
                ])
                .creation_flags(0x0800_0000)
                .status()
        } else {
            std::process::Command::new("reg")
                .args(["delete", key, "/v", "LanPipe", "/f"])
                .creation_flags(0x0800_0000)
                .status()
        };
        status
            .map_err(|err| err.to_string())
            .and_then(|code| if code.success() { Ok(()) } else { Err("注册表写入失败".into()) })
    }
    #[cfg(not(windows))]
    {
        let _ = enabled;
        Err("当前平台暂不支持".into())
    }
}

/// 在系统文件管理器中显示一个路径（接收目录、已接收文件）。
#[tauri::command]
fn reveal_path(path: String) -> Result<(), String> {
    let target = std::path::PathBuf::from(&path);
    if !target.exists() {
        return Err(format!("路径不存在: {path}"));
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        // 0x08000000 = CREATE_NO_WINDOW，避免弹出命令行窗口。
        std::process::Command::new("explorer")
            .arg(&path)
            .creation_flags(0x0800_0000)
            .spawn()
            .map_err(|err| format!("打开失败: {err}"))?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&path)
            .spawn()
            .map_err(|err| format!("打开失败: {err}"))?;
    }
    #[cfg(all(unix, not(any(target_os = "macos", target_os = "android"))))]
    {
        std::process::Command::new("xdg-open")
            .arg(&path)
            .spawn()
            .map_err(|err| format!("打开失败: {err}"))?;
    }
    #[cfg(target_os = "android")]
    {
        // Android 没有「用文件管理器打开目录」的等价语义，前端应改用系统分享/文件选择器。
        Err("移动端暂不支持在文件管理器中打开".into())
    }
    #[cfg(not(target_os = "android"))]
    {
        Ok(())
    }
}

/// WebView2 运行时版本（如 "154.0.4258.62"）；拿不到时返回 None。
fn webview_runtime() -> Option<String> {
    tauri::webview_version().ok()
}

/// WebView2 透明回归：145.x / 154.x 稳定版会把窗口底板画成不透明的主题色，
/// 导致 transparent + DefaultBackgroundColor(alpha=0) 失效（整窗发灰）。
/// 参考 MicrosoftEdge/WebView2Feedback#5481（已关闭）与 #5752（open，154.0.4258.62）。
/// 设 `LANPIPE_TRANSPARENCY=force` 可强制按"透明可用"处理。
fn transparency_regressed() -> bool {
    if matches!(std::env::var("LANPIPE_TRANSPARENCY").as_deref(), Ok("force")) {
        return false;
    }
    let Some(version) = webview_runtime() else {
        return false;
    };
    let major: u32 = version
        .split('.')
        .next()
        .and_then(|part| part.parse().ok())
        .unwrap_or(0);
    matches!(major, 145 | 154)
}

/// 当前窗口实际生效的背景材质（mica / acrylic / none）。
pub struct BackdropState(pub std::sync::Mutex<String>);

/// 当前系统支持的材质列表（按优先级）。
///
/// 规则来自微软文档：
/// - Mica 需要 Windows 11（build >= 22000），且不支持时系统只回退纯色；
/// - Acrylic 需要 Windows 10 1809（build >= 17763）以上；
/// - 不支持的一律用纯色，避免出现"透明窗口直接看到桌面"的问题。
#[cfg(windows)]
fn mica_effect(theme: &str) -> tauri::window::Effect {
    use tauri::window::Effect;
    // DWM 的 Mica 有明确的浅色/深色变体；用变体而不是让系统按系统主题取色，
    // 才能让「浅色界面 + 深色系统」也拿到浅色材质（否则整窗发灰）。
    if theme == "dark" {
        Effect::MicaDark
    } else {
        Effect::MicaLight
    }
}

#[cfg(windows)]
fn backdrop_candidates(theme: &str) -> Vec<(&'static str, tauri::window::Effect)> {
    use tauri::window::Effect;
    let forced = std::env::var("LANPIPE_BACKDROP").unwrap_or_default();
    match forced.as_str() {
        "none" => return Vec::new(),
        "mica" => return vec![("mica", mica_effect(theme))],
        "acrylic" => return vec![("acrylic", Effect::Acrylic)],
        _ => {}
    }
    let build = os_build();
    log(&format!("backdrop: os build {build}, theme {theme}"));
    if build >= 22000 {
        vec![("mica", mica_effect(theme)), ("acrylic", Effect::Acrylic)]
    } else if build >= 17763 {
        vec![("acrylic", Effect::Acrylic)]
    } else {
        Vec::new()
    }
}

/// 尝试给窗口应用系统材质，返回实际生效的材质名。
fn apply_backdrop(window: &tauri::WebviewWindow, theme: &str) -> &'static str {
    #[cfg(target_os = "windows")]
    {
        use tauri::window::EffectsBuilder;
        if transparency_regressed() {
            let version = webview_runtime().unwrap_or_default();
            log(&format!(
                "backdrop: webview2 {version} paints an opaque theme-derived base (#5752), fallback to solid"
            ));
            let _ = window.set_effects(None);
            return "none";
        }
        for (name, effect) in backdrop_candidates(theme) {
            let config = EffectsBuilder::new().effect(effect).build();
            match window.set_effects(Some(config)) {
                Ok(()) => {
                    debug_log!("backdrop: {name} applied");
                    return name;
                }
                Err(err) => log(&format!("backdrop: {name} failed: {err}")),
            }
        }
        log("backdrop: no material, use solid background");
    }
    let _ = window;
    let _ = theme;
    "none"
}

/// 系统 build 号（Windows 用于判断 Mica/圆角能力）；非 Windows 返回 0。
fn os_build() -> u64 {
    #[cfg(windows)]
    {
        windows_version::OsVersion::current().build as u64
    }
    #[cfg(not(windows))]
    {
        0
    }
}

#[cfg(windows)]
#[repr(C)]
struct DwmMargins {
    cx_left_width: i32,
    cx_right_width: i32,
    cy_top_height: i32,
    cy_bottom_height: i32,
}

#[cfg(windows)]
#[link(name = "user32")]
extern "system" {
    fn GetWindowLongPtrW(hwnd: isize, index: i32) -> isize;

    fn SetWindowLongPtrW(hwnd: isize, index: i32, value: isize) -> isize;

    fn SetWindowPos(
        hwnd: isize,
        insert_after: isize,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        flags: u32,
    ) -> i32;
}

#[cfg(windows)]
#[link(name = "dwmapi")]
extern "system" {
    fn DwmExtendFrameIntoClientArea(hwnd: isize, margins: *const DwmMargins) -> i32;

    fn DwmSetWindowAttribute(
        hwnd: isize,
        attr: u32,
        value: *const core::ffi::c_void,
        size: u32,
    ) -> i32;
}

/// 调窗口外框：去掉无边框窗口那圈生硬的 1px 黑边（保留柔和阴影），Win11 用圆角。
#[cfg(windows)]
fn tune_window_frame(window: &tauri::WebviewWindow) {
    const DWMWA_BORDER_COLOR: u32 = 34;
    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWCP_ROUND: u32 = 2;
    const DWMWA_COLOR_NONE: u32 = 0xFFFF_FFFE;

    let Ok(hwnd) = window.hwnd() else { return };
    let hwnd = hwnd.0 as isize;
    unsafe {
        // 无边框窗口必须把 DWM 边框向内扩 1px，系统才会绘制柔和阴影；
        // 边框颜色随后设为"无"，避免出现那圈生硬的 1px 黑/白线。
        let margins = DwmMargins {
            cx_left_width: 1,
            cx_right_width: 1,
            cy_top_height: 1,
            cy_bottom_height: 1,
        };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
        let none = DWMWA_COLOR_NONE;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &none as *const u32 as *const core::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );
        let round = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &round as *const u32 as *const core::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );
    }

    // Win11：DWM 只对"带标准 resize frame"的窗口做圆角与投影。
    // 自绘标题栏窗口默认是 WS_POPUP，需补回 WS_THICKFRAME（不补 WS_CAPTION），
    // 否则圆角/阴影都不生效，且会出现无过渡的灰边。
    if os_build() >= 22000 {
        const GWL_STYLE: i32 = -16;
        const WS_THICKFRAME: isize = 0x0004_0000;
        const SWP_NOSIZE: u32 = 0x0001;
        const SWP_NOMOVE: u32 = 0x0002;
        const SWP_NOZORDER: u32 = 0x0004;
        const SWP_NOACTIVATE: u32 = 0x0010;
        const SWP_FRAMECHANGED: u32 = 0x0020;
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            if style != 0 && (style & WS_THICKFRAME) == 0 {
                let _ = SetWindowLongPtrW(hwnd, GWL_STYLE, style | WS_THICKFRAME);
                let _ = SetWindowPos(
                    hwnd,
                    0,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
        }
    }
}

#[cfg(not(windows))]
#[allow(dead_code)]
fn tune_window_frame(_window: &tauri::WebviewWindow) {
    // 非 Windows 平台没有 DWM 边框/圆角，由系统窗口管理器处理。
}

/// 防火墙规则是否已写入（程序 + UDP + TCP 三条）。
#[tauri::command]
fn firewall_status() -> bool {
    firewall::status()
}

/// 一键放行：弹 UAC 写入入站规则，随后返回是否成功。
#[tauri::command]
fn firewall_allow(app: tauri::AppHandle) -> Result<bool, String> {
    let config = settings::snapshot(&app)?;
    let exe = std::env::current_exe().map_err(|err| err.to_string())?;
    firewall::allow(&exe, config.listen.udp, config.listen.tcp)
}

/// 当前进程是否以管理员身份运行（决定按钮文案）。
#[tauri::command]
fn firewall_elevated() -> bool {
    firewall::is_elevated()
}

/// 检查更新：Ok(None) 表示已是最新；Err 表示网络或配置问题。
#[derive(serde::Serialize)]
pub struct UpdateInfo {
    pub version: String,
    pub notes: Option<String>,
    pub date: Option<String>,
}

#[tauri::command]
async fn check_update(app: tauri::AppHandle) -> Result<Option<UpdateInfo>, String> {
    // 移动端由应用商店负责更新，不引入 tauri-plugin-updater。
    #[cfg(desktop)]
    {
        use tauri_plugin_updater::UpdaterExt;
        let updater = app.updater().map_err(|err| err.to_string())?;
        match updater.check().await {
            Ok(Some(update)) => Ok(Some(UpdateInfo {
                version: update.version.clone(),
                notes: update.body.clone(),
                date: update.date.map(|value| value.to_string()),
            })),
            Ok(None) => Ok(None),
            Err(err) => Err(err.to_string()),
        }
    }
    #[cfg(mobile)]
    {
        let _ = app;
        Err("移动端请通过应用商店更新".into())
    }
}

/// 当前环境是否使用系统窗口阴影（Win11 为 true）。
#[tauri::command]
fn window_shadow() -> bool {
    os_build() >= 22000
}

/// 前端启动后读取，用于启用半透明层级样式。
#[tauri::command]
fn backdrop_apply(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, BackdropState>,
    mode: String,
) -> String {
    use tauri::Manager;
    // 禁用硬件加速时不使用系统透明材质，保持纯色窗口。
    if settings::current_hardware_acceleration_disabled(window.app_handle()) {
        if let Ok(mut guard) = state.0.lock() {
            *guard = "none".to_string();
        }
        return "none".to_string();
    }
    let resolved = match mode.as_str() {
        "dark" => "dark",
        "light" => "light",
        _ => match window.theme() {
            Ok(tauri::Theme::Dark) => "dark",
            _ => "light",
        },
    };
    let name = apply_backdrop(&window, resolved);
    if let Ok(mut guard) = state.0.lock() {
        *guard = name.to_string();
    }
    name.to_string()
}

#[tauri::command]
fn backdrop_info(state: tauri::State<'_, BackdropState>) -> String {
    state
        .0
        .lock()
        .map(|value| value.clone())
        .unwrap_or_else(|_| "none".to_string())
}
