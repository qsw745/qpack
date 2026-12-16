import type { ArchiveEntry } from "../types/archive";

export interface DisplayItem {
  key: string;
  path: string;
  name: string;
  isDir: boolean;
  size: number;
  compressedSize: number;
  modified: string | null;
  encrypted: boolean;
  childCount?: number;
  entry?: ArchiveEntry;
}

/** 将扁平条目按当前目录层级聚合为直接子项（支持隐式目录） */
export function buildDirectoryItems(
  entries: ArchiveEntry[],
  currentDir: string,
  searchQuery: string
): DisplayItem[] {
  const q = searchQuery.trim().toLowerCase();

  // 搜索模式下直接跨层级全局检索
  if (q) {
    return entries
      .filter(
        (e) =>
          e.name.toLowerCase().includes(q) || e.path.toLowerCase().includes(q)
      )
      .map((e) => ({
        key: `${e.index}-${e.path}`,
        entry: e,
        path: e.path.replace(/\/$/, ""),
        name: e.path.replace(/\/$/, ""),
        isDir: e.isDir,
        size: e.size,
        compressedSize: e.compressedSize,
        modified: e.modified,
        encrypted: e.encrypted,
      }));
  }

  const prefix = currentDir ? `${currentDir.replace(/\/$/, "")}/` : "";
  const map = new Map<string, DisplayItem>();

  for (const entry of entries) {
    const clean = entry.path.replace(/^\/+/, "").replace(/\/+$/, "");
    if (!clean) continue;

    if (prefix && !clean.startsWith(prefix)) continue;
    const rest = prefix ? clean.slice(prefix.length) : clean;
    if (!rest) continue;

    const slashIdx = rest.indexOf("/");
    if (slashIdx === -1) {
      // 直接子文件或目录
      const existing = map.get(rest);
      if (existing) {
        if (entry.isDir) existing.isDir = true;
        if (!existing.modified && entry.modified) existing.modified = entry.modified;
      } else {
        map.set(rest, {
          key: clean,
          entry,
          path: clean,
          name: rest,
          isDir: entry.isDir,
          size: entry.size,
          compressedSize: entry.compressedSize,
          modified: entry.modified,
          encrypted: entry.encrypted,
          childCount: entry.isDir ? 0 : undefined,
        });
      }
    } else {
      // 隐式子目录
      const folderName = rest.slice(0, slashIdx);
      const folderPath = prefix ? `${prefix}${folderName}` : folderName;
      const existing = map.get(folderName);
      if (existing) {
        existing.isDir = true;
        existing.size += entry.size;
        existing.compressedSize += entry.compressedSize;
        existing.childCount = (existing.childCount ?? 0) + (entry.isDir ? 0 : 1);
        if (entry.encrypted) existing.encrypted = true;
      } else {
        map.set(folderName, {
          key: folderPath,
          path: folderPath,
          name: folderName,
          isDir: true,
          size: entry.size,
          compressedSize: entry.compressedSize,
          modified: entry.modified,
          encrypted: entry.encrypted,
          childCount: entry.isDir ? 0 : 1,
        });
      }
    }
  }

  return Array.from(map.values());
}

// 这些格式支持把单个包内条目当作一个独立归档继续浏览。
export function canEnterArchive(name: string) {
  return /\.(zip|7z|rar|tar|tgz|tbz2?|txz|tzst|tar\.(gz|bz2|xz|zst)|jar|apk|ipa|epub|cbz)$/i.test(name);
}

export function parentDirectory(path: string) {
  const end = path.lastIndexOf("/");
  return end < 0 ? "" : path.slice(0, end);
}

export function directoryView(currentDir: string, locate?: string) {
  return {
    currentDir,
    searchQuery: "",
    selectedPaths: new Set<string>(locate ? [locate] : []),
  };
}

export function searchView(searchQuery: string) {
  return { searchQuery, selectedPaths: new Set<string>() };
}

export function invertedSelection(items: DisplayItem[], selected: Set<string>) {
  return items.filter((item) => !selected.has(item.path)).map((item) => item.path);
}

// 左右键仅切换同一层中的文件，避免无意进入子压缩包。
export function adjacentPreview(items: DisplayItem[], index: number, direction: 1 | -1) {
  const current = items.findIndex((it) => it.entry?.index === index);
  if (current < 0) return;
  for (let i = current + direction; i >= 0 && i < items.length; i += direction) {
    const item = items[i];
    if (!item.isDir && item.entry && !canEnterArchive(item.entry.name)) return item.entry;
  }
}
