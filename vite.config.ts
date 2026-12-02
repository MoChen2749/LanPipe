import { defineConfig } from "vite";

// Tauri 在开发模式下从固定端口加载前端
export default defineConfig({
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**", "**/crates/**"] }
  },
  build: {
    // Android 10 / MIUI 12 等设备的 WebView 可能仍是 Chrome 83，
    // 目标定在 chrome83 让 esbuild 把新语法降级；运行期缺失的 DOM API 由 src/compat.ts 补齐。
    target: "chrome83",
    cssTarget: "chrome83",
    outDir: "dist",
    emptyOutDir: true
  }
});
