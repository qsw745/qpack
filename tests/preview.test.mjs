// 使用支持直接导入 TypeScript 的 Node.js 运行 node --test tests/preview.test.mjs
import { strict as assert } from "node:assert";
import { test } from "node:test";
import { getPreviewContent } from "../src/lib/preview.ts";

const utf8 = (s) => new TextEncoder().encode(s).buffer;
function asText(content) {
  assert.equal(content.kind, "text");
  return new TextDecoder(content.encoding).decode(content.bytes, { stream: content.truncated });
}

test("中文、带 BOM 的 UTF-16 和 GBK 内容可独立于文件名编码识别", () => {
  assert.equal(asText(getPreviewContent(utf8("安装与试用说明\n中文"))), "安装与试用说明\n中文");
  assert.equal(asText(getPreviewContent(Uint8Array.of(0xff, 0xfe, 0x2d, 0x4e).buffer)), "中");
  assert.equal(asText(getPreviewContent(Uint8Array.of(0xd6, 0xd0, 0xce, 0xc4).buffer)), "中文");
});

test("空文件、二进制和 PDF 不显示为乱码", () => {
  for (const data of [new ArrayBuffer(0), Uint8Array.of(0, 1, 2).buffer, utf8("%PDF-1.4")]) {
    assert.equal(getPreviewContent(data).kind, "message");
  }
});

test("图片按内容识别，HTML 和 SVG 保持纯文本", () => {
  const image = getPreviewContent(Uint8Array.of(137, 80, 78, 71, 13, 10, 26, 10).buffer);
  assert.equal(image.kind, "image");
  assert.equal(image.blob.type, "image/png");
  for (const markup of ["<p>说明</p>", "<svg><text>文字</text></svg>"]) {
    assert.equal(asText(getPreviewContent(utf8(markup))), markup);
  }
});

test("长文本截断时不会出现半个中文字符或错误切换编码", () => {
  const prefix = "a".repeat(512 * 1024 - 1);
  const content = getPreviewContent(utf8(prefix + "中文"));
  assert.equal(content.truncated, true);
  assert.equal(content.encoding, "UTF-8");
  assert.equal(asText(content), prefix);
});

test("有效 PDF 在离线查看器中打开，残缺的 PDF 标识仍有错误提示", () => {
  const pdf = utf8("%PDF-1.7\n1 0 obj\n<<>>\nendobj\n%%EOF");
  assert.equal(getPreviewContent(pdf).kind, "pdf");
  assert.equal(getPreviewContent(utf8("%PDF-1.7")).kind, "message");
});
