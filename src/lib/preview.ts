// 文件名与文件内容可能采用不同的编码。只按内容识别图片，标记语言始终显示为纯文本。
export const TEXT_ENCODINGS = ["UTF-8", "GB18030", "Big5", "UTF-16LE", "UTF-16BE", "Shift_JIS", "EUC-KR"];
const TEXT_LIMIT = 512 * 1024;

export type PreviewContent =
  | { kind: "image"; blob: Blob }
  | { kind: "pdf"; data: ArrayBuffer }
  | { kind: "text"; bytes: Uint8Array; encoding: string; truncated: boolean }
  | { kind: "message"; message: string };

export function getPreviewContent(data: ArrayBuffer): PreviewContent {
  if (!data.byteLength) return { kind: "message", message: "这是一个空文件" };
  const bytes = new Uint8Array(data, 0, Math.min(data.byteLength, TEXT_LIMIT));
  const header = String.fromCharCode(...bytes.subarray(0, 12));
  if (/^%PDF-\d\.\d[\r\n]/.test(header)) return { kind: "pdf", data };
  const image = (type: string): PreviewContent => ({
    kind: "image",
    blob: new Blob([data], { type }),
  });
  if (header.startsWith("\x89PNG\r\n\x1a\n")) return image("image/png");
  if (header.startsWith("\xff\xd8\xff")) return image("image/jpeg");
  if (header.startsWith("GIF87a") || header.startsWith("GIF89a")) return image("image/gif");
  if (header.startsWith("RIFF") && header.endsWith("WEBP")) return image("image/webp");
  if (header.startsWith("BM") && bytes[6] === 0 && bytes[7] === 0) return image("image/bmp");

  const truncated = data.byteLength > bytes.length;
  const text = (encoding: string): PreviewContent => ({ kind: "text", bytes, encoding, truncated });
  if (header.startsWith("\xff\xfe")) return text("UTF-16LE");
  if (header.startsWith("\xfe\xff")) return text("UTF-16BE");
  const unsupported = { kind: "message", message: "暂不支持预览此文件类型" } as const;
  if (header.startsWith("%PDF-") || bytes.some((b) => b < 9 || (b > 13 && b < 32))) {
    return unsupported;
  }
  // 大文本可能恰好截断在多字节字符中间，不显示不完整的尾字符。
  for (const encoding of ["UTF-8", "GB18030", "Big5", "Shift_JIS", "EUC-KR"]) {
    try {
      new TextDecoder(encoding, { fatal: true }).decode(bytes, { stream: truncated });
      return text(encoding);
    } catch {
      // 尝试下一种编码
    }
  }
  return unsupported;
}
