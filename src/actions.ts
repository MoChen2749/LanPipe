import { open } from "@tauri-apps/plugin-dialog";
import { api, type AppConfig, type PeerView } from "./api/tauri";
import {
  applyTransferEvent,
  getState,
  notify,
  setConfigPath,
  setLocal,
  setPeers,
  setSettings,
  setStaged,
  setTransfer,
  type StagedEntrySize,
} from "./state/store";
import { t } from "./i18n";
import { isAndroid } from "./platform";
import { baseName } from "./ui/format";
import { actionSheet } from "./ui/sheet";

let toastHandler: (text: string) => void = () => undefined;

export function setToastHandler(fn: (text: string) => void): void {
  toastHandler = fn;
}

export function toast(text: string): void {
  toastHandler(text);
}

export async function loadBootstrap(): Promise<void> {
  const [settings, local, configPath] = await Promise.all([
    api.getSettings(),
    api.localInfo(),
    api.configLocation().catch(() => null),
  ]);
  setSettings(settings);
  setLocal(local);
  setConfigPath(configPath);
  if (isAndroid) await adoptAndroidDeviceName(settings);
  // Android：WebView 图层类型要按配置在启动时应用一次（默认开启，仅分配置为禁用时切换软件渲染）。
  if (isAndroid) {
    const latest = getState().settings ?? settings;
    void api
      .androidSetHardwareAcceleration(!latest.disableHardwareAcceleration)
      .catch(() => undefined);
  }
  await refreshPeers();
}

/**
 * Android 默认显示名：优先取手机「设置 → 关于本机」里的设备名（用户可改），
 * 桌面端仍用 COMPUTERNAME。仅在当前名称还是兜底默认值时才覆盖，避免覆盖用户自定义名。
 */
async function adoptAndroidDeviceName(settings: AppConfig): Promise<void> {
  const current = settings.displayName.trim();
  if (current && current !== "LanPipe-Device" && current !== "lanpipe-device") return;
  try {
    const info = await api.androidDeviceName();
    const name = info.name.trim();
    if (!name) return;
    await api.saveSettings({ ...settings, displayName: name });
    const latest = getState().settings;
    if (latest) setSettings({ ...latest, displayName: name });
    const local = getState().local;
    if (local) setLocal({ ...local, name });
    await api.restartNet();
  } catch {
    // 取不到设备名时保持默认，不阻塞启动
  }
}

export async function refreshPeers(): Promise<void> {
  try {
    setPeers(await api.listPeers());
  } catch {
    /* 发现服务重启期间忽略 */
  }
}

/// 「刷新设备」：立刻广播一次公告，并在超时窗口内轮询设备列表。
/// 返回窗口内是否出现了新设备。
export async function refreshPeersNow(timeoutMs = 2600): Promise<boolean> {
  const before = getState().peers.length;
  try {
    await api.announceNow();
  } catch {
    /* 发现服务未就绪时仍走下面的轮询 */
  }
  const deadline = Date.now() + timeoutMs;
  let seen = false;
  while (Date.now() < deadline) {
    await new Promise((resolve) => setTimeout(resolve, 400));
    await refreshPeers();
    if (getState().peers.length > before) {
      seen = true;
      break;
    }
  }
  return seen;
}

export function handleTransferEvent(event: Parameters<typeof applyTransferEvent>[0]): void {
  applyTransferEvent(event);
}

export async function stagePaths(paths: string[]): Promise<void> {
  const incoming = paths.filter(Boolean);
  if (incoming.length === 0) return;
  const prev = getState();
  const merged = [...new Set([...prev.staged, ...incoming])];
  // 只统计新增（或被重新选择）的条目：已有条目的统计结果直接复用，避免大目录被反复遍历。
  const targets = merged.filter((p) => incoming.includes(p) || !prev.stagedDetail[p]);
  try {
    // 每个顶层条目单独统计：逐文件进度需要「该条目总字节数」作分母
    const detail: Record<string, StagedEntrySize> = {};
    for (const p of merged) {
      const cached = prev.stagedDetail[p];
      if (cached && !incoming.includes(p)) detail[p] = cached;
    }
    await Promise.all(
      targets.map(async (path) => {
        try {
          detail[path] = await api.summarizePaths([path]);
        } catch {
          /* 统计失败时退回整体汇总 */
        }
      }),
    );
    let files = 0;
    let bytes = 0;
    let missing = false;
    for (const p of merged) {
      const own = detail[p];
      if (own) {
        files += own.files;
        bytes += own.bytes;
      } else {
        missing = true;
      }
    }
    let summary: { files: number; bytes: number } = { files, bytes };
    if (missing) {
      try {
        summary = await api.summarizePaths(merged);
      } catch {
        /* 保留部分汇总 */
      }
    }
    setStaged(merged, summary, detail);
  } catch (err) {
    toast(String(err));
  }
}

