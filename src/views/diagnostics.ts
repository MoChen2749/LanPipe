import { el } from "../ui/dom";
import { t } from "../i18n";
import { api } from "../api/tauri";
import { toast } from "../actions";
import { isAndroid } from "../platform";

interface InterfaceRow {
  name: string;
  ip: string;
  netmask: string;
  prefix: number;
  shortId: string;
}

interface Diagnostics {
  version: string;
  osBuild: number;
  builtAt?: number;
  webviewVersion?: string;
  transparencyRegressed?: boolean;
  backdrop: string;
  hardwareAcceleration?: string;
  configPath?: string | null;
  stateDir: string;
  journalCount: number;
  listen: { udp?: number; tcp?: number };
  discovery: boolean;
  streams: number;
  downloadDir: string;
  shortId?: string;
  deviceId: string;
  interfaces: InterfaceRow[];
  peers: { id: string; name: string; addr: string; shortId: string }[];
  firewall: boolean;
}

interface DiscoveryDiag {
  running: boolean;
  udpPort: number;
  rxPackets: number;
  rxParsed: number;
  announceRounds: number;
  txErrors: number;
  peerCount: number;
  localAddrs: string[];
  wifiIface: string | null;
}

/** Android 上 WebView 内核版本只能从 UA 里读（桌面端由 Rust 侧读取 Edge WebView2）。 */
function webviewLabel(desktopVersion?: string): string {
  if (!isAndroid) return desktopVersion || "-";
  const match = /(Chrome|Chromium)\/([\d.]+)/.exec(navigator.userAgent);
  return match ? `${match[1]} ${match[2]}` : "未知";
}

const row = (label: string, value: string) =>
  el("div", { class: "diag-row" }, el("span", { class: "diag-label", text: label }), el("span", { class: "diag-value", text: value }));

const band = (title: string, ...children: (Node | string)[]) =>
  el("section", { class: "card diagnostics-card" }, el("div", { class: "card-head" }, el("span", { class: "card-title", text: title })), ...children);

