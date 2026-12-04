import { api } from "../api/tauri";
import { getState, type FileProgress, type StagedEntrySize, type StagedSummary } from "../state/store";
import { el, icons, svgIcon } from "../ui/dom";
import { t } from "../i18n";
import { isAndroid } from "../platform";
import { actionSheet } from "../ui/sheet";
import { longPress } from "../ui/touch";
import { baseName, fmtBytes, fmtCount, percentOf } from "../ui/format";
import { clearStaged, removeStaged, sendTo, toast } from "../actions";

/** 已发出停止指令的会话，避免连点重复调用后端命令。 */
let stopRequestedFor: string | null = null;

async function requestStopSend(sessionId: string): Promise<void> {
  if (stopRequestedFor === sessionId) return;
  stopRequestedFor = sessionId;
  toast(t("toast.stopping"));
  try {
    await api.stopSend();
  } catch (err) {
    stopRequestedFor = null;
    toast(String(err));
  }
}

/** 单个待发条目的已完成量与总规模；后端上报的是相对路径（顶层名或 `顶层名/子路径`）。 */
interface RowProgress {
  done: number;
  /** 该条目总字节数（暂存时统计），未知时退回已上报字节之和。 */
  size: number;
  matched: boolean;
}

/**
 * 按后端 fileProgress 的相对路径，把每个文件的进度汇总到对应的待发条目。
 *
 * 后端路径形如 `a.txt`（单文件）或 `dir/sub/b.txt`（目录），顶层名与待发条目的
 * 文件名对应；同名条目会被后端加 `(2)` 去重后缀，这里一并折算。
 * 一次性聚合，避免每次重绘对每个条目重复遍历全部文件。
 */
function aggregateProgress(
  staged: string[],
  files: Record<string, FileProgress>,
  detail: Record<string, { files: number; bytes: number }>,
): RowProgress[] {
  const rows: RowProgress[] = staged.map((path) => ({
    done: 0,
    size: detail[path]?.bytes ?? 0,
    matched: false,
  }));
  const indexByBase = new Map<string, number>();
  const indexByPath = new Map<string, number>();
  staged.forEach((path, index) => {
    const base = baseName(path).replace(/\\/g, "/").toLowerCase();
    if (!indexByBase.has(base)) indexByBase.set(base, index);
    indexByPath.set(path.replace(/\\/g, "/").toLowerCase(), index);
  });
  for (const item of Object.values(files)) {
    const normalized = item.path.replace(/\\/g, "/");
    const absolute = indexByPath.get(normalized.toLowerCase());
    const slash = normalized.indexOf("/");
    const head = slash === -1 ? normalized : normalized.slice(0, slash);
    const dedupe = /^(.*)\(\d+\)$/.exec(head);
    const relative = indexByBase.get((dedupe ? dedupe[1] : head).toLowerCase());
    const index = absolute ?? relative;
    if (index === undefined) continue;
    const row = rows[index];
    row.done += item.done;
    // 条目总大小未知时（统计失败）退回累计已上报大小，至少保证不越界
    if (row.size === 0) row.size += item.size;
    row.matched = true;
  }
  return rows;
}

/** 待发送卡片：尚未开始时是路径清单，发送中变成逐文件进度 + 停止按钮。 */
export function buildStagedCard(): HTMLElement {
  const state = getState();
  const staged = state.staged;
  const summary = state.stagedSummary;
  const hasStaged = staged.length > 0;
  const transfer = state.transfer;
  const sending = transfer?.direction === "send" && transfer.state === "active";
  if (!sending) stopRequestedFor = null;

  const files = transfer?.files ?? {};
  const progress = sending ? aggregateProgress(staged, files, state.stagedDetail) : null;
  let title: string;
  if (sending) {
    const percent =
      transfer.bytesTotal > 0
        ? percentOf(transfer.bytesDone, transfer.bytesTotal)
        : percentOf(transfer.filesDone, transfer.filesTotal);
    title = t("send.sendingTitle", {
      percent,
      done: transfer.filesDone,
      total: transfer.filesTotal || staged.length,
    });
  } else if (hasStaged) {
    title = t("send.staged.title", {
      count: staged.length,
      size: fmtBytes(summary?.bytes ?? 0),
    });
  } else {
    title = t("send.empty");
  }

  const head = el(
    "div",
    { class: "card-head" },
    el("span", { class: "card-title", text: title }),
    el("span", { class: "spacer" }),
    sending
      ? el(
          "button",
          {
            class: "btn ghost small danger",
            type: "button",
            onclick: () => void requestStopSend(transfer.sessionId),
          },
          t("send.stop"),
        )
      : null,
    hasStaged && !sending
      ? el(
          "button",
          { class: "btn ghost small", type: "button", onclick: () => clearStaged() },
          t("send.clear"),
        )
      : null,
  );

  const body = hasStaged
    ? el(
        "div",
        { class: "list staged-list" },
        ...staged.map((path, index) => stagedRow(path, summary, sending, progress?.[index] ?? null, state.stagedDetail[path] ?? null)),
      )
    : el("div", { class: "empty", text: t("send.staged.empty") });

  const primary = el(
    "div",
    { class: "primary-row" },
    el(
      "button",
      {
        class: "btn primary",
        type: "button",
        disabled: !hasStaged || sending,
        onclick: () => {
          const peers = getState().peers;
          if (peers.length === 1) void sendTo(peers[0]);
          else {
            const panel = document.getElementById("devices-card");
            panel?.scrollIntoView({ behavior: "smooth", block: "center" });
          }
        },
      },
      t("send.primary"),
    ),
    el("span", { class: "hint", text: t("send.primaryHint") }),
  );

  return el("section", { class: "card staged-card" }, head, body, primary);
}

function stagedRow(
  path: string,
  summary: StagedSummary | null,
  sending: boolean,
  progress: RowProgress | null,
  detail: StagedEntrySize | null,
): HTMLElement {
  const total = detail?.bytes ?? progress?.size ?? 0;
  const meta = progress?.matched && total > 0
    ? `${fmtBytes(progress.done)} / ${fmtBytes(total)}`
    : detail
      ? `${fmtCount(detail.files, "文件")} · ${fmtBytes(detail.bytes)}`
      : summary
        ? `${fmtCount(summary.files, "文件")} · ${fmtBytes(summary.bytes)}`
        : path;
  const percent = progress && total > 0 ? percentOf(progress.done, total) : 0;
  const main = el(
    "div",
    { class: "row-main" },
    svgIcon(icons.folder, 18),
    el(
      "div",
      { class: "grow" },
      el("div", { class: "name", text: baseName(path) }),
      el("div", { class: "meta", title: path, text: meta }),
    ),
    sending
      ? null
      : el(
          "button",
          {
            class: "btn ghost small",
            type: "button",
            onclick: () => removeStaged(path),
          },
          t("send.remove"),
        ),
  );
  const row = el(
    "div",
    { class: sending ? "list-row with-progress" : "list-row" },
    main,
    progress
      ? el(
          "div",
          { class: "row-progress" },
          el("div", {
            class: "bar",
            style: `width:${percent}%`,
          }),
        )
      : null,
  );
  // Android：长按条目弹出移除/清空面板（触摸端按钮更小、易误触）
  if (isAndroid && !sending) {
    longPress(row, () =>
      actionSheet(null, [
        { label: t("sheet.remove"), danger: true, onSelect: () => removeStaged(path) },
        { label: t("sheet.clearAll"), onSelect: () => clearStaged() },
      ]),
    );
  }
  return row;
}
