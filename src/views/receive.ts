import { getState, subscribe } from "../state/store";
import { clear, el, icons, svgIcon, withFocusPreserved } from "../ui/dom";
import { t } from "../i18n";
import { fmtBytes, percentOf } from "../ui/format";
import { chooseDownloadDir, exportReceivedTo, revealPath, saveSettings, toast } from "../actions";
import type { Route } from "../layout/shell";
import { isAndroid } from "../platform";
import { actionSheet } from "../ui/sheet";
import { invoke } from "@tauri-apps/api/core";
import { idleCard, transferCard } from "./receive-current";

export function mountReceive(container: HTMLElement, navigate: (route: Route) => void): () => void {
  const render = () =>
    withFocusPreserved(() => {
      const scrollTop = container.scrollTop;
      clear(container);
      container.append(build(navigate));
      container.scrollTop = scrollTop;
    });
  const unsub = subscribe(render);
  render();
  return unsub;
}

function build(navigate: (route: Route) => void): HTMLElement {
  const state = getState();
  const local = state.local;
  const settings = state.settings;
  const transfer = state.transfer && state.transfer.direction === "receive" ? state.transfer : null;

  const head = el(
    "div",
    { class: "page-head" },
    el("h1", { class: "page-title", text: t("receive.title") }),
    el("p", {
      class: "page-sub",
      text: t("receive.subtitle", {
        name: local?.name ?? settings?.displayName ?? "",
        port: String(local?.tcpPort ?? settings?.listen.tcp ?? 53311),
      }),
    }),
  );

  const banner =
    transfer && transfer.state === "failed" && transfer.filesTotal > 0
      ? el(
          "section",
          { class: "banner" },
          svgIcon(icons.alert, 20),
          el(
            "div",
            { class: "grow" },
            el("div", { class: "banner-title", text: t("receive.incomplete.title") }),
            el("div", {
              class: "banner-desc",
              text: t("receive.incomplete.desc", {
                name: transfer.peerName || t("common.unknown"),
                done: String(transfer.filesDone),
                total: String(transfer.filesTotal),
                percent: String(percentOf(transfer.filesDone, transfer.filesTotal)),
              }),
            }),
            el("div", { class: "banner-hint", text: t("receive.incomplete.hint") }),
          ),
        )
      : null;

  // Android：应用可能被切到后台，原生侧用前台服务通知展示进度，这里给出说明
  const backgroundBanner =
    isAndroid && transfer && transfer.state === "active"
      ? el(
          "section",
          { class: "banner" },
          svgIcon(icons.pulse, 20),
          el(
            "div",
            { class: "grow" },
            el("div", { class: "banner-title", text: t("android.background.title") }),
            el("div", { class: "banner-desc", text: t("android.background.hint") }),
          ),
        )
      : null;

  const current = transfer ? transferCard(transfer) : idleCard();

  const dir = settings?.downloadDir ?? "";
  const saveCard = el(
    "section",
    { class: "card save-row" },
    el(
      "div",
      { class: "grow" },
      el("div", { class: "card-title", text: t("receive.saved.title") }),
      el("div", { class: "path", title: dir, text: dir }),
    ),
    el(
      "button",
      {
        class: "btn ghost small",
        type: "button",
        onclick: async () => {
          const picked = await chooseDownloadDir(dir);
          if (picked) {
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
            });
          }
        },
      },
      t("receive.change"),
    ),
    el(
      "button",
      {
        class: "btn ghost small",
        type: "button",
        onclick: () => openSaveDir(dir),
      },
      isAndroid ? t("receive.openFolderAndroid") : t("receive.open"),
    ),
    ...(isAndroid
      ? [
          el(
            "button",
            {
              class: "btn ghost small",
              type: "button",
              onclick: () => void exportReceivedTo("downloads"),
            },
            t("receive.saveToDownloads"),
          ),
          el(
            "button",
            {
              class: "btn ghost small",
              type: "button",
              onclick: () => void exportReceivedTo("tree"),
            },
            t("receive.saveToFolder"),
          ),
        ]
      : []),
  );

  const receives = state.history.filter((h) => h.direction === "receive").slice(0, 5);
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
    receives.length
      ? el("div", { class: "list" }, ...receives.map((entry) => historyRow(entry)))
      : el("div", { class: "empty", text: t("history.empty") }),
  );

  return el("div", { class: "receive-view" }, head, banner, backgroundBanner, current, saveCard, recent);
}

/**
 * 打开保存目录：
 * - 桌面：调用 reveal_path 打开资源管理器
 * - Android：交给系统文件管理器 / 其他应用（原生命令由移动端阶段实现，未就绪时提示）
 */
function openSaveDir(dir: string): void {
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
