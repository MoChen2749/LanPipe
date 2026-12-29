import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export interface AppConfig {
  configVersion: number;
  deviceId: string;
  displayName: string;
  downloadDir: string;
  listen: { udp: number; tcp: number };
  transfer: { streams: number; compress: "off" | "auto" };
  network: { interface: string | null; discovery: boolean; subnetScan: boolean };
  recentPeers: { addr: string; name: string }[];
  theme: string;
  language: string;
  /** 禁用硬件加速（默认 false：开启硬件加速）。桌面端保存后重启生效，Android 立即生效。 */
  disableHardwareAcceleration: boolean;
  /** 运行期补充：本机短 ID（由 local_info 填充，不落盘） */
  shortId?: string;
}

export interface PeerView {
  id: string;
  name: string;
  addr: string;
  shortId: string;
}

export interface LocalInfo {
  id: string;
  name: string;
  udpPort: number;
  tcpPort: number;
  downloadDir: string;
  shortId?: string;
  ipv4?: string[];
}

export interface PathSummary {
  files: number;
  bytes: number;
}

/** Android 导入进度（扫描 / 拷贝 / 校验）；桌面端恒为 inactive。 */
export interface PickProgress {
  active: boolean;
  phase: "scan" | "copy" | "verify" | "done" | "error" | "";
  files: number;
  totalFiles: number;
  bytes: number;
  totalBytes: number;
  message: string;
}

export type TransferEvent =
  | {
      kind: "incoming";
      sessionId: string;
      rootName: string;
      files: number;
      bytes: number;
      peerName: string;
    }
  | {
      kind: "receiveProgress";
      sessionId: string;
      filesDone: number;
      filesTotal: number;
      bytesDone: number;
      bytesTotal: number;
    }
  | { kind: "fileReceived"; sessionId: string; path: string; size: number }
  | {
      kind: "fileProgress";
      sessionId: string;
      direction: "send" | "receive";
      path: string;
      done: number;
      size: number;
    }
  | {
      kind: "received";
      sessionId: string;
      files: number;
      bytes: number;
      elapsedMs: number;
      root: string;
    }
  | {
      kind: "sendProgress";
      sessionId: string;
      filesDone: number;
      filesTotal: number;
      bytesDone: number;
      bytesTotal: number;
    }
  | { kind: "sent"; sessionId: string; files: number; bytes: number; elapsedMs: number }
  | { kind: "failed"; sessionId: string | null; message: string }
  | {
      kind: "cancelled";
      sessionId: string;
      direction: "send" | "receive";
      filesDone: number;
      bytesDone: number;
    };

