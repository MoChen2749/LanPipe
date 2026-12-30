//! 移动端（Android / iOS）接入点。
//!
//! 桌面端沿用 `lib.rs` 里的手动建窗路径（无边框 + transparent + Mica/Acrylic 材质），
//! 移动端只有一个 Activity 内嵌 WebView 窗口，因此：
//! - 不调用 `transparent(true)` / `decorations(false)`（移动端没有窗口装饰，这些调用会失败）；
//! - 只创建主窗口 `main`，加载内置的 `index.html`；
//! - 配置加载与网络启动依赖 Android 主线程插件调用（`app.path().config_dir()` 等），
//!   放到后台线程执行，避免在 setup（主线程）里阻塞等待主线程回包。
//!
//! 原生能力（权限 / 多播锁 / SAF 文件选择 / 前台服务 / WindowInsets / 返回键）由 Android 侧的
//! `LanPipeNativePlugin`（Kotlin）实现，本文件负责：
//! - 注册该 Kotlin 插件（`android_plugin`）；
//! - 暴露前端约定的 `android_*` 命令（`generate_handler!` 在 `lib.rs` 中注册）；
//! - 轮询 WindowInsets 并以前端监听的 `android:insets` 事件转发。
//!
//! 前端约定的命令：`android_insets`、`android_pick_files`、`android_pick_folder`、
//! `android_open_path`、`android_exit`、`android_foreground_start`、`android_foreground_stop`。
//! 桌面端保留同名占位实现（除 `android_insets` 返回 0 之外都返回错误），这样
//! `generate_handler!` 无需按平台加 `cfg`。

use serde::{Deserialize, Serialize};

/// Android 端 WindowInsets，单位 dp（前端按 1dp ≈ 1 CSS px 使用）。
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct AndroidInsets {
    #[serde(default)]
    pub top: f64,
    #[serde(default)]
    pub bottom: f64,
    #[serde(default)]
    pub ime: f64,
}

impl AndroidInsets {
    /// 四舍五入后的整数值，用于判断是否真的变化（避免每 300ms 都向前端发事件）。
    #[cfg_attr(desktop, allow(dead_code))]
    fn key(&self) -> (i32, i32, i32) {
        (
            self.top.round() as i32,
            self.bottom.round() as i32,
            self.ime.round() as i32,
        )
    }
}

/// Kotlin 侧选择命令的返回体：零拷贝选择结果（直读路径或 `content://` URI + 元数据）。
#[cfg_attr(desktop, allow(dead_code))]
#[derive(Debug, Default, Deserialize)]
struct SelectionResponse {
    #[serde(default)]
    items: Vec<crate::staging::SelectionItem>,
}

/// Android 侧目录/文件导入进度（扫描 / 拷贝 / 校验）。桌面端返回 `active=false`。
#[cfg_attr(desktop, allow(dead_code))]
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PickProgress {
    #[serde(default)]
    pub active: bool,
    /// `scan` | `copy` | `verify` | `done` | `error`
    #[serde(default)]
    pub phase: String,
    #[serde(default)]
    pub files: u64,
    #[serde(default)]
    pub total_files: u64,
    #[serde(default)]
    pub bytes: u64,
    #[serde(default)]
    pub total_bytes: u64,
    #[serde(default)]
    pub message: String,
}

/// 已注册的 Kotlin 原生插件句柄（仅 Android）。
#[cfg(target_os = "android")]
#[derive(Clone)]
pub struct NativeBridge {
    handle: tauri::plugin::PluginHandle<tauri::Wry>,
}

/// 把 Rust 侧日志同时写到 Android logcat（`lanpipe-native` tag）。
///
/// `crate::log` 只写文件，而 Android 上 `std::env::temp_dir()` 指向应用不可写的
/// `/data/local/tmp`，日志会静默丢失；移动端关键路径需要可观测的 logcat 证据。
#[cfg(target_os = "android")]
pub(crate) fn native_log(app: &tauri::AppHandle, msg: &str) {
    use tauri::Manager as _;
    let Some(bridge) = app.try_state::<NativeBridge>() else {
        return;
    };
    let handle = bridge.inner().handle.clone();
    let _ = handle.run_mobile_plugin::<()>("log", serde_json::json!({ "msg": msg }));
}

