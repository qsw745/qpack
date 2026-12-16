import { useEffect, useRef, useState } from "react";
import { ChevronLeft, ChevronRight, Loader2, Maximize, Minus, Plus } from "lucide-react";
import {
  getDocument, GlobalWorkerOptions, PasswordResponses, type PDFDocumentProxy, type RenderTask,
} from "pdfjs-dist/legacy/build/pdf.mjs";
import { PasswordModal } from "./PasswordModal";

const assets = new URL("/pdfjs/", document.baseURI).href;
GlobalWorkerOptions.workerSrc = assets + "worker.js";

const button = "inline-flex cursor-pointer items-center gap-1 rounded-md p-1.5 hover:bg-zinc-100 disabled:cursor-default disabled:opacity-30 dark:hover:bg-zinc-800";

interface Prompt {
  confirm: (value: string) => void;
  retry: boolean;
}

export default function PdfPreview({ data, onClose }: { data: ArrayBuffer; onClose: () => void }) {
  const panel = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const [pdf, setPdf] = useState<PDFDocumentProxy>();
  const [prompt, setPrompt] = useState<Prompt>();
  const [page, setPage] = useState(1);
  const [width, setWidth] = useState(0);
  const [zoom, setZoom] = useState<number | null>(null);
  const [scale, setScale] = useState(1);
  const [busy, setBusy] = useState(true);
  const [error, setError] = useState("");

  useEffect(() => {
    let active = true;
    // PDF.js 转移传入缓冲区的所有权，复制一份以支持严格模式下的重复挂载。
    const task = getDocument({
      data: new Uint8Array(data.slice(0)),
      cMapUrl: assets + "cmaps/",
      standardFontDataUrl: assets + "standard_fonts/",
      wasmUrl: assets + "wasm/",
      iccUrl: assets + "iccs/",
      enableXfa: false,
      maxImageSize: 32_000_000,
      canvasMaxAreaInBytes: 64 * 1024 * 1024,
    });
    task.onPassword = (confirm: Prompt["confirm"], reason: number) => {
      if (active) setPrompt({ confirm, retry: reason === PasswordResponses.INCORRECT_PASSWORD });
    };
    task.promise.then(
      (loaded) => { if (active) setPdf(loaded); },
      () => { if (active) setError("无法读取 PDF，请检查文件是否完整。"); },
    );
    return () => {
      active = false;
      void task.destroy().catch(() => {});
    };
  }, [data]);

  useEffect(() => {
    if (!panel.current) return;
    const observer = new ResizeObserver(([entry]) => setWidth(Math.floor(entry.contentRect.width)));
    observer.observe(panel.current);
    return () => observer.disconnect();
  }, []);

  useEffect(() => {
    const target = canvas.current;
    if (!pdf || !width || !target) return;
    let render: RenderTask | undefined;
    let active = true;
    setBusy(true);
    setError("");
    pdf.getPage(page).then(async (source) => {
      if (!active) return;
      const base = source.getViewport({ scale: 1 });
      const chosen = zoom ?? width / base.width;
      const bounds = source.getViewport({ scale: chosen });
      const density = Math.min(window.devicePixelRatio || 1, Math.sqrt(16_000_000 / (bounds.width * bounds.height)),
        8192 / bounds.width, 8192 / bounds.height);
      const viewport = source.getViewport({ scale: chosen * density });
      setScale(chosen);
      target.width = Math.max(1, Math.ceil(viewport.width));
      target.height = Math.max(1, Math.ceil(viewport.height));
      target.style.width = Math.round(bounds.width) + "px";
      target.style.height = Math.round(bounds.height) + "px";
      panel.current?.scrollTo(0, 0);
      render = source.render({ canvas: target, viewport });
      await render.promise;
      if (active) setBusy(false);
    }).catch(() => {
      if (active) setError("无法显示这一页，请尝试其他页面。");
    });
    return () => {
      active = false;
      render?.cancel();
    };
  }, [pdf, page, width, zoom]);

  return (
    <div className="flex h-full w-full flex-col bg-zinc-100 dark:bg-zinc-900">
      {prompt && (
        <PasswordModal
          open
          title={prompt.retry ? "PDF 密码错误，请重新输入" : "请输入 PDF 文档密码"}
          onCancel={onClose}
          onConfirm={(password) => {
            setPrompt(undefined);
            prompt.confirm(password);
          }}
        />
      )}
      <div className="relative min-h-0 flex-1">
        <div ref={panel} className="h-full w-full overflow-auto p-3">
          <canvas
            ref={canvas}
            aria-label={`PDF 第 ${page} 页`}
            className={`mx-auto block bg-white shadow-sm ${error || busy ? "invisible" : ""}`}
          />
        </div>
        {(error || busy) && (
          <div role="status" className="absolute inset-0 flex items-center justify-center gap-2">
            {error || <><Loader2 className="h-4 w-4 animate-spin text-blue-600" />正在读取 PDF…</>}
          </div>
        )}
      </div>
      {pdf && (
        <div className="flex items-center justify-center gap-2 border-t border-zinc-200 bg-white py-1.5 text-xs dark:border-zinc-800 dark:bg-zinc-950">
          <button className={button} type="button" title="上一页" disabled={page <= 1} onClick={() => setPage(page - 1)}><ChevronLeft className="h-4 w-4" /></button>
          <span className="tabular-nums">{page} / {pdf.numPages}</span>
          <button className={button} type="button" title="下一页" disabled={page >= pdf.numPages} onClick={() => setPage(page + 1)}><ChevronRight className="h-4 w-4" /></button>
          <span className="mx-1 h-4 w-px bg-zinc-200 dark:bg-zinc-700" />
          <button className={button} type="button" title="缩小" disabled={scale <= 0.1} onClick={() => setZoom(Math.max(0.1, scale * 0.8))}><Minus className="h-4 w-4" /></button>
          <button className={button} type="button" title="原始尺寸" onClick={() => setZoom(1)}>{Math.round(scale * 100)}%</button>
          <button className={button} type="button" title="放大" disabled={scale >= 6} onClick={() => setZoom(Math.min(6, scale * 1.25))}><Plus className="h-4 w-4" /></button>
          <button className={button} type="button" onClick={() => setZoom(null)}><Maximize className="h-3.5 w-3.5" />适应宽度</button>
        </div>
      )}
    </div>
  );
}
