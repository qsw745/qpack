import { invoke } from "@tauri-apps/api/core";
import { useAppStore } from "../stores/useAppStore";
import type { ArchiveEntry, ArchiveInfo } from "../types/archive";

interface ArchiveFrame {
  archive: ArchiveInfo;
  currentDir: string;
  searchQuery: string;
  selectedPaths: Set<string>;
  encodingOverride: string;
}

// 切换编码时浏览器组件会重新挂载，栈的生命周期与当前外层包保持一致。
let parents: ArchiveFrame[] = [];

export function parentArchives() {
  return parents;
}

export function openNestedArchive(archive: ArchiveInfo, entry: ArchiveEntry, password?: string) {
  return invoke<string>("open_nested_archive", {
    archivePath: archive.path,
    entryPath: entry.path,
    entryIndex: entry.index,
    encoding: archive.detectedEncoding,
    password: password || null,
  });
}

export function closeArchiveSession(archivePath: string) {
  void invoke<void>("close_archive_session", { archivePath }).catch(() => {
    useAppStore.getState().showToast({
      type: "error", title: "未能清理内层压缩包", detail: "退出 QPack 后将再次清理。",
    });
  });
}

export function enterNestedArchive(archive: ArchiveInfo, nested: ArchiveInfo) {
  const view = useAppStore.getState();
  if (view.archive !== archive || view.loading) {
    closeArchiveSession(nested.path);
    return;
  }
  const { encodingOverride, currentDir, searchQuery, selectedPaths } = view;
  parents = [...parents, { archive, encodingOverride, currentDir, searchQuery, selectedPaths }];
  view.setEncodingOverride("auto");
  view.setArchive({ ...nested, originPath: archive.originPath ?? archive.path });
}

export function returnToArchive(index: number) {
  const frame = parents[index];
  if (!frame) return;
  const child = parents[index + 1]?.archive ?? useAppStore.getState().archive;
  parents = parents.slice(0, index);
  useAppStore.setState(frame);
  if (child?.originPath) closeArchiveSession(child.path);
}

useAppStore.subscribe(({ archive }, previous) => {
  if (!previous.archive?.originPath || archive?.originPath || !parents.length) return;
  // 用户打开其他压缩包或回到首页，释放第一层及全部后代。
  const first = parents[1]?.archive ?? previous.archive;
  parents = [];
  closeArchiveSession(first.path);
});