export function clearStaged(): void {
  setStaged([], null);
}

export function removeStaged(path: string): void {
  const next = getState().staged.filter((p) => p !== path);
  if (next.length === 0) {
    setStaged([], null);
    return;
  }
  const detail = { ...getState().stagedDetail };
  delete detail[path];
  void api.summarizePaths(next).then((summary) => setStaged(next, summary, detail));
}

/**
 * Android 导入进度提示：选择文件/文件夹后轮询原生导入进度（扫描/拷贝/校验），
 * 用 Toast 持续显示；大目录拷贝在后台线程执行，界面保持可响应。
 */
function startImportProgress(): () => void {
  let stopped = false;
  let timer = 0;
  const tick = async () => {
    if (stopped) return;
    try {
      const p = await api.androidPickProgress();
      if (stopped) return;
      if (p.active) {
        if (p.phase === "scan") {
          toast(t("send.import.scan", { files: String(p.files) }));
        } else if (p.phase === "copy") {
          const total = Math.max(p.totalFiles, p.files);
          const percent = total > 0 ? Math.min(100, Math.round((p.files / total) * 100)) : 0;
          toast(
            t("send.import.copy", {
              percent: String(percent),
              files: String(p.files),
              total: String(total),
            }),
          );
        } else if (p.phase === "verify") {
          toast(t("send.import.verify"));
        }
      }
    } catch {
      /* 进度查询失败不影响导入本身 */
    }
    if (!stopped) timer = window.setTimeout(tick, 300);
  };
  timer = window.setTimeout(tick, 300);
  return () => {
    stopped = true;
    window.clearTimeout(timer);
  };
}

export async function pickFiles(): Promise<void> {
  if (isAndroid) {
    const stopProgress = startImportProgress();
    try {
      const paths = await api.androidPickFiles();
      if (paths.length > 0) await stagePaths(paths);
      return;
    } catch (err) {
      // 原生选择器失败时不要静默回退到桌面插件（Android 上不可用，表现为「点了没反应」）
      // 仅开发构建输出细节；release 保留 toast 里的用户可见错误。
      if (import.meta.env.DEV) console.warn("[lanpipe] android_pick_files failed", err);
      toast(String(err));
      return;
    } finally {
      stopProgress();
    }
  }
  const picked = await open({ multiple: true, directory: false });
  if (!picked) return;
  await stagePaths(Array.isArray(picked) ? picked : [picked]);
}

export async function pickFolder(): Promise<void> {
  if (isAndroid) {
    const stopProgress = startImportProgress();
    try {
      const paths = await api.androidPickFolder();
      if (paths.length > 0) await stagePaths(paths);
      return;
    } catch (err) {
      if (import.meta.env.DEV) console.warn("[lanpipe] android_pick_folder failed", err);
      toast(String(err));
      return;
    } finally {
      stopProgress();
    }
  }
  const picked = await open({ multiple: false, directory: true });
  if (!picked) return;
  await stagePaths(Array.isArray(picked) ? picked : [picked]);
}