export function mountDiagnostics(container: HTMLElement): () => void {
  let disposed = false;

  const build = async () => {
    let data: Diagnostics | null = null;
    let disc: DiscoveryDiag | null = null;
    let netPerm = "";
    let storage: { granted: boolean; supported: boolean; legacy: boolean; sdk: number } | null = null;
    let deviceName: { name: string; source: string } | null = null;
    let error = "";
    try {
      data = await api.diagnostics();
    } catch (err) {
      error = String(err);
    }
    try {
      disc = await api.discoveryDiag();
    } catch {
      disc = null;
    }
    if (isAndroid) {
      try {
        netPerm = await api.androidLocalNetworkStatus();
      } catch {
        netPerm = "unknown";
      }
      try {
        storage = await api.androidAllFilesAccess();
      } catch {
        storage = null;
      }
      try {
        deviceName = await api.androidDeviceName();
      } catch {
        deviceName = null;
      }
    }
    if (disposed) return;
    container.replaceChildren();

    const head = el(
      "div",
      { class: "page-head" },
      el("h1", { class: "page-title", text: t("diagnostics.title") }),
      el("div", { class: "page-actions" }, el("button", { class: "btn ghost small", type: "button", onclick: refresh, title: t("diagnostics.refresh") }, t("diagnostics.refresh"))),
    );

    if (error || !data) {
      container.append(
        el("div", { class: "diagnostics-view" }, head, band(t("diagnostics.error"), row(t("diagnostics.errorHint"), error))),
      );
      return;
    }

    const view = el("div", { class: "diagnostics-view" }, head);

    view.append(
      band(
        t("diagnostics.overview"),
        row(t("diagnostics.version"), data.version),
        row(t("diagnostics.osBuild"), String(data.osBuild)),
    row(t("diagnostics.builtAt"), data.builtAt ? new Date(data.builtAt * 1000).toLocaleString() : "-"),
        row(t("diagnostics.webview"), webviewLabel(data.webviewVersion)),
        ...(isAndroid && deviceName
          ? [
              row(t("diagnostics.deviceName"), deviceName.name),
              row(t("diagnostics.deviceNameSource"), deviceName.source),
            ]
          : []),
        ...(isAndroid
          ? []
          : [
              row(
                t("diagnostics.transparency"),
                data.transparencyRegressed
                  ? t("diagnostics.transparencyFallback")
                  : t("diagnostics.transparencyOk"),
              ),
              row(t("diagnostics.backdrop"), data.backdrop || "none"),
            ]),
        row(
          t("diagnostics.hardwareAcceleration"),
          data.hardwareAcceleration === "disabled"
            ? t("diagnostics.hwDisabled")
            : t("diagnostics.hwEnabled"),
        ),
        row(t("diagnostics.shortId"), `#${data.shortId ?? "000"}`),
        row(t("diagnostics.deviceId"), data.deviceId),
        row(t("diagnostics.config"), data.configPath ?? "-"),
        row(t("diagnostics.stateDir"), `${data.stateDir}（${data.journalCount} ${t("diagnostics.journals")}）`),
      ),
      band(
        t("diagnostics.network"),
        ...(data.interfaces.length
          ? data.interfaces.map((iface) =>
              el(
                "div",
                { class: "diag-row" },
                el("span", { class: "diag-label", text: iface.name }),
                el("span", { class: "diag-value", text: `${iface.ip}/${iface.prefix} · ${iface.netmask} · #${iface.shortId}` }),
              ),
            )
          : [row(t("diagnostics.network"), t("diagnostics.noInterface"))]),
        row(t("diagnostics.ports"), `UDP ${data.listen.udp ?? "-"} / TCP ${data.listen.tcp ?? "-"}`),
        row(t("diagnostics.discovery"), data.discovery ? t("diagnostics.on") : t("diagnostics.off")),
        row(t("diagnostics.streams"), String(data.streams)),
        // 防火墙是 Windows 专属行
        ...(isAndroid
          ? []
          : [row(t("diagnostics.firewall"), data.firewall ? t("settings.firewallOk") : t("settings.firewallNone"))]),
        row(t("diagnostics.downloadDir"), data.downloadDir),
        ...(isAndroid && storage
          ? [
              row(
                t("diagnostics.storageAccess"),
                !storage.supported && !storage.legacy
                  ? t("diagnostics.storageUnsupported")
                  : storage.granted
                    ? t("diagnostics.storageGranted")
                    : t("diagnostics.storageDenied"),
              ),
            ]
          : []),
      ),
      band(
        t("diagnostics.discoveryCard"),
        ...(disc
          ? [
              row(t("diagnostics.discoveryState"), disc.running ? t("diagnostics.on") : t("diagnostics.off")),
              row(t("diagnostics.discoveryRx"), `${disc.rxPackets} / ${disc.rxParsed}`),
              row(t("diagnostics.discoveryRounds"), String(disc.announceRounds)),
              row(t("diagnostics.discoveryTxErrors"), `${disc.txErrors}`),
              row(t("diagnostics.discoveryPeers"), String(disc.peerCount)),
              row(t("diagnostics.discoveryAddrs"), disc.localAddrs.join(", ") || "-"),
              ...(isAndroid
                ? [row(t("diagnostics.discoveryWifi"), disc.wifiIface ?? t("diagnostics.discoveryNoWifi"))]
                : []),
              ...(isAndroid
                ? [
                    row(
                      t("diagnostics.localNetworkPermission"),
                      netPerm === "granted"
                        ? t("diagnostics.locNetGranted")
                        : netPerm === "denied"
                          ? t("diagnostics.locNetDenied")
                          : netPerm === "not_required"
                            ? t("diagnostics.locNetNotRequired")
                            : "-",
                    ),
                  ]
                : []),
            ]
          : [row(t("diagnostics.discoveryState"), t("diagnostics.off"))]),
      ),
      band(
        t("diagnostics.peers"),
        ...(data.peers.length
          ? data.peers.map((peer) =>
              el(
                "div",
                { class: "diag-row" },
                el("span", { class: "diag-label", text: peer.name }),
                el("span", { class: "diag-value", text: `#${peer.shortId} · ${peer.addr}` }),
              ),
            )
          : [row(t("diagnostics.peers"), t("diagnostics.noPeers"))]),
      ),
    );

    const copy = el(
      "button",
      {
        class: "btn primary",
        type: "button",
        onclick: () => {
          void navigator.clipboard
            .writeText(JSON.stringify({ ...data, discoveryDiag: disc }, null, 2))
            .then(() => toast(t("diagnostics.copied")))
            .catch((err) => toast(String(err)));
        },
      },
      t("diagnostics.copy"),
    );
    view.append(el("div", { class: "page-actions" }, copy));
    container.append(view);
  };

  const refresh = () => {
    void build();
  };

  refresh();
  return () => {
    disposed = true;
  };
}
