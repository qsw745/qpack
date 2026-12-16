import type { CompressFormat, ExtractConflictInfo, ExtractMode, ExtractOptions, ExtractResult, VolumeInfo } from "../types/archive";

export type ConflictChoice = "folder" | "rename" | "overwrite" | "skip" | "cancel";
export type JobStatus = "pending" | "running" | "completed" | "cancelled" | "error" | "skipped";
export interface Job {
  id: string;
  path: string;
  destDir: string;
  mode: ExtractMode;
  kind: "test" | "extract" | "compress";
  status: JobStatus;
  message?: string;
  selectedPaths?: string[];
  encoding?: string;
  nested?: boolean;
  output?: string;
}

export const FORMATS = [
  "zip","jar","apk","ipa","epub","cbz","7z","rar","tar","gz","tgz","bz2","tbz","tbz2","xz","txz",
  "zst","zstd","tzst","iso","cab","dmg","wim","esd","rpm","deb","lzh","lha","arj","cpio","001","z01","r00",
];

export function targetExtension(path: string, format: CompressFormat) {
  const extension = format === "seven-z" ? "7z" : format.replace("tar-", "tar.");
  return path.replace(/\.(?:zip|7z|tar(?:\.(?:gz|bz2|xz|zst))?|dmg)$/i, "") + "." + extension;
}

export function collidingInputs(paths: string[]) {
  const keys = paths.map(p => p.replace(/[\\/]+$/, "").split(/[\\/]/).pop()!.normalize("NFC").toLowerCase());
  return new Set(keys).size !== keys.length;
}

export function mayTrash(job: Job, result: ExtractResult) {
  return !job.nested && !job.selectedPaths?.length && result.sourceRemovable &&
    result.extractedFiles > 0 && !result.failedFiles && !result.skippedFiles;
}

export function applyConflict(base:ExtractOptions, conflict: ExtractConflictInfo, choice:ConflictChoice) {
  if (choice === "cancel") return null;
  return {
    ...base,
    ...(choice === "folder" ? {destDir:conflict.suggestedRenameDir,smartExtract:false, extractMode:"here" as const} : {}),
    overwrite:choice === "overwrite",
    autoRename:choice === "rename" || choice === "folder",
  };
}

export async function distinctArchives(paths:string[], resolve:(path:string)=>Promise<VolumeInfo>) {
  const seen=new Set<string>();
  const result:string[]=[];
  for(const path of paths) {
    if(seen.has(path)) continue;
    // 失败项留在队列中展示具体错误，不能影响其余压缩包。
    const info=await resolve(path).catch(()=>null);
    const entry=info?.firstPath ?? path;
    if (!seen.has(entry)) result.push(entry);
    for(const p of info?.paths ?? [path]) seen.add(p);
    seen.add(entry);
  }
  return result;
}

export async function runSequential(
  jobs: Job[], stopped:()=>boolean, run:(job:Job)=>Promise<Partial<Job>>,
  update:(job:Job)=>void, errorText:(error:unknown)=>string,
) {
  for(const job of jobs) {
    if(stopped()) {update({...job,status:"cancelled"});continue;}
    update({...job,status:"running"});
    try {
      const result=await run(job);
      update({...job,status:"completed",...result});
    } catch(err) {
      update({...job,status:"error",message:errorText(err)});
    }
  }
}

export function summarize(jobs:Job[]) {
  const result:Record<JobStatus, number>={pending:0,running:0,completed:0,error:0,cancelled:0,skipped:0};
  for(const job of jobs) result[job.status]++;
  return result;
}
