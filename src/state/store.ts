import type { AppConfig, LocalInfo, PeerView, TransferEvent } from "../api/tauri";

export interface StagedSummary {
  files: number;
  bytes: number;
}

/** 单个暂存条目的总规模（key 为暂存的顶层路径）。 */
export interface StagedEntrySize {
  files: number;
  bytes: number;
}

/** 单个文件的传输进度（key 为后端上报的 path）。 */
export interface FileProgress {
  path: string;
  size: number;
  done: number;
}

export interface TransferView {
  direction: "send" | "receive";
  sessionId: string;
  peerName: string;
  rootName: string;
  filesDone: number;
  filesTotal: number;
  bytesDone: number;
  bytesTotal: number;
  startedAt: number;
  updatedAt: number;
  speed: number;
  state: "active" | "done" | "failed" | "stopped";
  /** 逐文件进度（fileProgress 事件累积）。 */
  files: Record<string, FileProgress>;
  message?: string;
}

export interface HistoryEntry {
  id: string;
  direction: "send" | "receive";
  peerName: string;
  name: string;
  files: number;
  bytes: number;
  ok: boolean;
  time: number;
  message?: string;
}

export interface AppState {
  settings: AppConfig | null;
  local: LocalInfo | null;
  peers: PeerView[];
  staged: string[];
  stagedSummary: StagedSummary | null;
  stagedDetail: Record<string, StagedEntrySize>;
  transfer: TransferView | null;
  history: HistoryEntry[];
  configPath: string | null;
}

type Listener = () => void;

const state: AppState = {
  settings: null,
  local: null,
  peers: [],
  staged: [],
  stagedSummary: null,
  stagedDetail: {},
  transfer: null,
  history: [],
  configPath: null,
};

const listeners = new Set<Listener>();

export function getState(): AppState {
  return state;
}

export function subscribe(fn: Listener): () => void {
  listeners.add(fn);
  return () => listeners.delete(fn);
}

let notifyScheduled = false;

/**
 * 通知订阅者重绘。
 *
 * 传输进度事件是高频的（每 200ms 一次），且一次事件可能连带触发状态变更与本地统计，
 * 这里合并到下一帧统一通知，避免同一帧内重复重建整个视图。
 */
export function notify(): void {
  if (notifyScheduled) return;
  notifyScheduled = true;
  const flush = () => {
    notifyScheduled = false;
    for (const fn of listeners) fn();
  };
  // 窗口被遮挡/最小化时 rAF 会被暂停，单靠它会让界面「看起来卡住」；
  // 用一次性的定时器兜底，保证后台也能刷新（rAF 已触发时 flush 幂等）。
  if (typeof requestAnimationFrame === "function") requestAnimationFrame(flush);
  window.setTimeout(flush, 48);
}

export function setSettings(settings: AppConfig): void {
  state.settings = settings;
  notify();
}

export function setLocal(local: LocalInfo): void {
  state.local = local;
  if (local.shortId && state.settings) state.settings.shortId = local.shortId;
  notify();
}

export function setPeers(peers: PeerView[]): void {
  const same =
    peers.length === state.peers.length &&
    peers.every((peer, index) => {
      const prev = state.peers[index];
      return prev && prev.id === peer.id && prev.addr === peer.addr && prev.name === peer.name;
    });
  if (same) return;
  state.peers = peers;
  notify();
}

export function setStaged(
  paths: string[],
  summary: StagedSummary | null,
  detail: Record<string, StagedEntrySize> = {},
): void {
  state.staged = paths;
  state.stagedSummary = summary;
  state.stagedDetail = detail;
  notify();
}

export function removeStaged(path: string): void {
  state.staged = state.staged.filter((p) => p !== path);
  delete state.stagedDetail[path];
  notify();
}

export function setTransfer(transfer: TransferView | null): void {
  state.transfer = transfer;
  notify();
}

export function setConfigPath(path: string | null): void {
  state.configPath = path;
  notify();
}

export function pushHistory(entry: HistoryEntry): void {
  state.history = [entry, ...state.history].slice(0, 100);
  notify();
}

function inferPeerName(sessionId: string): string {
  const peer = state.peers.find((p) => p.id === sessionId);
  return peer?.name ?? "";
}

