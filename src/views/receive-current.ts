import { api } from "../api/tauri";
import { getState, type TransferView } from "../state/store";
import { el, icons, svgIcon } from "../ui/dom";
import { t } from "../i18n";
import { fmtBytes, fmtSeconds, fmtSpeed, percentOf } from "../ui/format";
import { toast } from "../actions";

/** 已发出停止指令的会话，避免连点重复调用后端命令。 */
let stopRequestedFor: string | null = null;

async function requestStopReceive(sessionId: string): Promise<void> {
  if (stopRequestedFor === sessionId) return;
  stopRequestedFor = sessionId;
  toast(t("toast.stopping"));
  try {
    await api.stopReceive();
  } catch (err) {
    stopRequestedFor = null;
    toast(String(err));
  }
}

function stateTitle(state: TransferView["state"]): string {
  if (state === "done") return t("status.done");
  if (state === "failed") return t("status.failed");
  if (state === "stopped") return t("status.stopped");
  return t("status.receiving");
}

export interface CurrentCardView {
  el: HTMLElement;
  /** 只更新变化的部分，传输进度不会重建节点（避免闪烁与点击丢失）。 */
  update(): void;
}

/** 当前接收卡片 + 空闲提示；两者常驻，用 hidden 切换。 */
export function createReceiveCurrent(): CurrentCardView {
  const idle = el(
    "section",
    { class: "card idle-card" },
    svgIcon(icons.receive, 22),
    el(
      "div",
      { class: "grow" },
      el("div", { class: "title", text: t("receive.idle") }),
      el("div", { class: "hint", text: t("receive.idleHint") }),
    ),
  );

  const title = el("span", { class: "card-title" });
  const from = el("span", { class: "muted" });
  const stopButton = el(
    "button",
    {
      class: "btn ghost small danger",
      type: "button",
      onclick: () => {
        const transfer = getState().transfer;
        if (transfer?.direction === "receive" && transfer.state === "active") {
          void requestStopReceive(transfer.sessionId);
        }
      },
    },
    svgIcon(icons.stop, 13),
    el("span", { class: "btn-label", text: t("receive.stop") }),
  ) as HTMLButtonElement;
  const head = el(
    "div",
    { class: "card-head" },
    title,
    el("span", { class: "spacer" }),
    from,
    stopButton,
  );

  const bar = el("div", { class: "bar" });
  const percentText = el("span");
  const filesText = el("span");
  const bytesText = el("span");
  const speedText = el("span");
  const meta = el("div", { class: "progress-meta" }, percentText, filesText, bytesText, speedText);
  const hint = el("p", { class: "hint" });
  const card = el("section", { class: "card" }, head, el("div", { class: "progress" }, bar), meta, hint);
  const root = el("div", { class: "receive-current" }, idle, card);

  const update = (): void => {
    const transfer = getState().transfer;
    const tr = transfer && transfer.direction === "receive" ? transfer : null;
    idle.hidden = Boolean(tr);
    card.hidden = !tr;
    if (!tr) {
      stopRequestedFor = null;
      return;
    }
    if (tr.state !== "active") stopRequestedFor = null;

    // 进度以字节为准（文件大小差异大，按文件数估算会失真）；字节总数未知时退回文件数。
    const percent =
      tr.bytesTotal > 0 ? percentOf(tr.bytesDone, tr.bytesTotal) : percentOf(tr.filesDone, tr.filesTotal);
    title.textContent = stateTitle(tr.state);
    from.textContent = t("receive.current.from", { name: tr.peerName || t("common.unknown") });
    stopButton.hidden = tr.state !== "active";
    bar.style.width = `${percent}%`;
    percentText.textContent = `${percent}%`;
    filesText.textContent = t("receive.current.files", {
      done: String(tr.filesDone),
      total: String(tr.filesTotal),
    });
    bytesText.textContent = t("receive.current.bytes", {
      done: fmtBytes(tr.bytesDone),
      total: fmtBytes(tr.bytesTotal),
    });
    speedText.hidden = tr.state !== "active";
    if (tr.state === "active") {
      const remaining = tr.speed > 1024 ? (tr.bytesTotal - tr.bytesDone) / tr.speed : 0;
      speedText.textContent = t("receive.current.speed", {
        speed: fmtSpeed(tr.speed),
        eta: fmtSeconds(remaining),
      });
    }

    if (tr.state === "stopped") {
      hint.hidden = false;
      hint.className = "hint";
      hint.textContent = t("receive.stoppedHint");
    } else if (tr.message) {
      hint.hidden = false;
      hint.className = "hint error";
      hint.textContent = tr.message;
    } else {
      hint.hidden = true;
      hint.textContent = "";
    }
  };

  update();
  return { el: root, update };
}
