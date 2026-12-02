/**
 * 旧版 WebView 兼容层。
 *
 * Android 10 / MIUI 12 等设备仍可能停留在 WebView 83（Chrome 83）：
 * - `Element.replaceChildren` 需要 Chrome 86；
 * - `String.prototype.replaceAll` 需要 Chrome 85。
 *
 * 前端大量使用这两个 API，缺失时会在首屏渲染阶段抛 TypeError，表现为整页白屏。
 * 这里在其它模块之前执行，补上等价实现；不使用可选链/空值合并之外的语法。
 */

type ReplaceChildrenFn = (this: Element, ...nodes: (Node | string)[]) => void;

const elementProto = Element.prototype as unknown as {
  replaceChildren?: ReplaceChildrenFn;
};

if (typeof elementProto.replaceChildren !== "function") {
  elementProto.replaceChildren = function (this: Element, ...nodes: (Node | string)[]) {
    while (this.firstChild) this.removeChild(this.firstChild);
    for (const node of nodes) {
      this.append(typeof node === "string" ? document.createTextNode(node) : node);
    }
  };
}

const stringProto = String.prototype as unknown as {
  replaceAll?: (search: string | RegExp, replacement: string) => string;
};

if (typeof stringProto.replaceAll !== "function") {
  stringProto.replaceAll = function (this: string, search: string | RegExp, replacement: string) {
    if (search instanceof RegExp) {
      const flags = search.flags.includes("g") ? search.flags : `${search.flags}g`;
      return this.replace(new RegExp(search.source, flags), replacement);
    }
    return this.split(search).join(replacement);
  };
}
