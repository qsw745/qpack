import { defineConfig, type Plugin } from "vite";
import { readFileSync, readdirSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

const host = process.env.TAURI_DEV_HOST;

// PDF.js 运行时按名称加载 CMap、字体、解码器和 Worker，生产包和开发模式均只访问本地文件。
function offlinePdfAssets(): Plugin {
  const root = dirname(createRequire(import.meta.url).resolve("pdfjs-dist/package.json"));
  const assets = new Map([["pdfjs/worker.js", join(root, "legacy/build/pdf.worker.min.mjs")]]);
  for (const dir of ["cmaps", "standard_fonts", "wasm", "iccs"]) {
    for (const file of readdirSync(join(root, dir))) {
      if (!file.startsWith("LICENSE") && !file.startsWith("quickjs-")) {
        assets.set(`pdfjs/${dir}/${file}`, join(root, dir, file));
      }
    }
  }
  return {
    name: "offline-pdf-assets",
    generateBundle() {
      for (const [fileName, path] of assets) {
        this.emitFile({ type: "asset", fileName, source: readFileSync(path) });
      }
    },
    configureServer(server) {
      server.middlewares.use((request, response, next) => {
        const name = request.url?.split("?")[0].slice(1) ?? "";
        const path = assets.get(name);
        if (!path) return next();
        response.setHeader("Content-Type", name.endsWith(".js") ? "application/javascript" : name.endsWith(".wasm") ? "application/wasm" : "application/octet-stream");
        response.end(readFileSync(path));
      });
    },
  };
}

export default defineConfig({
  plugins: [react(), tailwindcss(), offlinePdfAssets()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      ignored: ["**/src-tauri/**"],
    },
  },
});