#[cfg(not(target_os = "android"))]
pub(crate) fn native_log(_app: &tauri::AppHandle, _msg: &str) {}

/// 注册 Android 原生插件：Kotlin 类 `com.lanpipe.desktop.LanPipeNativePlugin`。
#[cfg(target_os = "android")]
fn android_plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    use tauri::Manager as _;
    tauri::plugin::Builder::new("lanpipe-native")
        .setup(|app, api| {
            let handle = api.register_android_plugin("com.lanpipe.desktop", "LanPipeNativePlugin")?;
            app.manage(NativeBridge { handle });
            crate::log("mobile: LanPipeNativePlugin registered");
            Ok(())
        })
        .build()
}

/// 移动端 Builder 预装配钩子：注册 Android 原生插件（桌面端 no-op，保持签名一致）。
///
/// 桌面端也会编译并调用该函数（no-op），这样 Windows 的 `cargo check` 就能覆盖签名。
pub fn init(builder: tauri::Builder<tauri::Wry>) -> tauri::Builder<tauri::Wry> {
    #[cfg(target_os = "android")]
    let builder = builder.plugin(android_plugin());
    builder
}

/// 移动端 setup：建主窗口 + 后台完成配置加载与网络启动 + 启动 insets 轮询。
#[cfg_attr(desktop, allow(dead_code))]
pub fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    // 移动端由 `tauri::mobile_entry_point` 决定生命周期，不需要桌面那套托盘/关闭收托盘逻辑。
    let _window = tauri::WebviewWindowBuilder::new(
        app,
        "main",
        tauri::WebviewUrl::App("index.html".into()),
    )
    .build()?;

    spawn_insets_watcher(app.handle().clone());

    let handle = app.handle().clone();
    let log_handle = handle.clone();
    std::thread::spawn(move || {
        match crate::settings::bootstrap(&handle, None, 0) {
            Ok(()) => {
                crate::log("mobile setup: settings ok");
                native_log(&log_handle, "mobile setup: settings ok");
            }
            Err(err) => {
                crate::log(&format!("mobile setup: settings failed: {err}"));
                native_log(&log_handle, &format!("mobile setup: settings failed: {err}"));
            }
        }
        native_log(&log_handle, "mobile setup: net start invoked");
        let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let watchdog_done = done.clone();
        let watchdog_log = log_handle.clone();
        std::thread::spawn(move || {
            for _ in 0..4 {
                std::thread::sleep(std::time::Duration::from_secs(5));
                if watchdog_done.load(std::sync::atomic::Ordering::Relaxed) {
                    return;
                }
                native_log(&watchdog_log, "mobile setup: net start still pending");
            }
        });
        let net_handle = handle.clone();
        let net_log = log_handle.clone();
        let net_started = std::time::Instant::now();
        tauri::async_runtime::spawn(async move {
            debug_log!("mobile setup: net task running");
            match crate::net::start(&net_handle).await {
                Ok(()) => {
                    crate::log("mobile setup: net started");
                    native_log(
                        &net_log,
                        &format!("mobile setup: net started ({:?})", net_started.elapsed()),
                    );
                }
                Err(err) => {
                    crate::log(&format!("mobile setup: net failed: {err}"));
                    native_log(&net_log, &format!("mobile setup: net failed: {err}"));
                }
            }
            done.store(true, std::sync::atomic::Ordering::Relaxed);
        });
    });

    Ok(())
}

