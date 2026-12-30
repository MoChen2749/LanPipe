import { api } from "../api/tauri";
import { getState, type FileProgress, type StagedItemView } from "../state/store";
import { el, icons, svgIcon } from "../ui/dom";
import { t } from "../i18n";
import { isAndroid } from "../platform";
import { actionSheet } from "../ui/sheet";
import { longPress } from "../ui/touch";
import { fmtBytes, fmtCount, percentOf } from "../ui/format";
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

/** 单个待发条目的已完成量与总规模。 */
interface RowProgress {
  done: number;
  /** 该条目总字节数（暂存时统计），未知时退回已上报字节之和。 */
  size: number;
  matched: boolean;
}

/** 行内可增量更新的节点。 */
interface RowRefs {
  row: HTMLElement;
  meta: HTMLElement;
  remove: HTMLButtonElement;
  progress: HTMLElement;
  bar: HTMLElement;
}

export interface StagedCardView {
  el: HTMLElement;
  /** 只更新变化的部分，不重建整张卡片（避免悬停/点击时节点被替换）。 */
  update(): void;
}

/**
 * 按后端 fileProgress 的相对路径，把每个文件的进度汇总到对应的待发条目。
 * 后端路径形如 `a.txt`（单文件）或 `dir/sub/b.txt`（目录），顶层名与待发条目的
 * 文件名对应；同名条目会被后端加 `(2)` 去重后缀，这里一并折算。
 */
function aggregateProgress(
  staged: StagedItemView[],
  files: Record<string, FileProgress>,
): RowProgress[] {
  const rows: RowProgress[] = staged.map((item) => ({
    done: 0,
    size: item.bytes,
    matched: false,
  }));
  // `head` 是发送清单里的顶层名（同名条目已由后端去重为 `name`、`name(2)`…），
  // 直接按「进度路径首段 → 暂存下标」归集，避免同名条目互相串行累计。
  const indexByHead = new Map<string, number>();
  staged.forEach((item, index) => {
    indexByHead.set(item.head.toLowerCase(), index);
  });
  for (const item of Object.values(files)) {
    const normalized = item.path.replace(/\\/g, "/");
    const slash = normalized.indexOf("/");
    const head = slash === -1 ? normalized : normalized.slice(0, slash);
    const index = indexByHead.get(head.toLowerCase());
    if (index === undefined) continue;
    const row = rows[index];
    row.done += item.done;
    row.matched = true;
  }
  return rows;
}

function rowText(
  item: StagedItemView,
  progress: RowProgress | null,
  sending: boolean,
): { meta: string; percent: number; progress: boolean } {
  const total = item.bytes || progress?.size || 0;
  if (sending && total > 0) {
    const done = progress?.done ?? 0;
    return {
      meta: `${fmtBytes(done)} / ${fmtBytes(total)}`,
      percent: percentOf(done, total),
      progress: true,
    };
  }
  return {
    meta: `${fmtCount(item.files, "文件")} · ${fmtBytes(item.bytes)}`,
    percent: 0,
    progress: false,
  };
}

function createRow(item: StagedItemView, index: number, tag: (key: string) => string): RowRefs {
  const meta = el("div", { class: "meta", title: item.name });
  const remove = el(
    "button",
    { class: "btn ghost small", type: "button", onclick: () => void removeStaged(index) },
    tag("send.remove"),
  ) as HTMLButtonElement;
  const main = el(
    "div",
    { class: "row-main" },
    svgIcon(icons.folder, 18),
    el("div", { class: "grow" }, el("div", { class: "name", text: item.name }), meta),
    remove,
  );
  const bar = el("div", { class: "bar" });
  const progress = el("div", { class: "row-progress" }, bar);
  const row = el("div", { class: "list-row" }, main, progress);
  if (isAndroid) {
    longPress(row, () => {
      const transfer = getState().transfer;
      if (transfer?.direction === "send" && transfer.state === "active") return;
      actionSheet(null, [
        { label: t("sheet.remove"), danger: true, onSelect: () => void removeStaged(index) },
        { label: t("sheet.clearAll"), onSelect: () => void clearStaged() },
      ]);
    });
  }
  return { row, meta, remove, progress, bar };
}

