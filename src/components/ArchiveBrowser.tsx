import { useEffect, useMemo, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import {
  ArrowUp,
  ArrowUpDown,
  ListChecks,
  FolderSearch,
  CheckSquare,
  ChevronRight,
  Copy,
  Eye,
  File,
  FileArchive,
  FileCode,
  FileImage,
  FileText,
  Folder,
  FolderOpen,
  FolderOutput,
  Home,
  Lock,
  Search,
  Sparkles,
  Square,
  X,
} from "lucide-react";
import { useAppStore } from "../stores/useAppStore";
import { formatBytes } from "../lib/api";
import type { ArchiveEntry } from "../types/archive";
import { PreviewDialog } from "./PreviewDialog";
import {
  adjacentPreview, buildDirectoryItems, canEnterArchive, directoryView, invertedSelection,
  parentDirectory, searchView, type DisplayItem,
} from "../lib/archiveBrowser";
import { parentArchives, returnToArchive } from "../lib/nestedArchives";

const nameOrder = new Intl.Collator("zh-CN", { numeric: true });

type SortKey = "name" | "size" | "modified";

interface ArchiveBrowserProps {
  onExtractFile: (entryPath: string) => void;
  onExtractSelected: () => void;
  onSmartExtractAll: () => void;
  onExtractHereAll: () => void;
  onExtractSubfolderAll: () => void;
  onExtractAllToFolder: () => void;
}

interface ContextMenuState {
  x: number;
  y: number;
  item: DisplayItem | null;
}

function getFileIcon(name: string, isDir: boolean) {
  if (isDir) return <Folder className="h-4 w-4 text-blue-500" />;
  const ext = name.split(".").pop()?.toLowerCase() ?? "";
  if (["png", "jpg", "jpeg", "gif", "webp", "svg", "bmp"].includes(ext)) {
    return <FileImage className="h-4 w-4 text-emerald-500" />;
  }
  if (["zip", "7z", "rar", "tar", "gz", "zst", "xz"].includes(ext)) {
    return <FileArchive className="h-4 w-4 text-amber-500" />;
  }
  if (
    ["ts", "tsx", "js", "jsx", "rs", "py", "go", "json", "toml", "yaml", "yml", "html", "css"].includes(
      ext
    )
  ) {
    return <FileCode className="h-4 w-4 text-indigo-500" />;
  }
  if (["md", "txt", "pdf", "doc", "docx", "csv"].includes(ext)) {
    return <FileText className="h-4 w-4 text-sky-500" />;
  }
  return <File className="h-4 w-4 text-zinc-400" />;
}

export function ArchiveBrowser({
  onExtractFile,
  onExtractSelected,
  onSmartExtractAll,
  onExtractHereAll,
  onExtractSubfolderAll,
  onExtractAllToFolder,
}: ArchiveBrowserProps) {
  const archive = useAppStore((s) => s.archive);
  const currentDir = useAppStore((s) => s.currentDir);
  const searchQuery = useAppStore((s) => s.searchQuery);
  const selectedPaths = useAppStore((s) => s.selectedPaths);
  const parents = parentArchives();
  const searchRef = useRef<HTMLInputElement>(null);
  const selectionAnchor = useRef<number | null>(null);
  const locatePath = useRef<string | null>(null);
  const toggleSelect = useAppStore((s) => s.toggleSelect);
  const selectAll = useAppStore((s) => s.selectAll);
  const clearSelection = useAppStore((s) => s.clearSelection);
  const showToast = useAppStore((s) => s.showToast);

  const [preview, setPreview] = useState<ArchiveEntry | null>(null);
  const [sortKey, setSortKey] = useState<SortKey>("name");
  const [sortAsc, setSortAsc] = useState(true);
  const [contextMenu, setContextMenu] = useState<ContextMenuState | null>(null);
  const scrollParentRef = useRef<HTMLDivElement>(null);

  function setCurrentDir(dir: string, locate?: string) {
    locatePath.current = locate ?? null;
    useAppStore.setState(directoryView(dir, locate));
    scrollParentRef.current?.focus({ preventScroll: true });
  }

  function setSearchQuery(query: string) {
    useAppStore.setState(searchView(query));
  }

  function goUp() {
    if (searchQuery) setSearchQuery("");
    else if (currentDir) setCurrentDir(parentDirectory(currentDir), currentDir);
    else if (parents.length) returnToArchive(parents.length - 1);
  }

  // 点击页面空白处、滚动或按 Esc 时关闭右键菜单
  useEffect(() => {
    if (!contextMenu) return;
    const close = () => setContextMenu(null);
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") close();
    };
    window.addEventListener("click", close);
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("blur", close);
    return () => {
      window.removeEventListener("click", close);
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("blur", close);
    };
  }, [contextMenu]);

  const items = useMemo(() => {
    if (!archive) return [];
    const list = buildDirectoryItems(archive.entries, currentDir, searchQuery);
    return list.sort((a, b) => {
      // 文件夹始终排在前面
      if (a.isDir !== b.isDir) return a.isDir ? -1 : 1;
      let cmp = 0;
      if (sortKey === "name") {
        cmp = nameOrder.compare(a.name, b.name);
      } else if (sortKey === "size") {
        cmp = a.size - b.size;
      } else {
        cmp = (a.modified ?? "").localeCompare(b.modified ?? "");
      }
      return sortAsc ? cmp : -cmp;
    });
  }, [archive, currentDir, searchQuery, sortKey, sortAsc]);

  const rowVirtualizer = useVirtualizer({
    count: items.length,
    getScrollElement: () => scrollParentRef.current,
    estimateSize: () => 38,
    overscan: 16,
  });

  useEffect(() => {
    selectionAnchor.current = null;
    const index = locatePath.current ? items.findIndex((item) => item.path === locatePath.current) : -1;
    locatePath.current = null;
    if (index >= 0) rowVirtualizer.scrollToIndex(index, { align: "center" });
    else scrollParentRef.current?.scrollTo(0, 0);
  }, [items, rowVirtualizer]);

  useEffect(() => {
    if (preview || contextMenu || !archive) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.isComposing || document.querySelector("dialog[open], [aria-modal=true]")) return;
      const view = useAppStore.getState();
      if (view.activeTask || view.compressModalOpen) return;
      const el = e.target as HTMLElement;
      if (el !== document.body && !scrollParentRef.current?.parentElement?.contains(el)) return;
      if (el === searchRef.current && e.key === "Escape") {
        setSearchQuery("");
        scrollParentRef.current?.focus();
        return;
      }
      if (el.matches("input, textarea, select, button") || el.isContentEditable) return;
      const mod = e.ctrlKey || e.metaKey;
      const key = e.key.toLowerCase();
      if (mod && key === "f") {
        searchRef.current?.focus();
        searchRef.current?.select();
      } else if (mod && key === "a") {
        selectAll(items.map((item) => item.path));
      } else if (mod && e.shiftKey && key === "i") {
        selectAll(invertedSelection(items, selectedPaths));
      } else if (key === "backspace" || (key === "arrowup" && (mod || e.altKey))) {
        goUp();
      } else if (key === "escape") {
        if (searchQuery) setSearchQuery("");
        else clearSelection();
      } else if (key === " " || key === "enter") {
        const item = items.find((candidate) => selectedPaths.has(candidate.path));
        if (!item || e.repeat) return;
        openItem(item);
      } else return;
      e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  if (!archive) return null;

  const breadcrumbs = currentDir ? currentDir.split("/").filter(Boolean) : [];
  const allSelected =
    items.length > 0 && items.every((item) => selectedPaths.has(item.path));

  function openItem(item: DisplayItem) {
    if (item.isDir) {
      setCurrentDir(item.path);
    } else if (item.entry) {
      setPreview(item.entry);
    }
  }

  const toggleSort = (key: SortKey) => {
    if (sortKey === key) {
      setSortAsc(!sortAsc);
    } else {
      setSortKey(key);
      setSortAsc(key === "name");
    }
  };

  const ratio =
    archive.totalUncompressedSize > 0
      ? Math.max(
          0,
          Math.round(
            (1 - archive.archiveSize / archive.totalUncompressedSize) * 100
          )
        )
      : 0;

  return (
    <div className="flex flex-1 flex-col overflow-hidden">
      {/* 二级工具条：面包屑导航 + 搜索框 */}
      <div className="flex items-center justify-between gap-4 border-b border-zinc-200/80 bg-zinc-50/70 px-4 py-2 dark:border-zinc-800 dark:bg-zinc-900/50">
        <div className="flex min-w-0 flex-1 items-center gap-1 overflow-x-auto text-xs">
          <button
            type="button"
            title="返回上一级 (⌫)"
            aria-label="返回上一级"
            disabled={!parents.length && !currentDir && !searchQuery}
            onClick={goUp}
            className="shrink-0 cursor-pointer rounded-md p-1.5 hover:bg-zinc-200/70 disabled:cursor-default disabled:opacity-35 dark:hover:bg-zinc-800"
          >
            <ArrowUp className="h-3.5 w-3.5" />
          </button>
          {parents.map((frame, index) => (
            <div key={frame.archive.path} className="flex shrink-0 items-center gap-1">
              <button
                title={frame.archive.fileName}
                onClick={() => returnToArchive(index)}
                type="button"
                className="max-w-28 cursor-pointer truncate rounded-md px-2 py-1 text-blue-600 hover:bg-blue-50 dark:text-blue-400 dark:hover:bg-blue-950"
              >
                {frame.archive.fileName}
              </button>
              <ChevronRight className="h-3.5 w-3.5 text-zinc-400" />
            </div>
          ))}
          <button
            type="button"
            onClick={() => setCurrentDir("")}
            className={`inline-flex shrink-0 cursor-pointer items-center gap-1 rounded-md px-2 py-1 transition ${
              breadcrumbs.length === 0
                ? "bg-white font-medium text-zinc-900 shadow-2xs dark:bg-zinc-800 dark:text-zinc-100"
                : "text-zinc-500 hover:bg-zinc-200/60 hover:text-zinc-800 dark:text-zinc-400 dark:hover:bg-zinc-800"
            }`}
          >
            <Home className="h-3.5 w-3.5" />
            <span title={archive.fileName} className="max-w-36 truncate">{parents.length ? archive.fileName : "根目录"}</span>
          </button>

          {breadcrumbs.map((seg, idx) => {
            const target = breadcrumbs.slice(0, idx + 1).join("/");
            const isLast = idx === breadcrumbs.length - 1;
            return (
              <div key={target} className="flex shrink-0 items-center gap-1">
                <ChevronRight className="h-3.5 w-3.5 text-zinc-400" />
                <button
                  type="button"
                  onClick={() => setCurrentDir(target)}
                  className={`cursor-pointer rounded-md px-2 py-1 transition ${
                    isLast
                      ? "bg-white font-medium text-zinc-900 shadow-2xs dark:bg-zinc-800 dark:text-zinc-100"
                      : "text-zinc-500 hover:bg-zinc-200/60 hover:text-zinc-800 dark:text-zinc-400 dark:hover:bg-zinc-800"
                  }`}
                >
                  {seg}
                </button>
              </div>
            );
          })}
        </div>

        {/* 实时搜索 */}
        <div className="relative w-44 shrink-0 lg:w-56">
          <Search className="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-zinc-400" />
          <input
            type="text"
            ref={searchRef}
            value={searchQuery}
            onChange={(e) => setSearchQuery(e.target.value)}
            placeholder="搜索包内文件..."
            className="w-full rounded-lg border border-zinc-200 bg-white py-1.5 pr-7 pl-8 text-xs text-zinc-800 outline-none transition focus:border-blue-500 dark:border-zinc-700 dark:bg-zinc-900 dark:text-zinc-200"
          />
          {searchQuery && (
            <button
              type="button"
              onClick={() => setSearchQuery("")}
              className="absolute top-1/2 right-2 -translate-y-1/2 cursor-pointer text-zinc-400 hover:text-zinc-600"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          )}
        </div>
      </div>

      {/* 表头 */}
      <div className="grid grid-cols-[36px_minmax(0,1fr)_92px_152px_56px] items-center border-b border-zinc-200/80 bg-white px-3 py-2 text-xs font-medium text-zinc-500 select-none dark:border-zinc-800 dark:bg-zinc-950 dark:text-zinc-400">
        <div className="flex justify-center">
          <input
            type="checkbox"
            checked={allSelected}
            onChange={() =>
              allSelected
                ? clearSelection()
                : selectAll(items.map((i) => i.path))
            }
            className="h-3.5 w-3.5 cursor-pointer rounded accent-blue-600"
          />
        </div>
        <button
          type="button"
          onClick={() => toggleSort("name")}
          className="flex cursor-pointer items-center gap-1 text-left hover:text-zinc-800 dark:hover:text-zinc-200"
        >
          <span>名称</span>
          <ArrowUpDown className="h-3 w-3 opacity-60" />
        </button>
        <button
          type="button"
          onClick={() => toggleSort("size")}
          className="flex cursor-pointer items-center justify-end gap-1 hover:text-zinc-800 dark:hover:text-zinc-200"
        >
          <span>大小</span>
          <ArrowUpDown className="h-3 w-3 opacity-60" />
        </button>
        <button
          type="button"
          onClick={() => toggleSort("modified")}
          className="flex cursor-pointer items-center justify-end gap-1 pr-2 hover:text-zinc-800 dark:hover:text-zinc-200"
        >
          <span>修改时间</span>
          <ArrowUpDown className="h-3 w-3 opacity-60" />
        </button>
        <div className="text-center">操作</div>
      </div>

      {/* 虚拟滚动列表主体 */}
      <div
        ref={scrollParentRef}
        tabIndex={0}
        aria-label="压缩包文件列表"
        onScroll={() => {
          if (contextMenu) setContextMenu(null);
        }}
        onContextMenu={(e) => {
          e.preventDefault();
          const menuW = 220;
          const menuH = 230;
          setContextMenu({
            x: Math.min(e.clientX, window.innerWidth - menuW - 8),
            y: Math.max(8, Math.min(e.clientY, window.innerHeight - menuH - 8)),
            item: null,
          });
        }}
        className="flex-1 overflow-auto bg-white outline-none dark:bg-zinc-950"
      >
        {items.length === 0 ? (
          <div className="flex h-full flex-col items-center justify-center text-sm text-zinc-400">
            <p>{searchQuery ? "没有匹配的文件" : "当前目录为空"}</p>
          </div>
        ) : (
          <div
            style={{
              height: `${rowVirtualizer.getTotalSize()}px`,
              position: "relative",
              width: "100%",
            }}
          >
            {rowVirtualizer.getVirtualItems().map((vRow) => {
              const item = items[vRow.index];
              const checked = selectedPaths.has(item.path);
              return (
                <div
                  key={item.key}
                  style={{
                    position: "absolute",
                    top: 0,
                    left: 0,
                    width: "100%",
                    height: `${vRow.size}px`,
                    transform: `translateY(${vRow.start}px)`,
                  }}
                  onClick={(event) => {
                    if ((event.target as Element).closest("input, button")) return;
                    scrollParentRef.current?.focus({ preventScroll: true });
                    if (event.shiftKey && selectionAnchor.current !== null) {
                      const start = Math.min(selectionAnchor.current, vRow.index);
                      const end = Math.max(selectionAnchor.current, vRow.index);
                      selectAll(items.slice(start, end + 1).map((row) => row.path));
                    } else {
                      selectionAnchor.current = vRow.index;
                      if (event.metaKey || event.ctrlKey) toggleSelect(item.path);
                      else selectAll([item.path]);
                    }
                  }}
                  onDoubleClick={(event) => {
                    if (!(event.target as Element).closest("input, button")) openItem(item);
                  }}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    e.stopPropagation();
                    if (!selectedPaths.has(item.path)) {
                      selectAll([item.path]);
                    }
                    const menuW = 228;
                    const menuH = 382;
                    setContextMenu({
                      x: Math.min(e.clientX, window.innerWidth - menuW - 8),
                      y: Math.max(8, Math.min(e.clientY, window.innerHeight - menuH - 8)),
                      item,
                    });
                  }}
                  className={`grid grid-cols-[36px_minmax(0,1fr)_92px_152px_56px] items-center border-b border-zinc-100/80 px-3 text-sm transition select-none dark:border-zinc-900 ${
                    checked
                      ? "bg-blue-50/70 dark:bg-blue-950/30"
                      : "hover:bg-zinc-50 dark:hover:bg-zinc-900/60"
                  }`}
                >
                  <div className="flex justify-center">
                    <input
                      type="checkbox"
                      checked={checked}
                      aria-label={`选择 ${item.name}`}
                      onChange={() => {
                        selectionAnchor.current = vRow.index;
                        toggleSelect(item.path);
                        scrollParentRef.current?.focus({ preventScroll: true });
                      }}
                      className="h-3.5 w-3.5 cursor-pointer rounded accent-blue-600"
                    />
                  </div>

                  <div className="flex min-w-0 items-center gap-2.5 pr-3">
                    {getFileIcon(item.name, item.isDir)}
                    <span
                      className="truncate text-[13px] text-zinc-800 dark:text-zinc-200"
                      title={item.path}
                    >
                      {item.name}
                    </span>
                    {item.encrypted && (
                      <Lock
                        className="h-3 w-3 shrink-0 text-amber-500"
                        aria-label="已加密"
                      />
                    )}
                    {item.isDir && item.childCount !== undefined && item.childCount > 0 && (
                      <span className="shrink-0 text-[11px] text-zinc-400">
                        {item.childCount} 项
                      </span>
                    )}
                  </div>

                  <div className="text-right font-mono text-xs text-zinc-500 dark:text-zinc-400">
                    {item.isDir && item.size === 0 ? "—" : formatBytes(item.size)}
                  </div>

                  <div className="pr-2 text-right font-mono text-xs text-zinc-500 tabular-nums dark:text-zinc-400">
                    {item.modified ?? "—"}
                  </div>

                  <div className="flex justify-center">
                    {!item.isDir && (
                      <button
                        type="button"
                        onClick={() => openItem(item)}
                        aria-label={`预览 ${item.name}`}
                        title={canEnterArchive(item.name) ? "打开内层压缩包" : "快速预览 (空格)"}
                        className="cursor-pointer rounded-md p-1 text-zinc-400 transition hover:bg-zinc-200/70 hover:text-blue-600 dark:hover:bg-zinc-800 dark:hover:text-blue-400"
                      >
                        <Eye className="h-3.5 w-3.5" />
                      </button>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </div>

      {/* 底部状态栏 */}
      <div className="flex flex-wrap items-center justify-between gap-2 border-t border-zinc-200/80 bg-zinc-50/80 px-4 py-2 text-xs text-zinc-500 dark:border-zinc-800 dark:bg-zinc-900/70 dark:text-zinc-400">
        <div className="flex items-center gap-3">
          <span>
            共 <strong className="text-zinc-700 dark:text-zinc-200">{archive.fileCount}</strong> 个文件
            {archive.dirCount > 0 ? `，${archive.dirCount} 个文件夹` : ""}
          </span>
          <span>·</span>
          <span>
            原始 {formatBytes(archive.totalUncompressedSize)} / 压缩后{" "}
            {formatBytes(archive.archiveSize)}
            {ratio > 0 ? ` (省 ${ratio}%)` : ""}
          </span>
          <span>·</span>
          <span>{archive.engine}</span>
        </div>

        <div className="flex min-w-0 items-center gap-1.5 text-blue-600 dark:text-blue-400">
          <Sparkles className="h-3.5 w-3.5 shrink-0" />
          <span className="truncate" title={archive.suggestedFolderName}>
            {archive.smartExtractWillCreateFolder
              ? `智能解压将自动新建 "${archive.suggestedFolderName}/"`
              : "包内结构整洁，智能解压将直接展开"}
          </span>
        </div>
      </div>
      {preview && (
        <PreviewDialog
          key={`${archive.path}:${preview.index}`}
          archive={archive}
          previous={adjacentPreview(items, preview.index, -1)}
          next={adjacentPreview(items, preview.index, 1)}
          onNavigate={setPreview}
          entry={preview}
          onClose={() => setPreview(null)}
          onExtract={() => {
            setPreview(null);
            onExtractFile(preview.path);
          }}
        />
      )}
      {/* 自定义文件列表右键菜单 */}
      {contextMenu && (
        <div
          style={{ left: contextMenu.x, top: contextMenu.y }}
          onClick={(e) => e.stopPropagation()}
          onContextMenu={(e) => e.preventDefault()}
          className="fixed z-50 max-h-[calc(100vh-16px)] w-56 overflow-auto rounded-xl border border-zinc-200 bg-white py-1.5 text-xs text-zinc-700 shadow-xl dark:border-zinc-700 dark:bg-zinc-900 dark:text-zinc-200"
        >
          {contextMenu.item && (
            <>
              <button
                type="button"
                onClick={() => {
                  const target = contextMenu.item!;
                  setContextMenu(null);
                  openItem(target);
                }}
                className="flex w-full cursor-pointer items-center gap-2.5 px-3 py-2 text-left font-medium hover:bg-blue-50 hover:text-blue-600 dark:hover:bg-blue-950/50 dark:hover:text-blue-400"
              >
                {contextMenu.item.isDir ? (
                  <>
                    <FolderOpen className="h-3.5 w-3.5 text-blue-500" />
                    <span>打开文件夹</span>
                  </>
                ) : (
                  <>
                    <Eye className="h-3.5 w-3.5 text-blue-500" />
                    <span>{canEnterArchive(contextMenu.item.name) ? "打开内层压缩包" : "快速预览"}</span>
                  </>
                )}
              </button>

              {searchQuery && (
                <button
                  type="button"
                  onClick={() => {
                    const path = contextMenu.item!.path;
                    setContextMenu(null);
                    setCurrentDir(parentDirectory(path), path);
                  }}
                  className="flex w-full cursor-pointer items-center gap-2.5 px-3 py-2 text-left hover:bg-zinc-100 dark:hover:bg-zinc-800"
                >
                  <FolderSearch className="h-3.5 w-3.5" />在文件夹中显示
                </button>
              )}
              <button
                type="button"
                onClick={() => {
                  setContextMenu(null);
                  onExtractSelected();
                }}
                className="flex w-full cursor-pointer items-center gap-2.5 px-3 py-2 text-left hover:bg-zinc-100 dark:hover:bg-zinc-800"
              >
                <FolderOutput className="h-3.5 w-3.5 text-zinc-500" />
                <span>
                  解压选中项到…
                  {selectedPaths.size > 1 ? ` (${selectedPaths.size} 项)` : ""}
                </span>
              </button>

              <div className="my-1 border-t border-zinc-100 dark:border-zinc-800" />
            </>
          )}

          <button
            type="button"
            onClick={() => {
              setContextMenu(null);
              onSmartExtractAll();
            }}
            className="flex w-full cursor-pointer items-center gap-2.5 px-3 py-2 text-left hover:bg-zinc-100 dark:hover:bg-zinc-800"
          >
            <Sparkles className="h-3.5 w-3.5 text-blue-500" />
            <span>智能解压到同级目录</span>
          </button>

          <button
            type="button"
            onClick={() => {
              setContextMenu(null);
              onExtractHereAll();
            }}
            className="flex w-full cursor-pointer items-center gap-2.5 px-3 py-2 text-left hover:bg-zinc-100 dark:hover:bg-zinc-800"
          >
            <FolderOpen className="h-3.5 w-3.5 text-zinc-500" />
            <span>直接解压到同级目录</span>
          </button>

          <button
            type="button"
            onClick={() => {
              setContextMenu(null);
              onExtractSubfolderAll();
            }}
            className="flex w-full cursor-pointer items-center gap-2.5 px-3 py-2 text-left hover:bg-zinc-100 dark:hover:bg-zinc-800"
          >
            <Folder className="h-3.5 w-3.5 text-zinc-500" />
            <span className="truncate">
              解压到 {archive.suggestedFolderName}/
            </span>
          </button>

          <button
            type="button"
            onClick={() => {
              setContextMenu(null);
              onExtractAllToFolder();
            }}
            className="flex w-full cursor-pointer items-center gap-2.5 px-3 py-2 text-left hover:bg-zinc-100 dark:hover:bg-zinc-800"
          >
            <FolderOutput className="h-3.5 w-3.5 text-zinc-500" />
            <span>解压到其他文件夹…</span>
          </button>

          {contextMenu.item && (
            <>
              <div className="my-1 border-t border-zinc-100 dark:border-zinc-800" />
              <button
                type="button"
                onClick={() => {
                  const name = contextMenu.item!.entry?.name ?? contextMenu.item!.name;
                  setContextMenu(null);
                  navigator.clipboard
                    .writeText(name)
                    .then(() =>
                      showToast({ type: "success", title: "已复制文件名", detail: name })
                    )
                    .catch(() => {});
                }}
                className="flex w-full cursor-pointer items-center gap-2.5 px-3 py-2 text-left hover:bg-zinc-100 dark:hover:bg-zinc-800"
              >
                <Copy className="h-3.5 w-3.5 text-zinc-400" />
                <span>复制文件名</span>
              </button>

              <button
                type="button"
                onClick={() => {
                  const p = contextMenu.item!.path;
                  setContextMenu(null);
                  navigator.clipboard
                    .writeText(p)
                    .then(() =>
                      showToast({ type: "success", title: "已复制包内路径", detail: p })
                    )
                    .catch(() => {});
                }}
                className="flex w-full cursor-pointer items-center gap-2.5 px-3 py-2 text-left hover:bg-zinc-100 dark:hover:bg-zinc-800"
              >
                <Copy className="h-3.5 w-3.5 text-zinc-400" />
                <span>复制包内路径</span>
              </button>
            </>
          )}

          <div className="my-1 border-t border-zinc-100 dark:border-zinc-800" />

          <button
            type="button"
            onClick={() => {
              setContextMenu(null);
              selectAll(invertedSelection(items, selectedPaths));
            }}
            className="flex w-full cursor-pointer items-center gap-2.5 px-3 py-2 text-left hover:bg-zinc-100 dark:hover:bg-zinc-800"
          >
            <ListChecks className="h-3.5 w-3.5" />反选当前列表
          </button>
          <button
            type="button"
            onClick={() => {
              setContextMenu(null);
              if (allSelected) {
                clearSelection();
              } else {
                selectAll(items.map((i) => i.path));
              }
            }}
            className="flex w-full cursor-pointer items-center gap-2.5 px-3 py-2 text-left hover:bg-zinc-100 dark:hover:bg-zinc-800"
          >
            {allSelected ? (
              <>
                <Square className="h-3.5 w-3.5 text-zinc-400" />
                <span>取消全选</span>
              </>
            ) : (
              <>
                <CheckSquare className="h-3.5 w-3.5 text-zinc-400" />
                <span>全选当前目录</span>
              </>
            )}
          </button>
        </div>
      )}
    </div>
  );
}
