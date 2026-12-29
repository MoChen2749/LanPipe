//! 设置与身份：config.json 的读写、校验与设备 ID 管理。
//!
//! 约定：UI 只通过命令读写设置，不直接碰配置文件；写入使用临时文件 + rename 保证原子性。

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};
use walkdir::WalkDir;

use lanpipe_proto::{DEFAULT_TCP_PORT, DEFAULT_UDP_PORT};

const CONFIG_VERSION: u32 = 1;

/// 加载配置时是否需要重新探测设备名：
/// - 空名与界面占位「未知设备」在各平台都视为未设置；
/// - Linux/macOS 旧版本把 `COMPUTERNAME` 缺省写成了 `LanPipe-Device`，需要迁移为真实主机名/用户名；
/// - Windows 上 `LanPipe-Device` 可能是用户主动选择的名字，不自动改写；Android 保持原有占位逻辑。
fn is_legacy_placeholder(name: &str) -> bool {
    if name.is_empty() || name == "未知设备" {
        return true;
    }
    cfg!(all(unix, not(target_os = "android"))) && name == "LanPipe-Device"
}

/// 规范化候选设备名：取首行、去引号与域后缀，排除空值与 `localhost`，最多 64 字符。
///
/// 例如 `denial-pad.local` → `denial-pad`；`localhost` 视为无意义（交由用户名兜底）。
fn clean_device_name(raw: &str) -> Option<String> {
    let line = raw.lines().next().unwrap_or("").trim().trim_matches('"').trim();
    if line.is_empty() {
        return None;
    }
    let base = line.split('.').next().unwrap_or(line).trim();
    if base.is_empty() || base.eq_ignore_ascii_case("localhost") {
        return None;
    }
    Some(base.chars().take(64).collect())
}

fn env_device_name(key: &str) -> Option<String> {
    std::env::var(key).ok().as_deref().and_then(clean_device_name)
}

/// 读取系统主机名（Linux/macOS，不含 Android）：`/proc` → `HOSTNAME` → `/etc/hostname` → `hostname`。
#[cfg(all(unix, not(target_os = "android")))]
fn system_hostname() -> Option<String> {
    #[cfg(target_os = "linux")]
    if let Ok(text) = fs::read_to_string("/proc/sys/kernel/hostname") {
        if let Some(name) = clean_device_name(&text) {
            return Some(name);
        }
    }
    if let Some(name) = env_device_name("HOSTNAME") {
        return Some(name);
    }
    if let Ok(text) = fs::read_to_string("/etc/hostname") {
        if let Some(name) = clean_device_name(&text) {
            return Some(name);
        }
    }
    std::process::Command::new("hostname")
        .output()
        .ok()
        .filter(|out| out.status.success())
        .and_then(|out| clean_device_name(&String::from_utf8_lossy(&out.stdout)))
}

/// 当前用户名（Linux/macOS，不含 Android）：`USER` → `LOGNAME` → `whoami`。
#[cfg(all(unix, not(target_os = "android")))]
fn system_username() -> Option<String> {
    env_device_name("USER")
        .or_else(|| env_device_name("LOGNAME"))
        .or_else(|| {
            std::process::Command::new("whoami")
                .output()
                .ok()
                .filter(|out| out.status.success())
                .and_then(|out| clean_device_name(&String::from_utf8_lossy(&out.stdout)))
        })
}

/// 默认设备名：Windows 沿用 `COMPUTERNAME`；Linux/macOS 依次尝试系统主机名、当前用户名；
/// Android 保留原占位（由设备名探测/用户修改覆盖），最终兜底 `LanPipe-Device`。
pub(crate) fn default_display_name() -> String {
    #[cfg(target_os = "windows")]
    {
        if let Some(name) = env_device_name("COMPUTERNAME") {
            return name;
        }
        if let Some(name) = env_device_name("USERNAME") {
            return name;
        }
    }
    #[cfg(all(unix, not(target_os = "android")))]
    {
        if let Some(name) = system_hostname() {
            return name;
        }
        if let Some(name) = system_username() {
            return name;
        }
    }
    "LanPipe-Device".to_string()
}