export const api = {
  getSettings: () => invoke<AppConfig>("get_settings"),
  saveSettings: (config: AppConfig) => invoke<void>("save_settings", { config }),
  resetDeviceId: () => invoke<string>("reset_device_id"),
  configLocation: () => invoke<string | null>("config_location"),
  checkDownloadDir: (dir: string) => invoke<string>("check_download_dir", { path: dir }),
  summarizePaths: (paths: string[]) => invoke<PathSummary>("summarize_paths", { paths }),
  listPeers: () => invoke<PeerView[]>("list_peers"),
  announceNow: () => invoke<void>("announce_now"),
  discoveryDiag: () =>
    invoke<{
      running: boolean;
      udpPort: number;
      rxPackets: number;
      rxParsed: number;
      announceRounds: number;
      txErrors: number;
      peerCount: number;
      localAddrs: string[];
      wifiIface: string | null;
    }>("discovery_diag"),
  localInfo: () => invoke<LocalInfo>("local_info"),
  restartNet: () => invoke<void>("restart_net"),
  startSend: (target: string, paths: string[], streams?: number) =>
    invoke<string>("start_send", { target, paths, streams }),
  /** 停止当前发送（后端回 cancelled 事件）。 */
  stopSend: () => invoke<void>("stop_send"),
  /** 停止当前接收（后端回 cancelled 事件）。 */
  stopReceive: () => invoke<void>("stop_receive"),
  scanLastOctet: (octet: number, port?: number) =>
    invoke<PeerView[]>("scan_last_octet", { octet, port }),
  revealPath: (path: string) => invoke<void>("reveal_path", { path }),
  /** Android：SAF 多选文件，可直读时零拷贝，否则原生侧后台拷到应用缓存后返回本地绝对路径。 */
  androidPickFiles: () => invoke<string[]>("android_pick_files"),
  /** Android：取走系统分享进来的文件（已拷到缓存，取走即清空）。 */
  androidTakeSharedPaths: () => invoke<string[]>("android_take_shared_paths"),
  /** Android：SAF 选择目录，可直读时零拷贝返回原始目录，否则后台拷贝/校验后返回本地绝对路径。 */
  androidPickFolder: () => invoke<string[]>("android_pick_folder"),
  /** Android：读取目录/文件导入进度（轮询）。 */
  androidPickProgress: () => invoke<PickProgress>("android_pick_progress"),
  /** 默认接收目录（Android 为应用专属目录）。 */
  defaultDownloadDir: () => invoke<string>("default_download_dir_path"),
  /** 下载目录里最近一次接收的根目录（没有则为 null）。 */
  latestReceivedDir: () => invoke<string | null>("latest_received_dir"),
  /** Android：用 SAF 选择「保存到」的文件夹，返回持久化的 tree uri。 */
  androidPickReceiveTree: () => invoke<{ uri: string }>("android_pick_receive_tree"),
  /** 上一次接收的文件（相对接收目录的路径）。 */
  latestReceivedFiles: () => invoke<string[]>("latest_received_files"),
  /** Android：把上一次接收的文件导出到下载（MediaStore/旧版路径）或 SAF 文件夹。 */
  androidExportReceived: (
    src: string,
    mode: "downloads" | "legacy" | "tree",
    treeUri: string | null,
    files: string[],
  ) =>
    invoke<{ files: number; bytes: number; dest: string }>("android_export_received", {
      src,
      mode,
      treeUri,
      files,
    }),
  /** Android：是否持有「所有文件访问」权限（公共下载目录需要）。 */
  /** Android 存储能力：granted=已授权，supported=系统是否支持（Android 11+）。 */
  androidAllFilesAccess: () =>
    invoke<{ granted: boolean; supported: boolean; legacy: boolean; sdk: number }>(
      "android_all_files_access",
    ),
  /** Android：打开系统「所有文件访问」授权页。 */
  androidRequestAllFilesAccess: () => invoke<void>("android_request_all_files_access"),
  /** Android：公共下载目录（/storage/emulated/0/Download/LanPipe）。 */
  androidPublicDownloadDir: () => invoke<string>("android_public_download_dir"),
  /** Android：系统设备名（设置 → 关于本机 里的手机名称）。 */
  androidDeviceName: () =>
    invoke<{ name: string; source: string; sdk: number; manufacturer: string; model: string }>(
      "android_device_name",
    ),
  /** Android：本地网络访问权限状态（granted/denied/not_required/unknown）。 */
  androidLocalNetworkStatus: () => invoke<string>("android_local_network_status"),
  /** Android：应用「禁用硬件加速」（切换 WebView 图层类型，立即生效）。 */
  androidSetHardwareAcceleration: (enabled: boolean) =>
    invoke<void>("android_set_hardware_acceleration", { enabled }),
  backdropInfo: () => invoke<string>("backdrop_info"),
  backdropApply: (mode: string) => invoke<string>("backdrop_apply", { mode }),
  windowShadow: () => invoke<boolean>("window_shadow"),
  checkUpdate: () =>
    invoke<{ version: string; notes?: string | null; date?: string | null } | null>("check_update"),
  diagnostics: () => invoke<any>("diagnostics"),
  firewallStatus: () => invoke<boolean>("firewall_status"),
  autostartEnabled: () => invoke<boolean>("autostart_enabled"),
  autostartSet: (enabled: boolean) => invoke<void>("autostart_set", { enabled }),
  firewallAllow: () => invoke<boolean>("firewall_allow"),
  firewallElevated: () => invoke<boolean>("firewall_elevated"),
};

export const events = {
  peers: (handler: (peers: PeerView[]) => void): Promise<UnlistenFn> =>
    listen<PeerView[]>("peers:update", (event) => handler(event.payload)),
  transfer: (handler: (event: TransferEvent) => void): Promise<UnlistenFn> =>
    listen<TransferEvent>("transfer:event", (event) => handler(event.payload)),
};