/// 后台轮询原生 WindowInsets，并在变化时向前端派发 `android:insets`。
///
/// Tauri 插件的 Kotlin `trigger()` 只会送到插件 `registerListener` 的 Channel，
/// 到不了前端 `@tauri-apps/api/event` 的 `listen()`，因此事件必须由 Rust 侧 emit。
/// 每次轮询是一次 JNI 往返（约几十微秒），300ms 的间隔对电量可以忽略。
#[cfg(target_os = "android")]
fn spawn_insets_watcher(app: tauri::AppHandle) {
    use tauri::{Emitter, Manager};
    std::thread::spawn(move || {
        let mut last = AndroidInsets::default().key();
        let mut failures: u32 = 0;
        loop {
            std::thread::sleep(std::time::Duration::from_millis(300));
            let Some(bridge) = app.try_state::<NativeBridge>() else {
                return;
            };
            let handle = bridge.inner().handle.clone();
            match handle.run_mobile_plugin::<AndroidInsets>("getInsets", ()) {
                Ok(insets) => {
                    failures = 0;
                    if insets.key() != last {
                        last = insets.key();
                        crate::log(&format!(
                            "mobile insets: top={} bottom={} ime={}",
                            last.0, last.1, last.2
                        ));
                        let _ = app.emit("android:insets", insets);
                    }
                }
                Err(err) => {
                    failures += 1;
                    if failures > 40 {
                        crate::log(&format!("mobile insets: polling stopped: {err}"));
                        return;
                    }
                }
            }
        }
    });
}

#[cfg(not(target_os = "android"))]
fn spawn_insets_watcher(app: tauri::AppHandle) {
    let _ = app;
}

// ---------------------------------------------------------------------------
// 前端命令（移动端能力）
// ---------------------------------------------------------------------------