/** 发送开始时先用暂存统计填总量，避免进度事件到达前显示 0/0。 */
function stagedTotals(state: ReturnType<typeof getState>): { files: number; bytes: number } {
  let files = 0;
  let bytes = 0;
  for (const path of state.staged) {
    const detail = state.stagedDetail[path];
    if (detail) {
      files += detail.files;
      bytes += detail.bytes;
    }
  }
  if (files === 0 && state.stagedSummary) {
    files = state.stagedSummary.files;
    bytes = state.stagedSummary.bytes;
  }
  return { files, bytes };
}
export async function sendTo(peer: PeerView): Promise<void> {
  const state = getState();
  if (state.staged.length === 0) {
    toast(t("toast.needContent"));
    return;
  }
  const name = peer.name || peer.shortId;
  const totals = stagedTotals(state);
  try {
    await api.startSend(peer.addr, state.staged, state.settings?.transfer.streams);
  } catch (err) {
    // 连接/握手失败时不要切到传输视图，直接提示原因，页面保持原样。
    toast(t("toast.sendFailed", { message: String(err) }));
    return;
  }
  setTransfer({
    direction: "send",
    sessionId: `send-${Date.now()}`,
    peerName: name,
    rootName: state.staged.map((p) => baseName(p)).join("、"),
    filesDone: 0,
    filesTotal: totals.files,
    bytesDone: 0,
    bytesTotal: totals.bytes,
    startedAt: Date.now(),
    updatedAt: Date.now(),
    speed: 0,
    state: "active",
    files: {},
  });
  toast(t("toast.sendStarted"));
}

export async function sendToAddr(addr: string): Promise<void> {
  const state = getState();
  if (state.staged.length === 0) {
    toast(t("toast.needContent"));
    return;
  }
  const totals = stagedTotals(state);
  try {
    await api.startSend(addr, state.staged, state.settings?.transfer.streams);
  } catch (err) {
    toast(t("toast.sendFailed", { message: String(err) }));
    return;
  }
  setTransfer({
    direction: "send",
    sessionId: `send-${Date.now()}`,
    peerName: addr,
    rootName: state.staged.map((p) => baseName(p)).join("、"),
    filesDone: 0,
    filesTotal: totals.files,
    bytesDone: 0,
    bytesTotal: totals.bytes,
    startedAt: Date.now(),
    updatedAt: Date.now(),
    speed: 0,
    state: "active",
    files: {},
  });
  toast(t("toast.sendStarted"));
}


export async function revealPath(path: string): Promise<void> {
  try {
    await api.revealPath(path);
  } catch (err) {
    toast(String(err));
  }
}

export async function scanOctet(octet: number): Promise<PeerView[]> {
  const tcp = getState().settings?.listen.tcp;
  const found = await api.scanLastOctet(octet, tcp);
  if (found.length > 0) {
    const merged = [...getState().peers];
    for (const peer of found) {
      if (!merged.some((p) => p.addr === peer.addr)) merged.push(peer);
    }
    setPeers(merged);
  }
  return found;
}

export async function saveSettings(patch: {
  displayName: string;
  downloadDir: string;
  udp: number;
  tcp: number;
  streams: number;
  compress: "off" | "auto";
  discovery: boolean;
  theme: string;
  language: string;
  disableHardwareAcceleration: boolean;
}): Promise<void> {
  const current = getState().settings;
  if (!current) return;
  const next = {
    ...current,
    displayName: patch.displayName,
    downloadDir: patch.downloadDir,
    listen: { udp: patch.udp, tcp: patch.tcp },
    transfer: { ...current.transfer, streams: patch.streams, compress: patch.compress },
    network: { ...current.network, discovery: patch.discovery },
    theme: patch.theme,
    language: patch.language,
    disableHardwareAcceleration: patch.disableHardwareAcceleration,
  };
  const hwAccelChanged =
    patch.disableHardwareAcceleration !== current.disableHardwareAcceleration;
  await api.saveSettings(next);
  setSettings(next);
  await api.restartNet();
  await refreshPeers();
  if (hwAccelChanged) {
    if (isAndroid) {
      try {
        await api.androidSetHardwareAcceleration(!next.disableHardwareAcceleration);
        toast(t("toast.savedHwAccel"));
        return;
      } catch {
        /* 原生调用失败时仍按重启生效提示 */
      }
    }
    // 桌面端：Linux 需在 GTK/WebKit 初始化前设置环境变量，Windows 需重建 WebView2，
    // 因此统一提示重启应用后生效。
    toast(t("toast.savedRestart"));
    return;
  }
  toast(t("toast.saved"));
}

export async function resetDeviceId(): Promise<void> {
  const id = await api.resetDeviceId();
  const settings = getState().settings;
  if (settings) setSettings({ ...settings, deviceId: id });
  const local = getState().local;
  if (local) setLocal({ ...local, id });
  toast(t("toast.reset"));
}

