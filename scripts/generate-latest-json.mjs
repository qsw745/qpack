#!/usr/bin/env node
// 从本地已签名的正式包生成清单。用法见 CODE_SIGNING.md。
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { parseArgs } from "node:util";

const { values: args } = parseArgs({
  options: {
    dir: { type: "string", default: "website/releases" },
    "base-url": { type: "string" },
    notes: { type: "string" },
  },
});
const config = JSON.parse(fs.readFileSync("src-tauri/tauri.conf.json", "utf8"));
const { version } = JSON.parse(fs.readFileSync("package.json", "utf8"));
if (version !== config.version) throw new Error("前端与 Tauri 版本号不同");
const base = args["base-url"] || `https://github.com/qsw745/qpack/releases/download/v${version}`;
const url = new URL(base.endsWith("/") ? base : base + "/");
if (url.protocol !== "https:") throw new Error("正式更新包必须使用 HTTPS");
const exe = `QPack_${version}_x64-setup.exe`;
const files = {
  "darwin-aarch64": "QPack_aarch64.app.tar.gz",
  "darwin-x86_64": "QPack_x64.app.tar.gz",
  "windows-x86_64": exe,
  "windows-x86_64-nsis": exe,
  "windows-x86_64-msi": `QPack_${version}_x64_zh-CN.msi`,
};
const platforms = {};
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "qpack-verify-"));
try {
  const pub = path.join(tmp, "updater.pub");
  const sig = path.join(tmp, "archive.minisig");
  fs.writeFileSync(pub, Buffer.from(config.plugins.updater.pubkey, "base64"));
  for (const [platform, name] of Object.entries(files)) {
    const archive = path.join(args.dir, name);
    const signature = fs.readFileSync(archive + ".sig", "utf8").trim();
    const decoded = Buffer.from(signature, "base64").toString("utf8");
    fs.writeFileSync(sig, decoded);
    execFileSync("minisign", ["-V", "-p", pub, "-m", archive, "-x", sig]);
    const comment = decoded.split("\n").find(line => line.startsWith("trusted comment: "));
    if (!comment?.split("\t").includes(`version:${version}`) ||
        !comment.split("\t").includes(`file:${name}`)) {
      throw new Error(`签名中的文件名或版本与目标不符 ${name}`);
    }
    platforms[platform] = { signature, url: new URL(name, url).href };
  }
  const manifest = {
    version,
    notes: args.notes || `QPack v${version} 更新`,
    pub_date: new Date().toISOString(),
    platforms,
  };
  const output = path.join(args.dir, "latest.json");
  fs.writeFileSync(output + ".tmp", JSON.stringify(manifest, null, 2) + "\n");
  fs.renameSync(output + ".tmp", output);
  console.log("已验证并生成", output);
} finally {
  fs.rmSync(tmp, { recursive: true, force: true });
}