/** 把后端传输事件折叠进 UI 状态（进度节流由后端保证）。 */
export function applyTransferEvent(event: TransferEvent): void {
  const now = Date.now();
  switch (event.kind) {
    case "incoming":
      setTransfer({
        direction: "receive",
        sessionId: event.sessionId,
        peerName: event.peerName || inferPeerName(event.sessionId),
        rootName: event.rootName,
        filesDone: 0,
        filesTotal: event.files,
        bytesDone: 0,
        bytesTotal: event.bytes,
        startedAt: now,
        updatedAt: now,
        speed: 0,
        state: "active",
        files: {},
      });
      return;
    case "receiveProgress":
    case "sendProgress": {
      const current = state.transfer;
      const direction = event.kind === "receiveProgress" ? "receive" : "send";
      const isSame =
        current &&
        current.direction === direction &&
        current.sessionId === event.sessionId;
      const deltaBytes = isSame ? event.bytesDone - current.bytesDone : 0;
      const deltaMs = isSame ? now - current.updatedAt : 0;
      const elapsedMs = isSame ? now - (current.startedAt || now) : 0;
      // 瞬时速度在首个采样间隔内不可靠（只有 1~2 个事件时差值为 0），
      // 这里用「瞬时速度 EMA + 本次会话平均速度」兜底，避免早期一直显示 0 B/s。
      const instant = deltaMs > 200 ? (deltaBytes / deltaMs) * 1000 : 0;
      const average = elapsedMs > 400 ? (event.bytesDone / elapsedMs) * 1000 : 0;
      const previous = current?.speed ?? 0;
      const speed =
        instant > 0 ? Math.round(instant * 0.5 + previous * 0.5) : Math.round(average || previous);
      setTransfer({
        direction,
        sessionId: event.sessionId,
        peerName: current?.peerName ?? inferPeerName(event.sessionId),
        rootName: current?.rootName ?? "",
        filesDone: event.filesDone,
        filesTotal: event.filesTotal,
        bytesDone: event.bytesDone,
        bytesTotal: event.bytesTotal,
        startedAt: current?.startedAt ?? now,
        updatedAt: now,
        speed,
        state: "active",
        files: isSame ? current.files : {},
      });
      return;
    }
    case "fileProgress": {
      const current = state.transfer;
      // 视图同一时刻只展示一个传输，按方向归属即可；发送侧的会话 id 在首个
      // sendProgress 事件到达前是前端占位值，不能据此丢弃逐文件事件。
      if (!current || current.direction !== event.direction) return;
      // 逐文件进度是高频补充信息：就地合并后只通知重绘，不动 updatedAt，
      // 以免影响 sendProgress/receiveProgress 的速度估算。
      current.files = {
        ...current.files,
        [event.path]: { path: event.path, size: event.size, done: event.done },
      };
      notify();
      return;
    }
    case "received": {
      const current = state.transfer;
      setTransfer({
        direction: "receive",
        sessionId: event.sessionId,
        peerName: current?.peerName ?? inferPeerName(event.sessionId),
        rootName: current?.rootName ?? event.root,
        filesDone: event.files,
        filesTotal: event.files,
        bytesDone: event.bytes,
        bytesTotal: event.bytes,
        startedAt: current?.startedAt ?? now,
        updatedAt: now,
        speed: current?.speed ?? 0,
        state: "done",
        files: current?.files ?? {},
      });
      pushHistory({
        id: event.sessionId,
        direction: "receive",
        peerName: current?.peerName ?? inferPeerName(event.sessionId),
        name: current?.rootName ?? event.root.split(/[\\/]/).pop() ?? "",
        files: event.files,
        bytes: event.bytes,
        ok: true,
        time: now,
      });
      return;
    }
    case "sent": {
      const current = state.transfer;
      setTransfer({
        direction: "send",
        sessionId: event.sessionId,
        peerName: current?.peerName ?? "",
        rootName: current?.rootName ?? "",
        filesDone: event.files,
        filesTotal: event.files,
        bytesDone: event.bytes,
        bytesTotal: event.bytes,
        startedAt: current?.startedAt ?? now,
        updatedAt: now,
        speed: current?.speed ?? 0,
        state: "done",
        files: current?.files ?? {},
      });
      pushHistory({
        id: event.sessionId,
        direction: "send",
        peerName: current?.peerName ?? "",
        name: current?.rootName ?? "",
        files: event.files,
        bytes: event.bytes,
        ok: true,
        time: now,
      });
      return;
    }
    case "failed": {
      const current = state.transfer;
      setTransfer({
        direction: current?.direction ?? "receive",
        sessionId: event.sessionId ?? "",
        peerName: current?.peerName ?? "",
        rootName: current?.rootName ?? "",
        filesDone: current?.filesDone ?? 0,
        filesTotal: current?.filesTotal ?? 0,
        bytesDone: current?.bytesDone ?? 0,
        bytesTotal: current?.bytesTotal ?? 0,
        startedAt: current?.startedAt ?? now,
        updatedAt: now,
        speed: 0,
        state: "failed",
        files: current?.files ?? {},
        message: event.message,
      });
      pushHistory({
        id: event.sessionId ?? `failed-${now}`,
        direction: current?.direction ?? "receive",
        peerName: current?.peerName ?? "",
        name: current?.rootName ?? "",
        files: current?.filesDone ?? 0,
        bytes: current?.bytesDone ?? 0,
        ok: false,
        time: now,
        message: event.message,
      });
      return;
    }
    case "cancelled": {
      // 用户主动停止：保留已完成的元信息，不写历史记录。
      const current = state.transfer;
      setTransfer({
        direction: event.direction,
        sessionId: event.sessionId,
        peerName: current?.peerName ?? inferPeerName(event.sessionId),
        rootName: current?.rootName ?? "",
        filesDone: event.filesDone,
        filesTotal: current?.filesTotal ?? 0,
        bytesDone: event.bytesDone,
        bytesTotal: current?.bytesTotal ?? 0,
        startedAt: current?.startedAt ?? now,
        updatedAt: now,
        speed: 0,
        state: "stopped",
        files: current?.files ?? {},
      });
      return;
    }
    default:
      return;
  }
}