export async function chooseDownloadDir(current: string): Promise<string | null> {
  if (isAndroid) return chooseAndroidDownloadDir(current);
  const picked = await open({ multiple: false, directory: true, defaultPath: current });
  if (!picked) return null;
  const dir = Array.isArray(picked) ? picked[0] : picked;
  try {
    await api.checkDownloadDir(dir);
    toast(t("toast.dirOk"));
    return dir;
  } catch (err) {
    toast(String(err));
    return null;
  }
}

/**
 * Android 的接收目录选择。
 *
 * Android 无法像桌面那样打开任意文件系统目录（content:// 与 std::fs 不互通），
 * 这里给出两个可写位置：
 * - 应用专属目录（默认，无需授权）；
 * - 公共下载目录 `Download/LanPipe`（系统文件管理器可见，需要「所有文件访问」权限）。
 */
async function chooseAndroidDownloadDir(current: string): Promise<string | null> {
  const appDir = await api.defaultDownloadDir().catch(() => "");
  const publicDir = await api.androidPublicDownloadDir().catch(() => "");
  return new Promise((resolve) => {
    actionSheet(t("settings.dirSheetTitle"), [
      {
        label: t("settings.dirApp"),
        selected: current === appDir,
        onSelect: () => resolve(appDir || current),
      },
      {
        label: t("settings.dirPublic"),
        selected: current === publicDir,
        onSelect: () => {
          void choosePublicDownloadDir(publicDir).then(resolve);
        },
      },
    ]);
  });
}

async function choosePublicDownloadDir(publicDir: string): Promise<string | null> {
  if (!publicDir) {
    toast(t("toast.dirFail"));
    return null;
  }
  try {
    const access = await api.androidAllFilesAccess();
    if (!access.supported && !access.legacy) {
      // Android 10：分区存储生效，直接路径写公共 Download 被禁止，只能先用应用目录
      toast(t("toast.dirUnsupported"));
      return null;
    }
    if (!access.granted) {
      await api.androidRequestAllFilesAccess();
      toast(t("toast.allFilesNeed"));
      return null;
    }
    await api.checkDownloadDir(publicDir);
    toast(t("toast.dirOk"));
    return publicDir;
  } catch (err) {
    toast(String(err));
    return null;
  }
}

/**
 * Android：把最近一次接收的内容导出到公共位置。
 *
 * - `downloads`：Android 11+ 走 MediaStore（无需权限），Android 9- 走旧版直写（需 WRITE 权限）；
 * - `tree`：SAF 自选文件夹（全版本可用，一次授权持久生效）。
 */
export async function exportReceivedTo(target: "downloads" | "tree"): Promise<void> {
  try {
    const src = await api.latestReceivedDir();
    // 只导出「本次接收」的文件，而不是整个接收目录（目录里可能有用户自己的文件）。
    const files = await api.latestReceivedFiles();
    if (!src || files.length === 0) {
      toast(t("toast.exportEmpty"));
      return;
    }
    if (target === "tree") {
      const picked = await api.androidPickReceiveTree();
      if (!picked?.uri) return;
      toast(t("toast.exporting"));
      const res = await api.androidExportReceived(src, "tree", picked.uri, files);
      toast(t("toast.exportDone", { files: String(res.files), dest: res.dest }));
      return;
    }
    const access = await api.androidAllFilesAccess();
    if (access.legacy) {
      if (!access.granted) {
        await api.androidRequestAllFilesAccess();
        toast(t("toast.allFilesNeed"));
        return;
      }
      toast(t("toast.exporting"));
      const res = await api.androidExportReceived(src, "legacy", null, files);
      toast(t("toast.exportDone", { files: String(res.files), dest: res.dest }));
      return;
    }
    if (access.supported) {
      toast(t("toast.exporting"));
      const res = await api.androidExportReceived(src, "downloads", null, files);
      toast(t("toast.exportDone", { files: String(res.files), dest: res.dest }));
      return;
    }
    toast(t("toast.dirUnsupported"));
  } catch (err) {
    toast(t("toast.exportFailed", { message: String(err) }));
  }
}

export function tick(): void {
  notify();
}