/// 当前 WindowInsets（首帧同步取值，之后靠 `android:insets` 事件更新）。
#[cfg(target_os = "android")]
#[tauri::command]
pub async fn android_insets(app: tauri::AppHandle) -> Result<AndroidInsets, String> {
    use tauri::Manager as _;
    let handle = app.state::<NativeBridge>().inner().handle.clone();
    handle
        .run_mobile_plugin_async::<AndroidInsets>("getInsets", ())
        .await
        .map_err(|e| e.to_string())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
pub async fn android_insets(_app: tauri::AppHandle) -> Result<AndroidInsets, String> {
    Ok(AndroidInsets::default())
}

/// Android 本地网络访问权限状态：`granted` / `denied` / `not_required` / `unknown`。
///
/// Android 17（API 37）起，局域网收发需要 `ACCESS_LOCAL_NETWORK` 运行时权限；
/// 未授权时系统内核对本进程的 UDP 发包返回 EPERM、入站包直接丢弃。
#[cfg(target_os = "android")]
#[tauri::command]
pub async fn android_local_network_status(app: tauri::AppHandle) -> Result<String, String> {
    use tauri::Manager as _;
    #[derive(serde::Deserialize)]
    struct Resp {
        status: String,
    }
    let handle = app.state::<NativeBridge>().inner().handle.clone();
    let resp: Resp = handle
        .run_mobile_plugin_async::<Resp>("localNetworkStatus", ())
        .await
        .map_err(|e| e.to_string())?;
    Ok(resp.status)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
pub async fn android_local_network_status(_app: tauri::AppHandle) -> Result<String, String> {
    Ok("not_required".into())
}
/// Android 存储能力：是否支持「所有文件访问」以及是否已授予。
#[derive(serde::Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct StorageAccess {
    /// 是否已获得写公共目录所需权限（Android 11+：所有文件访问；Android 9 及以下：旧版写存储）
    pub granted: bool,
    /// Android 11+ 是否有「所有文件访问」能力
    pub supported: bool,
    /// Android 9 及以下：可用 WRITE_EXTERNAL_STORAGE + 直接路径写公共 Download
    pub legacy: bool,
    pub sdk: i32,
}

/// 是否持有「所有文件访问」权限（Android 11+ 公共下载目录需要）。
#[cfg(target_os = "android")]
#[tauri::command]
pub async fn android_all_files_access(app: tauri::AppHandle) -> Result<StorageAccess, String> {
    use tauri::Manager as _;
    #[derive(serde::Deserialize)]
    struct Resp {
        granted: bool,
        supported: bool,
        legacy: bool,
        sdk: i32,
    }
    let handle = app.state::<NativeBridge>().inner().handle.clone();
    let resp: Resp = handle
        .run_mobile_plugin_async::<Resp>("allFilesAccess", ())
        .await
        .map_err(|e| e.to_string())?;
    Ok(StorageAccess {
        granted: resp.granted,
        supported: resp.supported,
        legacy: resp.legacy,
        sdk: resp.sdk,
    })
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
pub async fn android_all_files_access(_app: tauri::AppHandle) -> Result<StorageAccess, String> {
    Ok(StorageAccess {
        granted: true,
        supported: true,
        legacy: false,
        sdk: 0,
    })
}

/// 打开系统「所有文件访问」授权页。
#[cfg(target_os = "android")]
#[tauri::command]
pub async fn android_request_all_files_access(app: tauri::AppHandle) -> Result<(), String> {
    use tauri::Manager as _;
    let handle = app.state::<NativeBridge>().inner().handle.clone();
    handle
        .run_mobile_plugin_async::<serde_json::Value>("requestAllFilesAccess", ())
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
pub async fn android_request_all_files_access(_app: tauri::AppHandle) -> Result<(), String> {
    Ok(())
}

/// 用 SAF 选择“保存到”的目标文件夹（持久化授权）。
#[cfg(target_os = "android")]
#[tauri::command]
pub async fn android_pick_receive_tree(app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    use tauri::Manager as _;
    let handle = app.state::<NativeBridge>().inner().handle.clone();
    handle
        .run_mobile_plugin_async::<serde_json::Value>("pickReceiveTree", ())
        .await
        .map_err(|e| e.to_string())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
pub async fn android_pick_receive_tree(_app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    Err("仅 Android 支持选择导出文件夹".into())
}

/// 把已接收的目录导出到「下载」（MediaStore / 旧版直接路径）或 SAF 自选文件夹。
#[cfg(target_os = "android")]
#[tauri::command]
pub async fn android_export_received(
    app: tauri::AppHandle,
    src: String,
    mode: String,
    tree_uri: Option<String>,
    files: Vec<String>,
) -> Result<serde_json::Value, String> {
    use tauri::Manager as _;
    let handle = app.state::<NativeBridge>().inner().handle.clone();
    let args = serde_json::json!({
        "src": src,
        "mode": mode,
        "treeUri": tree_uri,
        "files": files,
    });
    handle
        .run_mobile_plugin_async::<serde_json::Value>("exportReceived", args)
        .await
        .map_err(|e| e.to_string())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
pub async fn android_export_received(
    _app: tauri::AppHandle,
    _src: String,
    _mode: String,
    _tree_uri: Option<String>,
    _files: Vec<String>,
) -> Result<serde_json::Value, String> {
    Err("仅 Android 支持导出".into())
}

/// 公共下载目录（/storage/emulated/0/Download/LanPipe）。
#[cfg(target_os = "android")]
#[tauri::command]
pub async fn android_public_download_dir(app: tauri::AppHandle) -> Result<String, String> {
    use tauri::Manager as _;
    #[derive(serde::Deserialize)]
    struct Resp {
        path: String,
    }
    let handle = app.state::<NativeBridge>().inner().handle.clone();
    let resp: Resp = handle
        .run_mobile_plugin_async::<Resp>("publicDownloadDir", ())
        .await
        .map_err(|e| e.to_string())?;
    Ok(resp.path)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
pub async fn android_public_download_dir(_app: tauri::AppHandle) -> Result<String, String> {
    Err("android_public_download_dir: 仅在 Android 可用".into())
}

/// Android 系统设备名（「设置 → 关于本机」里的手机名称）及其来源，用于默认显示名与诊断。
#[derive(serde::Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DeviceNameInfo {
    pub name: String,
    /// 命中的来源：`settings.global.device_name`、`ro.product.marketname` 等。
    pub source: String,
    pub sdk: i32,
    pub manufacturer: String,
    pub model: String,
}

#[cfg(target_os = "android")]
#[tauri::command]
pub async fn android_device_name(app: tauri::AppHandle) -> Result<DeviceNameInfo, String> {
    use tauri::Manager as _;
    #[derive(serde::Deserialize)]
    struct Resp {
        name: String,
        source: String,
        sdk: i32,
        manufacturer: String,
        model: String,
    }
    let handle = app.state::<NativeBridge>().inner().handle.clone();
    let resp: Resp = handle
        .run_mobile_plugin_async::<Resp>("deviceName", ())
        .await
        .map_err(|e| e.to_string())?;
    Ok(DeviceNameInfo {
        name: resp.name,
        source: resp.source,
        sdk: resp.sdk,
        manufacturer: resp.manufacturer,
        model: resp.model,
    })
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
pub async fn android_device_name(_app: tauri::AppHandle) -> Result<DeviceNameInfo, String> {
    Err("android_device_name: 仅在 Android 可用".into())
}

/// Android：切换 WebView 硬件加速（设置项「禁用硬件加速」，立即生效，默认开启）。
///
/// 桌面端由 `settings::disable_hardware_acceleration` + 环境变量 / WebView2 参数处理，
/// 此命令仅 Android 有实际动作，桌面端返回 `Ok(())` 以保持 `generate_handler!` 跨平台一致。
#[cfg(target_os = "android")]
#[tauri::command]
pub async fn android_set_hardware_acceleration(
    app: tauri::AppHandle,
    enabled: bool,
) -> Result<(), String> {
    use tauri::Manager as _;
    let handle = app.state::<NativeBridge>().inner().handle.clone();
    handle
        .run_mobile_plugin_async::<serde_json::Value>(
            "setHardwareAcceleration",
            serde_json::json!({ "enabled": enabled }),
        )
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
pub async fn android_set_hardware_acceleration(
    _app: tauri::AppHandle,
    _enabled: bool,
) -> Result<(), String> {
    Ok(())
}

/// SAF 多选文件：可直读共享存储时返回原始路径，否则返回 `content://` URI + 元数据（零暂存）。
#[cfg(target_os = "android")]
#[tauri::command]
pub async fn android_pick_files(
    app: tauri::AppHandle,
) -> Result<Vec<crate::staging::SelectionItem>, String> {
    use tauri::Manager as _;
    let handle = app.state::<NativeBridge>().inner().handle.clone();
    let resp = handle
        .run_mobile_plugin_async::<SelectionResponse>("pickFiles", serde_json::json!({}))
        .await
        .map_err(|e| e.to_string())?;
    Ok(resp.items)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
pub async fn android_pick_files(
    _app: tauri::AppHandle,
) -> Result<Vec<crate::staging::SelectionItem>, String> {
    Err("android_pick_files: 仅在 Android 可用".into())
}

/// SAF 选择目录：可直读共享存储时返回原始目录，否则返回 `content://` 条目清单（零暂存）。
#[cfg(target_os = "android")]
#[tauri::command]
pub async fn android_pick_folder(
    app: tauri::AppHandle,
) -> Result<Vec<crate::staging::SelectionItem>, String> {
    use tauri::Manager as _;
    let handle = app.state::<NativeBridge>().inner().handle.clone();
    let resp = handle
        .run_mobile_plugin_async::<SelectionResponse>("pickFolder", serde_json::json!({}))
        .await
        .map_err(|e| e.to_string())?;
    Ok(resp.items)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
pub async fn android_pick_folder(
    _app: tauri::AppHandle,
) -> Result<Vec<crate::staging::SelectionItem>, String> {
    Err("android_pick_folder: 仅在 Android 可用".into())
}

/// 读取 Android 导入进度（扫描/拷贝/校验）。前端在选择文件/文件夹后轮询，用于提示大目录的导入进度；
/// 桌面端返回 `active=false`。
#[cfg(target_os = "android")]
#[tauri::command]
pub async fn android_pick_progress(app: tauri::AppHandle) -> Result<PickProgress, String> {
    use tauri::Manager as _;
    let handle = app.state::<NativeBridge>().inner().handle.clone();
    handle
        .run_mobile_plugin_async::<PickProgress>("pickProgress", serde_json::json!({}))
        .await
        .map_err(|e| e.to_string())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
pub async fn android_pick_progress(_app: tauri::AppHandle) -> Result<PickProgress, String> {
    Ok(PickProgress::default())
}

/// 取走系统分享进来的文件（`content://` URI + 元数据或直读路径，零暂存）。
///
/// 冷启动分享时前端还没起来，Kotlin 先把选择结果攒着；前端首屏加载后调用本命令
/// 一次性取走，取走即清空，避免重复加入待发送区。
#[cfg(target_os = "android")]
#[tauri::command]
pub async fn android_take_shared_paths(
    app: tauri::AppHandle,
) -> Result<Vec<crate::staging::SelectionItem>, String> {
    use tauri::Manager as _;
    let handle = app.state::<NativeBridge>().inner().handle.clone();
    let resp = handle
        .run_mobile_plugin_async::<SelectionResponse>("takeSharedPaths", serde_json::json!({}))
        .await
        .map_err(|e| e.to_string())?;
    Ok(resp.items)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
pub async fn android_take_shared_paths(
    _app: tauri::AppHandle,
) -> Result<Vec<crate::staging::SelectionItem>, String> {
    Ok(Vec::new())
}

/// 用系统应用打开接收到的文件 / 目录（`mode` 为 `file` 或 `folder`）。
#[cfg(target_os = "android")]
#[tauri::command]
pub async fn android_open_path(
    app: tauri::AppHandle,
    path: String,
    mode: Option<String>,
) -> Result<(), String> {
    use tauri::Manager as _;
    let handle = app.state::<NativeBridge>().inner().handle.clone();
    handle
        .run_mobile_plugin_async::<()>(
            "openPath",
            serde_json::json!({ "path": path, "mode": mode.unwrap_or_else(|| "file".into()) }),
        )
        .await
        .map_err(|e| e.to_string())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
pub async fn android_open_path(
    _app: tauri::AppHandle,
    _path: String,
    _mode: Option<String>,
) -> Result<(), String> {
    Err("android_open_path: 仅在 Android 可用".into())
}

/// 退出应用（Android 上等价于 finish Activity；延迟 150ms 让前端 promise 有机会 resolve）。
#[cfg(target_os = "android")]
#[tauri::command]
pub async fn android_exit(app: tauri::AppHandle) -> Result<(), String> {
    let handle = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(150));
        handle.exit(0);
    });
    Ok(())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
pub async fn android_exit(_app: tauri::AppHandle) -> Result<(), String> {
    Err("android_exit: 仅在 Android 可用".into())
}

/// 启动 dataSync 前台服务（保持传输在后台不被系统冻结），通知栏显示常驻通知。
#[cfg(target_os = "android")]
#[tauri::command]
pub async fn android_foreground_start(app: tauri::AppHandle) -> Result<(), String> {
    use tauri::Manager as _;
    let handle = app.state::<NativeBridge>().inner().handle.clone();
    handle
        .run_mobile_plugin_async::<()>("startForeground", ())
        .await
        .map_err(|e| e.to_string())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
pub async fn android_foreground_start(_app: tauri::AppHandle) -> Result<(), String> {
    Err("android_foreground_start: 仅在 Android 可用".into())
}

/// 停止 dataSync 前台服务。
#[cfg(target_os = "android")]
#[tauri::command]
pub async fn android_foreground_stop(app: tauri::AppHandle) -> Result<(), String> {
    use tauri::Manager as _;
    let handle = app.state::<NativeBridge>().inner().handle.clone();
    handle
        .run_mobile_plugin_async::<()>("stopForeground", ())
        .await
        .map_err(|e| e.to_string())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
pub async fn android_foreground_stop(_app: tauri::AppHandle) -> Result<(), String> {
    Err("android_foreground_stop: 仅在 Android 可用".into())
}
