import { strict as assert } from "node:assert";
import { test } from "node:test";
import {
  adjacentPreview, buildDirectoryItems, canEnterArchive, directoryView, invertedSelection,
  parentDirectory, searchView,
} from "../src/lib/archiveBrowser.ts";
import { getPreviewContent } from "../src/lib/preview.ts";

function entry(path, index, flags = {}) {
  const isDir = path.endsWith("/");
  return {
    name: path.replace(/\/$/, "").split("/").at(-1),
    path, index, isDir, modified: null, encrypted: false,
    size: isDir ? 0 : 8, compressedSize: isDir ? 0 : 5, ...flags,
  };
}

const entries = [
  entry("应用/安装说明.txt", 0),
  entry("应用/文档/guide.txt", 1, { encrypted: true }),
  entry("其他/guide.txt", 2),
  entry("应用/文档/", 3),
  entry("图标.png", 4),
  entry("空目录/", 5),
];

test("隐式目录汇总后代文件数量、大小和加密标志，不重复计入显式目录", () => {
  const items = buildDirectoryItems(entries, "", "");
  const folder = items.find((row) => row.path === "应用");
  assert.equal(folder.childCount, 2);
  assert.equal(folder.size, 16);
  assert.equal(folder.compressedSize, 10);
  assert.equal(folder.encrypted, true);
  assert.equal(items.length, 4);
});

test("空目录可进入，列表不重复显示自身或同名前缀目录", () => {
  const items = buildDirectoryItems([...entries, entry("空目录二/文件", 6)], "空目录", "");
  assert.deepEqual(items, []);
});

test("跨目录搜索忽略大小写和首尾空格，同名条目仍保留各自的路径与索引", () => {
  const hits = buildDirectoryItems(entries, "其他", "  GUIde ");
  assert.deepEqual(hits.map((h) => h.name), ["应用/文档/guide.txt", "其他/guide.txt"]);
  assert.deepEqual(hits.map((h) => h.entry.index), [1, 2]);
});

test("从搜索结果进入目录时同步清除查询和隐藏选中项", () => {
  const [directory] = buildDirectoryItems(entries, "其他", "文档").filter((e) => e.isDir);
  const state = { ...searchView("文档"), selectedPaths: new Set(["图标.png"]), ...directoryView(directory.path) };
  assert.equal(state.searchQuery, "");
  assert.deepEqual([...state.selectedPaths], []);
  const list = buildDirectoryItems(entries, state.currentDir, state.searchQuery);
  assert.deepEqual(list.map((item) => item.name), ["guide.txt"]);
});

test("切换搜索条件不会把旧选中项留给部分解压", () => {
  const state = { ...directoryView("应用", "应用/安装说明.txt"), ...searchView("guide") };
  assert.equal(state.currentDir, "应用");
  assert.deepEqual([...state.selectedPaths], []);
});

test("搜索结果定位及返回上级只保留定位条目", () => {
  const path = "应用/文档/guide.txt";
  const view = directoryView(parentDirectory(path), path);
  assert.equal(view.currentDir, "应用/文档");
  assert.deepEqual([...view.selectedPaths], [path]);
  assert.equal(parentDirectory(view.currentDir), "应用");
  assert.equal(parentDirectory("应用"), "");
  assert.equal(parentDirectory(""), "");
});

test("反选只覆盖当前结果，连续反选还原可见项", () => {
  const items = buildDirectoryItems(entries, "", "guide");
  const once = invertedSelection(items, new Set(["图标.png", "应用/文档/guide.txt"]));
  assert.deepEqual(once, ["其他/guide.txt"]);
  assert.deepEqual(invertedSelection(items, new Set(once)), ["应用/文档/guide.txt"]);
});

test("预览左右切换遵循显示顺序，跳过目录和内层归档", () => {
  const list = buildDirectoryItems([entry("A.txt", 5),entry("空/", 3),entry("包.ZIP", 1),entry("B.pdf", 2)], "", "");
  assert.equal(adjacentPreview(list, 5, 1).index, 2);
  assert.equal(adjacentPreview(list, 2, -1).index, 5);
  assert.equal(adjacentPreview(list, 5, -1), undefined);
  assert.equal(adjacentPreview(list, 2, 1), undefined);
  assert.equal(adjacentPreview(list, 12, 1), undefined);
});

test("分卷和普通文件不会当成完整内层归档", () => {
  for (const name of ["A.ZIP", "资料.7z", "库.rar", "包.TAR", "包.tar.gz", "包.tbz2", "包.tar.xz", "包.tzst"]) {
    assert(canEnterArchive(name));
  }
  for (const name of ["A.zip.001", "A.7z.002", "资料.zip.txt", "安装.dmg", "sample.pdf"]) {
    assert(!canEnterArchive(name));
  }
});

test("十万文件虚拟目录聚合和精确搜索不会遗漏末项", () => {
  const rows = Array.from({ length: 100000 }, (_, i) => entry("目录/" + i + ".txt", i));
  assert.equal(buildDirectoryItems(rows, "", "")[0].childCount, rows.length);
  assert.equal(buildDirectoryItems(rows, "", "99999.txt")[0].entry.index, rows.length - 1);
});

test("内容识别 JPEG、GIF、WebP 和 BMP，原始字节保持不变", async () => {
  for (const [mime, bytes] of [
    ["image/jpeg", [255,216,255,224]],
    ["image/gif", [...Buffer.from("GIF89a")]],
    ["image/webp", [...Buffer.from("RIFF1234WEBP")]],
    ["image/bmp", [66,77,1,2,3,4,0,0]],
  ]) {
    const data = Uint8Array.from(bytes).buffer;
    const result = getPreviewContent(data);
    assert.equal(result.kind, "image");
    assert.equal(result.blob.type, mime);
    assert.deepEqual(await result.blob.arrayBuffer(), data);
  }
});

test("PDF 识别保留完整文件缓冲区，跨过文本截断边界", () => {
  const data = new Uint8Array(1024*1024);
  data.set(new TextEncoder().encode("%PDF-2.0\r\n"));
  const result = getPreviewContent(data.buffer);
  assert.equal(result.kind, "pdf");
  assert.equal(result.data, data.buffer);
});
