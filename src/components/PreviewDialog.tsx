import { lazy, Suspense, useEffect, useRef, useState } from "react";
import {
  ArrowLeft, ArrowRight, FileArchive, FileImage, FileText, FolderOutput, Loader2,
  Maximize, Minus, Plus, X,
} from "lucide-react";
import { api, errorCode, errorMessage, formatBytes } from "../lib/api";
import { canEnterArchive } from "../lib/archiveBrowser";
import { closeArchiveSession, enterNestedArchive, openNestedArchive } from "../lib/nestedArchives";
import { getPreviewContent, TEXT_ENCODINGS, type PreviewContent } from "../lib/preview";
import type { ArchiveEntry, ArchiveInfo } from "../types/archive";
import { PasswordModal } from "./PasswordModal";

const PdfPreview = lazy(() => import("./PdfPreview"));
const iconButton = "shrink-0 cursor-pointer rounded-md p-1.5 text-zinc-500 hover:bg-zinc-100 focus-visible:outline-blue-500 disabled:cursor-default disabled:opacity-35 dark:text-zinc-300 dark:hover:bg-zinc-800";

interface PreviewDialogProps {
  archive: ArchiveInfo;
  entry: ArchiveEntry;
  previous?: ArchiveEntry;
  next?: ArchiveEntry;
  onNavigate: (entry: ArchiveEntry) => void;
  onClose: () => void;
  onExtract: () => void;
}

type PreviewState =
  | { kind: "loading" }
  | { kind: "password"; retry: boolean }
  | PreviewContent;

function ImagePreview({ blob, name }: { blob: Blob; name: string }) {
  const [src, setSrc] = useState<string>();
  const [failed, setFailed] = useState(false);
  const [width, setWidth] = useState(0);
  const [zoom, setZoom] = useState<number | null>(null);
  const image = useRef<HTMLImageElement>(null);
  useEffect(() => {
    const url = URL.createObjectURL(blob);
    setSrc(url);
    return () => URL.revokeObjectURL(url);
  }, [blob]);
  if (failed) return <p>无法显示这张图片</p>;

  const scale = (factor: number) => {
    const current = zoom ?? (image.current?.clientWidth || width) / width;
    setZoom(Math.max(0.025, Math.min(8, current * factor)));
  };

  return (
    <div className="flex h-full w-full flex-col bg-zinc-100 dark:bg-zinc-900">
      <div className="flex min-h-0 flex-1 overflow-auto p-3">
        <img
          ref={image}
          src={src}
          alt={name}
          onLoad={(e) => setWidth(e.currentTarget.naturalWidth)}
          onError={() => setFailed(true)}
          className={zoom === null ? "m-auto max-h-full max-w-full object-contain" : "m-auto h-auto max-w-none shrink-0"}
          style={zoom === null ? undefined : { width: width * zoom }}
        />
      </div>
      <div className="flex items-center justify-center gap-2 border-t border-zinc-200 bg-white py-1.5 text-xs dark:border-zinc-800 dark:bg-zinc-950">
        <button type="button" disabled={!width || zoom === 0.025} onClick={() => scale(0.8)} title="缩小" className={iconButton}><Minus className="h-4 w-4" /></button>
        <button type="button" onClick={() => setZoom(1)} title="原始尺寸" className={iconButton}>
          {zoom === null ? "原始尺寸" : `${Math.round(zoom * 100)}%`}
        </button>
        <button type="button" disabled={!width || zoom === 8} onClick={() => scale(1.25)} title="放大" className={iconButton}><Plus className="h-4 w-4" /></button>
        <button type="button" onClick={() => setZoom(null)} title="适应窗口" className={`${iconButton} inline-flex items-center gap-1`}>
          <Maximize className="h-3.5 w-3.5" />适应窗口
        </button>
      </div>
    </div>
  );
}

