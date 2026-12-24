import { getState, subscribe } from "../state/store";
import { el, icons, svgIcon } from "../ui/dom";
import { t } from "../i18n";
import { fmtBytes, percentOf } from "../ui/format";
import { chooseDownloadDir, exportReceivedTo, revealPath, saveSettings, toast } from "../actions";
import type { Route } from "../layout/shell";
import { isAndroid } from "../platform";
import { actionSheet } from "../ui/sheet";
import { invoke } from "@tauri-apps/api/core";
import { createReceiveCurrent } from "./receive-current";

export function mountReceive(container: HTMLElement, navigate: (route: Route) => void): () => void {
  const view = build(navigate);
  container.append(view.el);
  const unsub = subscribe(view.update);
  view.update();
  return unsub;
}

function createBanner(icon: string[]): { node: HTMLElement; title: HTMLElement; desc: HTMLElement; hint: HTMLElement } {
  const title = el("div", { class: "banner-title" });
  const desc = el("div", { class: "banner-desc" });
  const hint = el("div", { class: "banner-hint" });
  const node = el("section", { class: "banner" }, svgIcon(icon, 20), el("div", { class: "grow" }, title, desc, hint));
  return { node, title, desc, hint };
}

function build(navigate: (route: Route) => void): { el: HTMLElement; update: () => void } {
  const head = el(
    "div",
    { class: "page-head" },
    el("h1", { class: "page-title", text: t("receive.title") }),
    el("p", { class: "page-sub" }),
  );
  const subtitle = head.querySelector(".page-sub") as HTMLElement;

  const incomplete = createBanner(icons.alert);
  incomplete.node.hidden = true;
  const background = createBanner(icons.pulse);
  background.node.hidden = true;

  const current = createReceiveCurrent();

  const dirText = el("div", { class: "path" });
  const saveCard = el(
    "section",
    { class: "card save-row" },
    el(
      "div",
      { class: "grow" },
      el("div", { class: "card-title", text: t("receive.saved.title") }),
      dirText,
    ),
    el(
      "button",
      {
        class: "btn ghost small",
        type: "button",
        onclick: async () => {
          const settings = getState().settings;
          const picked = await chooseDownloadDir(settings?.downloadDir ?? "");
          if (!picked) return;
          await saveSettings({
            displayName: settings?.displayName ?? "",
            downloadDir: picked,
            udp: settings?.listen.udp ?? 53310,
            tcp: settings?.listen.tcp ?? 53311,
            streams: settings?.transfer.streams ?? 4,
            compress: settings?.transfer.compress ?? "off",
            discovery: settings?.network.discovery ?? true,
            theme: settings?.theme ?? "system",
            language: settings?.language ?? "zh-CN",
            disableHardwareAcceleration: settings?.disableHardwareAcceleration ?? false,
          });
        },
      },
      t("receive.change"),
    ),
    el(
      "button",
      { class: "btn ghost small", type: "button", onclick: () => openSaveDir(getState().settings?.downloadDir ?? "") },
      isAndroid ? t("receive.openFolderAndroid") : t("receive.open"),
    ),
    ...(isAndroid
      ? [
          el(
            "button",
            { class: "btn ghost small", type: "button", onclick: () => void exportReceivedTo("downloads") },
            t("receive.saveToDownloads"),
          ),
          el(
            "button",
            { class: "btn ghost small", type: "button", onclick: () => void exportReceivedTo("tree") },
            t("receive.saveToFolder"),
          ),
        ]
      : []),
  );

  const recentList = el("div", { class: "list" });
  const recentEmpty = el("div", { class: "empty", text: t("history.empty") });
  const recent = el(
    "section",
    { class: "card" },
    el(
      "div",
      { class: "card-head" },
      el("span", { class: "card-title", text: t("receive.recent.title") }),
      el("span", { class: "spacer" }),
      el(
        "button",
        { class: "btn ghost small", type: "button", onclick: () => navigate("history") },
        t("receive.recent.all"),
      ),
    ),
    recentList,
    recentEmpty,
  );

  const root = el(
    "div",
    { class: "receive-view" },
    head,
    incomplete.node,
    background.node,
    current.el,
    saveCard,
    recent,
  );

  let historySignature = "";
  const update = (): void => {
    const state = getState();
    const local = state.local;
    const settings = state.settings;
    const transfer = state.transfer;
    const receiving = transfer && transfer.direction === "receive" ? transfer : null;

    subtitle.textContent = t("receive.subtitle", {
      name: local?.name ?? settings?.displayName ?? "",
      port: String(local?.tcpPort ?? settings?.listen.tcp ?? 53311),
    });

    // 失败横幅：只在失败且有文件数时显示；文本按状态就地更新。
    const showIncomplete = Boolean(receiving && receiving.state === "failed" && receiving.filesTotal > 0);
    incomplete.node.hidden = !showIncomplete;
    if (showIncomplete && receiving) {
      incomplete.title.textContent = t("receive.incomplete.title");
      incomplete.desc.textContent = t("receive.incomplete.desc", {
        name: receiving.peerName || t("common.unknown"),
        done: String(receiving.filesDone),
        total: String(receiving.filesTotal),
        percent: String(percentOf(receiving.filesDone, receiving.filesTotal)),
      });
      incomplete.hint.textContent = t("receive.incomplete.hint");
    }

    const showBackground = Boolean(isAndroid && receiving && receiving.state === "active");
    background.node.hidden = !showBackground;
    if (showBackground) {
      background.title.textContent = t("android.background.title");
      background.desc.textContent = t("android.background.hint");
      background.hint.textContent = "";
    }

    current.update();

    const dir = settings?.downloadDir ?? "";
    if (dirText.textContent !== dir) {
      dirText.textContent = dir;
      dirText.title = dir;
    }

    const receives = state.history.filter((entry) => entry.direction === "receive").slice(0, 5);
    const signature = receives.map((entry) => `${entry.id}:${entry.time}:${entry.ok}`).join("|");
    if (signature !== historySignature) {
      historySignature = signature;
      recentList.replaceChildren(...receives.map((entry) => historyRow(entry)));
    }
    recentList.hidden = receives.length === 0;
    recentEmpty.hidden = receives.length > 0;
  };

  update();
  return { el: root, update };
}

