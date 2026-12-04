import { api } from "../api/tauri";
import type { TransferView } from "../state/store";
import { el, icons, svgIcon } from "../ui/dom";
import { t } from "../i18n";
import { fmtBytes, fmtSpeed, fmtTime, percentOf } from "../ui/format";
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

/** 当前接收卡片：进度、来源、以及接收中的「停止接收」。 */
export function transferCard(tr: TransferView): HTMLElement {
  if (tr.state !== "active") stopRequestedFor = null;
  const percent =
    tr.filesTotal > 0
      ? percentOf(tr.filesDone, tr.filesTotal)
      : percentOf(tr.bytesDone, tr.bytesTotal);
  const title =
    tr.state === "done"
      ? t("status.done")
      : tr.state === "failed"
        ? t("status.failed")
        : tr.state === "stopped"
          ? t("status.stopped")
          : t("status.receiving");
  return el(
    "section",
    { class: "card" },
    el(
      "div",
      { class: "card-head" },
      el("span", { class: "card-title", text: title }),
      el("span", { class: "spacer" }),
      el("span", {
        class: "muted",
        text: t("receive.current.from", { name: tr.peerName || t("common.unknown") }),
      }),
      tr.state === "active"
        ? el(
            "button",
            {
              class: "btn ghost small danger",
              type: "button",
              onclick: () => void requestStopReceive(tr.sessionId),
            },
            t("receive.stop"),
          )
        : null,
    ),
    el(
      "div",
      { class: "progress" },
      el("div", { class: "bar", style: `width:${percent}%` }),
    ),
    el(
      "div",
      { class: "progress-meta" },
      el("span", { text: `${percent}%` }),
      el("span", {
        text: t("receive.current.files", {
          done: String(tr.filesDone),
          total: String(tr.filesTotal),
        }),
      }),
      el("span", { text: t("receive.current.bytes", { done: fmtBytes(tr.bytesDone), total: fmtBytes(tr.bytesTotal) }) }),
      tr.state === "active"
        ? el("span", { text: t("receive.current.speed", { speed: fmtSpeed(tr.speed), eta: fmtTime(0) }) })
        : null,
    ),
    tr.state === "stopped"
      ? el("p", { class: "hint", text: t("receive.stoppedHint") })
      : tr.message
        ? el("p", { class: "hint error", text: tr.message })
        : null,
  );
}

/** 空闲状态：还没有传输时提示等待对端发送。 */
export function idleCard(): HTMLElement {
  return el(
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
}