/** 待发送卡片：未开始时是路径清单，发送中变成逐文件进度 + 停止按钮。 */
export function createStagedCard(): StagedCardView {
  const title = el("span", { class: "card-title" });
  const stopButton = el(
    "button",
    {
      class: "btn ghost small danger",
      type: "button",
      onclick: () => {
        const transfer = getState().transfer;
        if (transfer?.direction === "send" && transfer.state === "active") {
          void requestStopSend(transfer.sessionId);
        }
      },
    },
    svgIcon(icons.stop, 13),
    el("span", { class: "btn-label", text: t("send.stop") }),
  ) as HTMLButtonElement;
  const clearButton = el(
    "button",
    { class: "btn ghost small", type: "button", onclick: () => void clearStaged() },
    t("send.clear"),
  ) as HTMLButtonElement;
  const head = el(
    "div",
    { class: "card-head" },
    title,
    el("span", { class: "spacer" }),
    stopButton,
    clearButton,
  );

  const list = el("div", { class: "list staged-list" });
  const empty = el("div", { class: "empty", text: t("send.staged.empty") });
  const body = el("div", {}, list, empty);

  const primaryButton = el(
    "button",
    {
      class: "btn primary",
      type: "button",
      onclick: () => {
        const state = getState();
        const transfer = state.transfer;
        if (transfer?.direction === "send" && transfer.state === "active") return;
        if (state.staged.length === 0) return;
        const peers = state.peers;
        if (peers.length === 1) void sendTo(peers[0]);
        else {
          const panel = document.getElementById("devices-card");
          panel?.scrollIntoView({ behavior: "smooth", block: "center" });
        }
      },
    },
    t("send.primary"),
  ) as HTMLButtonElement;
  const primaryRow = el(
    "div",
    { class: "primary-row" },
    primaryButton,
    el("span", { class: "hint", text: t("send.primaryHint") }),
  );

  const root = el("section", { class: "card staged-card" }, head, body, primaryRow);
  const rows = new Map<number, RowRefs>();
  let signature = "";

  const update = (): void => {
    const state = getState();
    const staged = state.staged;
    const summary = state.stagedSummary;
    const transfer = state.transfer;
    const sending = transfer?.direction === "send" && transfer.state === "active";
    if (!sending) stopRequestedFor = null;

    // 标题：发送中显示总进度，否则显示待发条目数/体积。
    if (sending && transfer) {
      const percent =
        transfer.bytesTotal > 0
          ? percentOf(transfer.bytesDone, transfer.bytesTotal)
          : percentOf(transfer.filesDone, transfer.filesTotal);
      if ((transfer.filesTotal || staged.length) <= 1) {
        title.textContent = t("send.sendingTitleBytes", {
          percent,
          done: fmtBytes(transfer.bytesDone),
          total: fmtBytes(transfer.bytesTotal || summary?.bytes || 0),
        });
      } else {
        title.textContent = t("send.sendingTitle", {
          percent,
          done: transfer.filesDone,
          total: transfer.filesTotal,
        });
      }
    } else if (staged.length > 0) {
      title.textContent = t("send.staged.title", {
        count: staged.length,
        size: fmtBytes(summary?.bytes ?? 0),
      });
    } else {
      title.textContent = t("send.empty");
    }

    stopButton.hidden = !sending;
    clearButton.hidden = sending || staged.length === 0;
    primaryButton.disabled = staged.length === 0 || sending;

    // 列表只在暂存集合变化时重建；进度更新仅改文本与条宽。
    const next = staged.map((it) => `${it.head}\u0000${it.files}\u0000${it.bytes}`).join("\u0001");
    if (next !== signature) {
      signature = next;
      list.replaceChildren();
      rows.clear();
      staged.forEach((item, index) => {
        const refs = createRow(item, index, t);
        rows.set(index, refs);
        list.append(refs.row);
      });
    }
    list.hidden = staged.length === 0;
    empty.hidden = staged.length > 0;

    const progress = sending && transfer
      ? aggregateProgress(staged, transfer.files ?? {})
      : null;
    staged.forEach((item, index) => {
      const refs = rows.get(index);
      if (!refs) return;
      const text = rowText(item, progress?.[index] ?? null, sending);
      refs.meta.textContent = text.meta;
      refs.remove.hidden = sending;
      refs.progress.hidden = !text.progress;
      refs.row.classList.toggle("with-progress", sending);
      refs.bar.style.width = `${text.percent}%`;
    });
  };

  update();
  return { el: root, update };
}