/// 环境变量 `LANPIPE_DISABLE_HW_ACCEL`：所有桌面平台通用的临时强制开关，无需修改配置。
pub fn env_disables_hardware_acceleration() -> bool {
    crate::env_flag("LANPIPE_DISABLE_HW_ACCEL")
}

/// 当前进程生效的「禁用硬件加速」：环境变量优先，其次配置项（默认 false，即硬件加速开启）。
pub fn hardware_acceleration_disabled(config: &AppConfig) -> bool {
    env_disables_hardware_acceleration() || config.disable_hardware_acceleration
}

/// 运行期查询当前生效的「禁用硬件加速」（诊断页、材质切换等命令使用）。
pub fn current_hardware_acceleration_disabled(app: &AppHandle) -> bool {
    app.try_state::<SettingsState>()
        .and_then(|state| {
            state
                .config
                .lock()
                .ok()
                .map(|config| hardware_acceleration_disabled(&config))
        })
        .unwrap_or_else(env_disables_hardware_acceleration)
}

/// 启动早期（创建 WebView/窗口之前）预读配置里的「禁用硬件加速」。
///
/// Linux 需要在 GTK/WebKit 初始化前设置环境变量，此时 Tauri 状态尚未建立，因此按 `bootstrap`
/// 相同的候选路径顺序只读探测：配置目录（`XDG_CONFIG_HOME`/`~/.config`）下的 `LanPipe[-实例]` →
/// 可执行文件同目录 `config.json`。文件缺失或解析失败时返回 `false`（保持硬件加速默认开启）；
/// 环境变量仍然优先。Windows/macOS/Android 不需要提前预读。
pub fn peek_disable_hardware_acceleration(instance: Option<&str>) -> bool {
    if env_disables_hardware_acceleration() {
        return true;
    }
    #[cfg(target_os = "linux")]
    {
        let folder = match instance {
            Some(name) if !name.is_empty() => format!("LanPipe-{name}"),
            _ => "LanPipe".to_string(),
        };
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Some(dir) = std::env::var_os("XDG_CONFIG_HOME").filter(|value| !value.is_empty()) {
            candidates.push(PathBuf::from(dir).join(&folder).join("config.json"));
        } else if let Some(home) = std::env::var_os("HOME").filter(|value| !value.is_empty()) {
            candidates.push(
                PathBuf::from(home)
                    .join(".config")
                    .join(&folder)
                    .join("config.json"),
            );
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                candidates.push(dir.join("config.json"));
            }
        }
        for path in candidates {
            if let Ok(text) = fs::read_to_string(&path) {
                return serde_json::from_str::<AppConfig>(&text)
                    .map(|config| config.disable_hardware_acceleration)
                    .unwrap_or(false);
            }
        }
        false
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = instance;
        false
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppConfig {
    pub config_version: u32,
    pub device_id: String,
    pub display_name: String,
    pub download_dir: String,
    pub listen: ListenConfig,
    pub transfer: TransferConfig,
    pub network: NetworkConfig,
    pub recent_peers: Vec<PeerEntry>,
    pub theme: String,
    pub language: String,
    /// 禁用硬件加速（默认 false：开启硬件加速）。修改后桌面端重启生效；Android 立即生效。
    pub disable_hardware_acceleration: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            config_version: CONFIG_VERSION,
            device_id: uuid::Uuid::new_v4().to_string(),
            display_name: default_display_name(),
            download_dir: String::new(),
            listen: ListenConfig::default(),
            transfer: TransferConfig::default(),
            network: NetworkConfig::default(),
            recent_peers: Vec::new(),
            theme: "system".to_string(),
            language: "zh-CN".to_string(),
            disable_hardware_acceleration: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ListenConfig {
    pub udp: u16,
    pub tcp: u16,
}

impl Default for ListenConfig {
    fn default() -> Self {
        Self {
            udp: DEFAULT_UDP_PORT,
            tcp: DEFAULT_TCP_PORT,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CompressMode {
    #[default]
    Off,
    Auto,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TransferConfig {
    pub streams: u8,
    pub compress: CompressMode,
}

impl Default for TransferConfig {
    fn default() -> Self {
        Self {
            streams: 4,
            compress: CompressMode::Off,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NetworkConfig {
    pub interface: Option<String>,
    pub discovery: bool,
    pub subnet_scan: bool,
}

impl Default for NetworkConfig {
    fn default() -> Self {
        Self {
            interface: None,
            discovery: true,
            subnet_scan: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerEntry {
    pub addr: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StagedSummary {
    pub files: u64,
    pub bytes: u64,
}

#[derive(Default)]
pub struct SettingsState {
    config: Mutex<AppConfig>,
    path: Mutex<Option<PathBuf>>,
}

impl SettingsState {
    /// 当前生效的配置文件路径（诊断页展示用）。
    pub fn path_string(&self) -> Option<String> {
        self.path
            .lock()
            .ok()
            .and_then(|guard| guard.as_ref().map(|path| path.to_string_lossy().to_string()))
    }
}

/// 应用启动时加载配置。优先 `%APPDATA%\LanPipe[-实例]\config.json`；
/// 该位置不可写时（便携模式、受限权限）回退到 exe 同目录的 `config.json`。
/// 损坏的配置会备份为 `config.json.bad` 并回退默认值。
///
/// `instance` 用于同机多实例自测：配置目录加后缀，默认端口整体偏移 `port_offset`。
pub fn bootstrap(
    app: &AppHandle,
    instance: Option<&str>,
    port_offset: u16,
) -> Result<(), String> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    let folder = match instance {
        Some(name) if !name.is_empty() => format!("LanPipe-{name}"),
        _ => "LanPipe".to_string(),
    };
    if let Ok(dir) = app.path().config_dir() {
        candidates.push(dir.join(folder).join("config.json"));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("config.json"));
        }
    }

    let mut last_err = String::from("找不到可写的配置目录");
    for path in candidates {
        match init_config(app, &path, port_offset) {
            Ok(config) => {
                let state = app.state::<SettingsState>();
                if let Ok(mut slot) = state.config.lock() {
                    *slot = config;
                }
                if let Ok(mut slot) = state.path.lock() {
                    *slot = Some(path);
                }
                return Ok(());
            }
            Err(err) => last_err = format!("{path:?}: {err}"),
        }
    }
    Err(last_err)
}

fn init_config(app: &AppHandle, path: &Path, port_offset: u16) -> Result<AppConfig, String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|err| format!("创建配置目录失败: {err}"))?;
    }

    let mut fresh = false;
    let mut config = match fs::read_to_string(path) {
        Ok(text) => match serde_json::from_str::<AppConfig>(&text) {
            Ok(cfg) => cfg,
            Err(err) => {
                eprintln!("[lanpipe] config.json 解析失败，回退默认值: {err}");
                let _ = fs::rename(path, path.with_extension("json.bad"));
                fresh = true;
                AppConfig::default()
            }
        },
        Err(_) => {
            fresh = true;
            AppConfig::default()
        }
    };
    if fresh && port_offset > 0 {
        // 只在首次生成配置时偏移 TCP：UDP 发现端口必须与其它实例一致，否则互相收不到公告；
        // 对已存在配置反复加偏移会让端口每次启动都漂移（53321 → 53331 → …）。
        config.listen.tcp = config.listen.tcp.saturating_add(port_offset);
    }

    if config.download_dir.trim().is_empty() {
        config.download_dir = default_download_dir(app)?;
    }
    normalize(&mut config);
    write_atomic(path, &config)?;
    Ok(config)
}

fn default_download_dir(app: &AppHandle) -> Result<String, String> {
    if let Ok(downloads) = app.path().download_dir() {
        return Ok(downloads.join("LanPipe").to_string_lossy().to_string());
    }
    // 部分 Linux 环境（没有 XDG 用户目录、以 root 运行等）拿不到系统下载目录，
    // 退回 $HOME/Downloads（不存在则 $HOME），避免首次启动因配置失败无法工作。
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let base = std::path::PathBuf::from(home);
        let dir = if base.join("Downloads").is_dir() {
            base.join("Downloads")
        } else {
            base
        };
        return Ok(dir.join("LanPipe").to_string_lossy().to_string());
    }
    Err("获取下载目录失败: 没有可用的用户目录".into())
}

fn normalize(config: &mut AppConfig) {
    config.config_version = CONFIG_VERSION;
    config.display_name = config.display_name.trim().to_string();
    if is_legacy_placeholder(&config.display_name) {
        config.display_name = default_display_name();
    }
    if config.display_name.chars().count() > 64 {
        config.display_name = config.display_name.chars().take(64).collect();
    }
    if config.device_id.trim().is_empty() {
        config.device_id = uuid::Uuid::new_v4().to_string();
    }
    config.listen.udp = config.listen.udp.clamp(1024, 65535);
    config.listen.tcp = config.listen.tcp.clamp(1024, 65535);
    config.transfer.streams = config.transfer.streams.clamp(1, 8);
    if config.network.interface.as_deref().map(str::trim) == Some("") {
        config.network.interface = None;
    }
    if config.theme.trim().is_empty() {
        config.theme = "system".to_string();
    }
    if config.language.trim().is_empty() {
        config.language = "zh-CN".to_string();
    }
    config.recent_peers.truncate(5);
}

fn write_atomic(path: &Path, config: &AppConfig) -> Result<(), String> {
    let tmp = path.with_extension("json.tmp");
    let text =
        serde_json::to_string_pretty(config).map_err(|err| format!("序列化配置失败: {err}"))?;
    fs::write(&tmp, text.as_bytes()).map_err(|err| format!("写入临时配置失败: {err}"))?;
    fs::rename(&tmp, path).map_err(|err| format!("替换配置文件失败: {err}"))?;
    Ok(())
}

fn persist(state: &SettingsState, config: &AppConfig) -> Result<(), String> {
    let path = state
        .path
        .lock()
        .map_err(|_| "配置路径锁失败".to_string())?
        .clone()
        .ok_or_else(|| "配置尚未初始化".to_string())?;
    write_atomic(&path, config)
}

fn ensure_writable_dir(path: &str) -> Result<(), String> {
    let dir = PathBuf::from(path.trim());
    if dir.as_os_str().is_empty() {
        return Err("保存目录不能为空".to_string());
    }
    fs::create_dir_all(&dir).map_err(|err| format!("无法创建目录: {err}"))?;
    let probe = dir.join(".lanpipe-write-test");
    fs::write(&probe, b"ok").map_err(|err| format!("目录不可写: {err}"))?;
    let _ = fs::remove_file(&probe);
    Ok(())
}

#[tauri::command]
pub fn get_settings(state: State<'_, SettingsState>) -> Result<AppConfig, String> {
    state
        .config
        .lock()
        .map(|config| config.clone())
        .map_err(|_| "读取配置失败".to_string())
}

#[tauri::command]
pub fn save_settings(
    config: AppConfig,
    state: State<'_, SettingsState>,
) -> Result<AppConfig, String> {
    let mut next = config;
    normalize(&mut next);
    ensure_writable_dir(&next.download_dir)?;
    persist(&state, &next)?;
    *state
        .config
        .lock()
        .map_err(|_| "写入配置失败".to_string())? = next.clone();
    Ok(next)
}

#[tauri::command]
pub fn reset_device_id(state: State<'_, SettingsState>) -> Result<AppConfig, String> {
    let mut next = state
        .config
        .lock()
        .map_err(|_| "读取配置失败".to_string())?
        .clone();
    next.device_id = uuid::Uuid::new_v4().to_string();
    persist(&state, &next)?;
    *state
        .config
        .lock()
        .map_err(|_| "写入配置失败".to_string())? = next.clone();
    Ok(next)
}

#[tauri::command]
pub fn config_location(state: State<'_, SettingsState>) -> Option<String> {
    state
        .path
        .lock()
        .ok()
        .and_then(|path| path.clone())
        .map(|path| path.to_string_lossy().to_string())
}

#[tauri::command]
pub fn check_download_dir(path: String) -> Result<String, String> {
    ensure_writable_dir(&path)?;
    Ok(path)
}

/// 默认接收目录（系统下载目录/LanPipe；Android 为应用专属目录）。
#[tauri::command]
pub fn default_download_dir_path(app: AppHandle) -> Result<String, String> {
    default_download_dir(&app)
}

/// 读取上一次接收会话的记录（接收目录 + 相对文件列表）。
fn last_receive_manifest() -> Option<(PathBuf, Vec<String>)> {
    let state = lanpipe_net::journal::default_state_dir();
    let raw = fs::read(state.join("last-receive.json")).ok()?;
    let value: serde_json::Value = serde_json::from_slice(&raw).ok()?;
    let root = PathBuf::from(value.get("root")?.as_str()?);
    let files = value
        .get("files")?
        .as_array()?
        .iter()
        .filter_map(|item| item.as_str().map(str::to_string))
        .collect::<Vec<_>>();
    Some((root, files))
}

/// 上一次接收目录（用于 Android「保存到下载」）；没有记录时回退到扫描下载目录。
#[tauri::command]
pub fn latest_received_dir(app: AppHandle) -> Result<Option<String>, String> {
    if let Some((root, files)) = last_receive_manifest() {
        if root.is_dir() && !files.is_empty() {
            return Ok(Some(root.to_string_lossy().into_owned()));
        }
    }
    latest_received_dir_by_mtime(&app)
}

/// 上一次接收的文件（绝对路径），只导出这批文件而不是整个接收目录。
#[tauri::command]
pub fn latest_received_files(app: AppHandle) -> Result<Vec<String>, String> {
    let Some((root, files)) = last_receive_manifest() else {
        return Ok(Vec::new());
    };
    let _ = app;
    Ok(files
        .into_iter()
        .map(|rel| root.join(rel).to_string_lossy().into_owned())
        .filter(|path| PathBuf::from(path).is_file())
        .collect())
}

fn latest_received_dir_by_mtime(app: &AppHandle) -> Result<Option<String>, String> {
    let cfg = snapshot(app)?;
    let root = PathBuf::from(&cfg.download_dir);
    let entries = match fs::read_dir(&root) {
        Ok(v) => v,
        Err(_) => return Ok(None),
    };
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        let mtime = meta.modified().unwrap_or(std::time::SystemTime::UNIX_EPOCH);
        if best.as_ref().map(|(t, _)| mtime > *t).unwrap_or(true) {
            best = Some((mtime, path));
        }
    }
    Ok(best.map(|(_, p)| p.to_string_lossy().into_owned()))
}

#[tauri::command]
pub async fn summarize_paths(paths: Vec<String>) -> Result<StagedSummary, String> {
    // 大目录（数万文件）遍历耗时可达数秒；放到阻塞线程池，避免占住 Tauri 主线程导致界面无响应。
    tauri::async_runtime::spawn_blocking(move || summarize_paths_blocking(paths))
        .await
        .map_err(|e| format!("统计失败: {e}"))?
}

fn summarize_paths_blocking(paths: Vec<String>) -> Result<StagedSummary, String> {
    let mut summary = StagedSummary { files: 0, bytes: 0 };
    for raw in paths {
        let path = PathBuf::from(raw);
        let meta =
            fs::symlink_metadata(&path).map_err(|err| format!("无法读取 {path:?}: {err}"))?;
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            for entry in WalkDir::new(&path).follow_links(false) {
                let entry = entry.map_err(|err| format!("遍历失败: {err}"))?;
                let file_type = entry.file_type();
                if file_type.is_dir() || file_type.is_symlink() {
                    continue;
                }
                summary.files += 1;
                summary.bytes += entry.metadata().map(|m| m.len()).unwrap_or(0);
            }
        } else {
            summary.files += 1;
            summary.bytes += meta.len();
        }
    }
    Ok(summary)
}


/// 供网络层读取当前配置快照。
pub fn snapshot(app: &AppHandle) -> Result<AppConfig, String> {
    let state = app.state::<SettingsState>();
    state
        .config
        .lock()
        .map(|guard| guard.clone())
        .map_err(|_| "配置锁已中毒".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_device_name_normalizes_host_and_domain() {
        assert_eq!(
            clean_device_name("denial-pad.local\n").as_deref(),
            Some("denial-pad")
        );
        assert_eq!(
            clean_device_name("  \"Tablet-01\"  ").as_deref(),
            Some("Tablet-01")
        );
        assert_eq!(
            clean_device_name("my.host.example.com").as_deref(),
            Some("my")
        );
        assert_eq!(clean_device_name("").as_deref(), None);
        assert_eq!(clean_device_name("   ").as_deref(), None);
        assert_eq!(clean_device_name("localhost").as_deref(), None);
        assert_eq!(clean_device_name("LocalHost.localdomain").as_deref(), None);
        let long = "a".repeat(80);
        assert_eq!(
            clean_device_name(&long).map(|name| name.chars().count()),
            Some(64)
        );
    }

    #[test]
    fn legacy_placeholder_migration_depends_on_platform() {
        assert!(is_legacy_placeholder(""));
        assert!(is_legacy_placeholder("未知设备"));
        assert!(!is_legacy_placeholder("My-PC"));
        #[cfg(all(unix, not(target_os = "android")))]
        assert!(is_legacy_placeholder("LanPipe-Device"));
        #[cfg(not(all(unix, not(target_os = "android"))))]
        assert!(!is_legacy_placeholder("LanPipe-Device"));
    }

    #[test]
    fn normalize_keeps_user_named_device() {
        let mut config = AppConfig::default();
        config.display_name = "  My Studio PC  ".to_string();
        normalize(&mut config);
        assert_eq!(config.display_name, "My Studio PC");
    }

    #[test]
    fn normalize_replaces_unknown_device_placeholder() {
        let mut config = AppConfig::default();
        config.display_name = "未知设备".to_string();
        normalize(&mut config);
        assert_ne!(config.display_name, "未知设备");
        assert!(!config.display_name.is_empty());
    }

    #[cfg(all(unix, not(target_os = "android")))]
    #[test]
    fn normalize_migrates_linux_placeholder_to_detected_name() {
        let mut config = AppConfig::default();
        config.display_name = "LanPipe-Device".to_string();
        normalize(&mut config);
        assert_ne!(config.display_name, "LanPipe-Device");
        assert!(!config.display_name.is_empty());
        assert!(config.display_name.chars().count() <= 64);
    }

    #[test]
    fn default_display_name_is_usable() {
        let name = default_display_name();
        assert!(!name.is_empty());
        assert!(name.chars().count() <= 64);
        assert_ne!(name, "localhost");
    }

    #[cfg(all(unix, not(target_os = "android")))]
    #[test]
    fn unix_default_prefers_system_hostname() {
        // 宿主通常提供 /proc 主机名；没有时跳过（会回退用户名/占位）。
        if let Ok(text) = fs::read_to_string("/proc/sys/kernel/hostname") {
            if let Some(expected) = clean_device_name(&text) {
                assert_eq!(default_display_name(), expected);
            }
        }
    }

    #[test]
    fn hardware_acceleration_defaults_to_enabled() {
        let config = AppConfig::default();
        assert!(!config.disable_hardware_acceleration);
        assert!(!hardware_acceleration_disabled(&config));
    }

    #[test]
    fn hardware_acceleration_flag_round_trips_camel_case() {
        let mut config = AppConfig::default();
        config.disable_hardware_acceleration = true;
        let text = serde_json::to_string(&config).unwrap();
        assert!(text.contains("\"disableHardwareAcceleration\":true"));
        let parsed: AppConfig = serde_json::from_str(&text).unwrap();
        assert!(parsed.disable_hardware_acceleration);
        // 旧版本配置缺少该字段时必须回退默认值（开启硬件加速）。
        let legacy = r#"{"displayName":"Old-PC"}"#;
        let parsed: AppConfig = serde_json::from_str(legacy).unwrap();
        assert!(!parsed.disable_hardware_acceleration);
    }
}