/**
 * 打开保存目录：
 * - 桌面：调用 reveal_path 打开资源管理器
 * - Android：交给系统文件管理器 / 其他应用（原生命令由移动端阶段实现，未就绪时提示）
 */
function openSaveDir(dir: string): void {
  if (!dir) return;
  if (!isAndroid) {
    void revealPath(dir);
    return;
  }
  actionSheet(null, [
    { label: t("sheet.openLocation"), onSelect: () => void openWithAndroid(dir, "folder") },
    { label: t("sheet.share"), onSelect: () => void openWithAndroid(dir, "view") },
  ]);
}

async function openWithAndroid(path: string, mode: "folder" | "view"): Promise<void> {
  try {
    await invoke("android_open_path", { path, mode });
  } catch {
    toast(t("android.openFailed"));
  }
}

function historyRow(entry: {
  name: string;
  files: number;
  bytes: number;
  ok: boolean;
  time: number;
}): HTMLElement {
  return el(
    "div",
    { class: "list-row" },
    el("span", { class: `dot ${entry.ok ? "" : "error"}` }),
    el(
      "div",
      { class: "grow" },
      el("div", { class: "name", text: entry.name || t("common.unknown") }),
      el("div", {
        class: "meta",
        text: t("history.meta", { files: String(entry.files), size: fmtBytes(entry.bytes) }),
      }),
    ),
    el("span", { class: "muted", text: new Date(entry.time).toLocaleTimeString() }),
  );
}