export function PreviewDialog({ archive, entry, previous, next, onNavigate, onClose, onExtract }: PreviewDialogProps) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [state, setState] = useState<PreviewState>({ kind: "loading" });
  const nested = canEnterArchive(entry.name);
  // 外层条目密码与内层包头密码可能不同。重试内层时复用已提取的临时文件。
  const pendingPath = useRef<string | undefined>(undefined);
  const generation = useRef(0);

  async function load(password?: string) {
    const id = ++generation.current;
    const pending = pendingPath.current;
    setState({ kind: "loading" });
    try {
      if (nested) {
        const path = pending ?? await openNestedArchive(archive, entry, password);
        if (id !== generation.current) {
          if (!pending) closeArchiveSession(path);
          return;
        }
        pendingPath.current = path;
        const info = await api.inspectArchive(path, "auto", pending ? password : undefined);
        if (id !== generation.current) return;
        pendingPath.current = undefined;
        onClose();
        enterNestedArchive(archive, info);
      } else {
        const bytes = await api.previewEntry(archive, entry, password);
        if (id === generation.current) setState(getPreviewContent(bytes));
      }
    } catch (err) {
      if (id !== generation.current) return;
      if (errorCode(err) === "password_required") {
        setState({ kind: "password", retry: !!password && pending === pendingPath.current });
      } else {
        setState({ kind: "message", message: errorMessage(err) });
      }
    }
  }

  useEffect(() => {
    const modal = dialog.current!;
    modal.showModal();
    if (entry.encrypted) setState({ kind: "password", retry: false });
    else {
      // 严格模式下的首次试挂载会立即卸载，不应重复提取内层压缩包。
      const id = generation.current;
      queueMicrotask(() => { if (id === generation.current) void load(); });
    }
    return () => {
      ++generation.current;
      if (pendingPath.current) closeArchiveSession(pendingPath.current);
      pendingPath.current = undefined;
      modal.close();
    };
  }, [archive, entry]);

  const Icon = nested ? FileArchive : state.kind === "image" ? FileImage : FileText;
  const loading = <><Loader2 className="h-4 w-4 animate-spin text-blue-600" />正在读取文件…</>;
  return (
    <dialog
      ref={dialog}
      aria-label={`预览 ${entry.name}`}
      onCancel={onClose}
      onKeyDown={(event) => {
        if ((event.target as HTMLElement).matches("input, textarea, select") || event.nativeEvent.isComposing || state.kind === "password") return;
        const move = event.key === "ArrowLeft" ? previous : event.key === "ArrowRight" ? next : undefined;
        if (move && !event.repeat) {
          event.preventDefault();
          onNavigate(move);
        }
      }}
      onClick={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
      className="m-auto max-h-none max-w-none bg-transparent text-zinc-800 outline-none backdrop:bg-black/30 dark:text-zinc-100"
    >
      {state.kind === "password" ? (
        <PasswordModal
          open
          title={state.retry ? "密码错误，请重新输入" : pendingPath.current ? "请输入内层压缩包的密码" : `请输入密码以预览「${entry.name.slice(0, 80)}」`}
          onCancel={onClose}
          onConfirm={load}
        />
      ) : (
        <div className="flex h-[84vh] max-h-[850px] w-[88vw] max-w-[960px] flex-col overflow-hidden rounded-2xl border border-zinc-200 bg-white shadow-2xl dark:border-zinc-700 dark:bg-zinc-950">
          <header className="flex items-center gap-2.5 border-b border-zinc-200 px-4 py-2.5 text-sm dark:border-zinc-800">
            <Icon className="h-4 w-4 shrink-0 text-blue-500" />
            <h2 className="truncate font-semibold" title={entry.path}>{entry.name}</h2>
            <span className="shrink-0 text-xs text-zinc-500 dark:text-zinc-400">{formatBytes(entry.size)}</span>
            <div className="ml-auto flex items-center gap-1">
              {(previous || next) && (
                <>
                  <button type="button" title="上一个文件 (←)" disabled={!previous} onClick={() => previous && onNavigate(previous)} className={iconButton}>
                    <ArrowLeft className="h-4 w-4" />
                  </button>
                  <button type="button" title="下一个文件 (→)" disabled={!next} onClick={() => next && onNavigate(next)} className={iconButton}>
                    <ArrowRight className="h-4 w-4" />
                  </button>
                </>
              )}
              <button type="button" aria-label="关闭预览" title="关闭预览 (Esc)" onClick={onClose} className={iconButton}>
                <X className="h-4 w-4" />
              </button>
            </div>
          </header>

          <div className="flex min-h-0 flex-1 items-center justify-center gap-2 text-sm text-zinc-500 dark:text-zinc-400">
            {state.kind === "loading" && loading}
            {state.kind === "message" && (
              <p role="status" className="max-h-full overflow-auto px-6 text-center break-all">{state.message}</p>
            )}
            {state.kind === "image" && <ImagePreview blob={state.blob} name={entry.name} />}
            {state.kind === "pdf" && (
              <Suspense fallback={loading}>
                <PdfPreview data={state.data} onClose={onClose} />
              </Suspense>
            )}
            {state.kind === "text" && (
              <textarea
                readOnly
                aria-label="文件内容"
                spellCheck={false}
                value={new TextDecoder(state.encoding).decode(state.bytes, { stream: state.truncated })}
                className="h-full w-full resize-none px-6 py-5 font-mono text-[14px] leading-6 text-zinc-800 outline-none select-text dark:text-zinc-100"
              />
            )}
          </div>

          <footer className="flex items-center gap-3 border-t border-zinc-200 bg-zinc-50 px-4 py-2.5 text-xs text-zinc-500 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-400">
            {state.kind === "text" && (
              <>
                <select
                  aria-label="文本编码"
                  value={state.encoding}
                  onChange={(e) => setState({ ...state, encoding: e.target.value })}
                  className="cursor-pointer rounded-md border border-zinc-200 bg-white px-2 py-1 dark:border-zinc-700 dark:bg-zinc-950"
                >
                  {TEXT_ENCODINGS.map((enc) => <option key={enc}>{enc}</option>)}
                </select>
                {state.truncated && <span>仅显示前 {formatBytes(state.bytes.length)}</span>}
              </>
            )}
            <button
              type="button"
              onClick={onExtract}
              className="ml-auto inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-zinc-200 bg-white px-3 py-1.5 font-medium text-zinc-700 hover:border-blue-300 hover:text-blue-600 dark:border-zinc-700 dark:bg-zinc-800 dark:text-zinc-200"
            >
              <FolderOutput className="h-3.5 w-3.5" />解压此文件…
            </button>
          </footer>
        </div>
      )}
    </dialog>
  );
}
