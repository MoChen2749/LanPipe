import { getState, subscribe, type StagedSummary } from "../state/store";
import { clear, el, icons, svgIcon, withFocusPreserved } from "../ui/dom";
import { t } from "../i18n";
import { isAndroid } from "../platform";
import { actionSheet } from "../ui/sheet";
import { longPress } from "../ui/touch";
import { baseName, fmtBytes, fmtCount } from "../ui/format";
import {
  clearStaged,
  pickFiles,
  pickFolder,
  refreshPeersNow,
  removeStaged,
  scanOctet,
  sendTo,
  sendToAddr,
  toast,
} from "../actions";

let ipHint = "";
let ipDraft = "";
let connecting = false;
const IPV4 = /^(\d{1,3}\.){3}\d{1,3}(:\d{2,5})?$/;

export function mountSend(container: HTMLElement): () => void {
  const render = () =>
    withFocusPreserved(() => {
      const scrollTop = container.scrollTop;
      clear(container);
      container.append(build());
      container.scrollTop = scrollTop;
    });
  const unsub = subscribe(render);
  render();
  return unsub;
}

function build(): HTMLElement {
  const state = getState();
  const staged = state.staged;
  const summary = state.stagedSummary;
  const hasStaged = staged.length > 0;

  const head = el(
    "div",
    { class: "page-head" },
    el("h1", { class: "page-title", text: t("send.title") }),
    el("p", { class: "page-sub", text: t("send.subtitle") }),
  );

  // Android 没有桌面拖放：换成整块「选择文件 / 选择文件夹」面板
  const dropzone = isAndroid
    ? el(
        "section",
        { class: "pick-panel", id: "dropzone" },
        el(
          "button",
          { class: "btn primary", type: "button", onclick: () => void pickFiles() },
          svgIcon(icons.file, 18),
          t("send.pickFiles"),
        ),
        el(
          "button",
          { class: "btn", type: "button", onclick: () => void pickFolder() },
          svgIcon(icons.folder, 18),
          t("send.pickFolder"),
        ),
        el("p", { class: "hint", text: t("send.drop.hint") }),
      )
    : el(
        "div",
        { class: "dropzone", id: "dropzone" },
        el("div", { class: "icon" }, svgIcon(icons.up, 32)),
        el("div", { class: "title", text: t("send.drop.title") }),
        el("div", { class: "hint", text: t("send.drop.hint") }),
        el(
          "div",
          { class: "actions" },
          el(
            "button",
            { class: "btn primary", type: "button", onclick: () => void pickFiles() },
            t("send.pickFiles"),
          ),
          el(
            "button",
            { class: "btn", type: "button", onclick: () => void pickFolder() },
            t("send.pickFolder"),
          ),
        ),
      );

  const stagedCard = el(
    "section",
    { class: "card staged-card" },
    el(
      "div",
      { class: "card-head" },
      el("span", {
        class: "card-title",
        text: hasStaged
          ? t("send.staged.title", {
              count: staged.length,
              size: fmtBytes(summary?.bytes ?? 0),
            })
          : t("send.empty"),
      }),
      el("span", { class: "spacer" }),
      hasStaged
        ? el(
            "button",
            { class: "btn ghost small", type: "button", onclick: () => clearStaged() },
            t("send.clear"),
          )
        : null,
    ),
    hasStaged
      ? el(
          "div",
          { class: "list staged-list" },
          ...staged.map((path) => stagedRow(path, summary)),
        )
      : el("div", { class: "empty", text: t("send.staged.empty") }),
    el(
      "div",
      { class: "primary-row" },
      el(
        "button",
        {
          class: "btn primary",
          type: "button",
          disabled: !hasStaged,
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
    ),
  );

  // 刷新按钮：点击后置灰、图标旋转，最多等 2.6s 收集公告后恢复。
  const refreshIcon = el("span", { class: "btn-icon" }, svgIcon(icons.refresh, 14));
  const refreshLabel = el("span", { text: t("devices.refresh") });
  const refreshBtn = el(
    "button",
    { class: "btn ghost small", type: "button", title: t("devices.refreshHint") },
    refreshIcon,
    refreshLabel,
  ) as HTMLButtonElement;
  let refreshing = false;
  refreshBtn.addEventListener("click", () => {
    if (refreshing) return;
    refreshing = true;
    refreshBtn.disabled = true;
    refreshBtn.classList.add("busy");
    refreshLabel.textContent = t("devices.searching");
    void refreshPeersNow()
      .then((found) => {
        if (!found && getState().peers.length === 0) toast(t("devices.empty"));
      })
      .finally(() => {
        refreshing = false;
        refreshBtn.disabled = false;
        refreshBtn.classList.remove("busy");
        refreshLabel.textContent = t("devices.refresh");
      });
  });

  const deviceCard = el(
    "section",
    { class: "card card-devices", id: "devices-card" },
    el(
      "div",
      { class: "card-head" },
      el("span", { class: "card-title", text: t("devices.title") }),
      el("span", { class: "spacer" }),
      refreshBtn,
    ),
    state.peers.length > 0
      ? el("div", { class: "device-list" }, ...state.peers.map((peer) => deviceRow(peer)))
      : el(
          "div",
          { class: "empty" },
          el("div", { text: t("devices.empty") }),
          el("div", { class: "meta", text: t("devices.emptyHint") }),
        ),
  );

  const input = el("input", {
    class: "input",
    id: "direct-input",
    placeholder: t("direct.placeholder"),
    autocomplete: "off",
    spellcheck: "false",
  }) as HTMLInputElement;
  input.value = ipDraft;
  input.addEventListener("input", () => {
    ipDraft = input.value;
  });

  const hintNode = el("p", {
    class: "hint",
    id: "direct-hint",
    text: ipHint || t("direct.hint"),
  });
  const setHint = (text: string) => {
    ipHint = text;
    const node = document.getElementById("direct-hint");
    if (node) node.textContent = text;
    else hintNode.textContent = text;
  };

  const connectBtn = el("button", { class: "btn", type: "button" }, t("direct.connect")) as HTMLButtonElement;
  const connect = async () => {
    if (connecting) return;
    const raw = input.value.trim();
    if (!raw) {
      setHint(t("direct.invalid"));
      return;
    }
    connecting = true;
    connectBtn.disabled = true;
    connectBtn.classList.add("busy");
    connectBtn.textContent = t("direct.connecting");
    try {
      if (/^\d{1,3}$/.test(raw)) {
        const octet = Number(raw);
        if (octet > 255) {
          setHint(t("direct.invalid"));
          return;
        }
        setHint(t("direct.scanning", { target: `*.${String(octet).padStart(3, "0")}` }));
        const found = await scanOctet(octet);
        if (found.length === 1 && getState().staged.length > 0) {
          setHint(t("direct.found", { count: 1 }));
          await sendTo(found[0]);
          return;
        }
        setHint(found.length ? t("direct.found", { count: found.length }) : t("direct.none"));
        return;
      }
      if (!IPV4.test(raw)) {
        setHint(t("direct.invalid"));
        return;
      }
      const tcp = getState().settings?.listen.tcp ?? 53311;
      const addr = raw.includes(":") ? raw : `${raw}:${tcp}`;
      setHint(addr);
      await sendToAddr(addr);
    } finally {
      connecting = false;
      connectBtn.disabled = false;
      connectBtn.classList.remove("busy");
      connectBtn.textContent = t("direct.connect");
    }
  };
  connectBtn.addEventListener("click", () => void connect());
  input.addEventListener("keydown", (event) => {
    if (event.key === "Enter") void connect();
  });

  const directCard = el(
    "section",
    { class: "card card-direct" },
    el("div", { class: "card-head" }, el("span", { class: "card-title", text: t("direct.title") })),
    el("div", { class: "direct-row" }, input, connectBtn),
    hintNode,
  );

  const sideCol = el("div", { class: "device-panel" }, deviceCard, directCard);
  return el("div", { class: "send-grid" }, head, dropzone, stagedCard, sideCol);
}

function stagedRow(path: string, summary: StagedSummary | null): HTMLElement {
  const row = el(
    "div",
    { class: "list-row" },
    svgIcon(icons.folder, 18),
    el(
      "div",
      { class: "grow" },
      el("div", { class: "name", text: baseName(path) }),
      el("div", {
        class: "meta",
        title: path,
        text: summary ? `${fmtCount(summary.files, "文件")} · ${fmtBytes(summary.bytes)}` : path,
      }),
    ),
    el(
      "button",
      {
        class: "btn ghost small",
        type: "button",
        onclick: () => removeStaged(path),
      },
      t("send.remove"),
    ),
  );
  // Android：长按条目弹出移除/清空面板（触摸端按钮更小、易误触）
  if (isAndroid) {
    longPress(row, () =>
      actionSheet(null, [
        { label: t("sheet.remove"), danger: true, onSelect: () => removeStaged(path) },
        { label: t("sheet.clearAll"), onSelect: () => clearStaged() },
      ]),
    );
  }
  return row;
}

function deviceRow(peer: { name: string; addr: string; shortId: string; id: string }): HTMLElement {
  const state = getState();
  const disabled = state.staged.length === 0;
  const row = el(
    "div",
    { class: "device", title: `完整 ID：${peer.id}` },
    el("div", { class: "icon" }, svgIcon(icons.device, 18)),
    el(
      "div",
      { class: "grow" },
      el("div", { class: "name", text: peer.name }),
      el("div", { class: "addr", text: `#${peer.shortId} · ${peer.addr}` }),
    ),
    el(
      "div",
      { class: "state" },
      el("span", { class: "dot" }),
      el("span", { text: t("devices.online") }),
    ),
    el(
      "button",
      {
        class: "send",
        type: "button",
        disabled,
        onclick: () => void sendTo(peer),
      },
      t("devices.send"),
    ),
  );
  if (isAndroid) {
    longPress(row, () =>
      actionSheet(peer.name, [
        {
          label: t("sheet.copyAddr"),
          onSelect: () => {
            void navigator.clipboard
              .writeText(peer.addr)
              .then(() => toast(t("toast.copied", { text: peer.addr })))
              .catch((err) => toast(String(err)));
          },
        },
      ]),
    );
  }
  return row;
}

export function notifySendHint(text: string): void {
  ipHint = text;
  const node = document.getElementById("direct-hint");
  if (node) node.textContent = text;
  else toast(text);
}
