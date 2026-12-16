import { useEffect, useState } from "react";
import { Archive, CheckCircle2, FolderOpen, ListChecks, ShieldCheck, X } from "lucide-react";
import { api, basename, formatBytes, formatDuration, formatSpeed } from "../lib/api";
import { summarize, type Job, type JobStatus } from "../lib/jobs";
import type { ActiveTask, ArchiveInfo, VolumeInfo } from "../types/archive";

const action="inline-flex items-center justify-center gap-1.5 rounded-lg border border-zinc-200 px-3 py-2 text-xs font-medium hover:bg-zinc-100 dark:border-zinc-700 dark:hover:bg-zinc-800 disabled:opacity-40 enabled:cursor-pointer";
const primary="inline-flex cursor-pointer items-center gap-1.5 rounded-lg bg-blue-600 px-3 py-2 text-xs font-medium text-white hover:bg-blue-700";
const panel="flex max-h-[86vh] w-full max-w-2xl flex-col overflow-hidden rounded-2xl border border-zinc-200 bg-white text-zinc-800 shadow-2xl dark:border-zinc-700 dark:bg-zinc-950 dark:text-zinc-100";
const labels:Record<JobStatus,string>={pending:"等待",running:"进行中",completed:"成功",error:"失败",cancelled:"取消",skipped:"跳过"};

function Overlay({children,close}:{children:React.ReactNode;close?:()=>void}){
  useEffect(()=>{
    if(!close)return;
    const onKey=(e:KeyboardEvent)=>{if(e.key==="Escape")close();};
    window.addEventListener("keydown",onKey);
    return ()=>window.removeEventListener("keydown",onKey);
  },[close]);
  return <div role="dialog" aria-modal="true" onClick={e=>{if(e.target===e.currentTarget)close?.();}} className="fixed inset-0 z-40 flex items-center justify-center bg-black/30 p-5">{children}</div>;
}

export function BatchChoice({paths,close,select}:{paths:string[];close:()=>void;select:(choice:"here"|"subfolder"|"combine"|"test")=>void}){
  return <Overlay close={close}><section className={panel+" !max-w-md p-5"}>
    <div className="flex items-center justify-between"><h2 className="text-sm font-semibold">处理 {paths.length} 个压缩包</h2><button aria-label="关闭" className="cursor-pointer" onClick={close}><X size={17}/></button></div>
    <div className="my-3 max-h-32 overflow-auto rounded-lg bg-zinc-50 p-3 text-xs text-zinc-500 dark:bg-zinc-900 dark:text-zinc-400">
      {paths.map(p=><p className="truncate py-0.5" key={p} title={p}>{basename(p)}</p>)}
    </div>
    <div className="grid grid-cols-2 gap-2">
      <button className={primary+" justify-center"} onClick={()=>select("subfolder")}>分别解压到同名目录</button>
      <button className={action} onClick={()=>select("here")}>解压到同一文件夹…</button>
      <button className={action} onClick={()=>select("test")}>批量测试完整性</button>
      <button className={action} onClick={()=>select("combine")}>合并压缩…</button>
    </div>
  </section></Overlay>;
}

export function ArchiveProperties({archive,close}:{archive:ArchiveInfo;close:()=>void}){
  const [info,setInfo]=useState<VolumeInfo>();
  useEffect(()=>{void api.inspectVolumes(archive.path).then(setInfo).catch(()=>{});},[archive.path]);
  const ratio=archive.totalUncompressedSize?(archive.archiveSize/archive.totalUncompressedSize*100).toFixed(1)+"%":"—";
  const rows=[["格式",archive.formatLabel],["文件 / 文件夹",archive.fileCount+" / "+archive.dirCount],["压缩后 / 原始",formatBytes(archive.archiveSize)+" / "+formatBytes(archive.totalUncompressedSize)],["压缩后占比",ratio],["加密",archive.isEncrypted?"是":"否"],["文件名编码",archive.detectedEncoding],["引擎",archive.engine],["分卷",info?.multipart?`${info.paths.length} 卷`:"无"]];
  return <Overlay close={close}><section className={panel+" !max-w-md p-5"}>
    <h2 className="flex items-center gap-2 text-sm font-semibold"><Archive className="shrink-0 text-blue-500" size={17}/><span className="truncate" title={archive.fileName}>{archive.fileName}</span><button className="ml-auto cursor-pointer" aria-label="关闭" onClick={close}><X size={16}/></button></h2>
    <dl className="mt-3 overflow-auto text-xs">{rows.map(([k,v])=><div key={k} className="flex justify-between border-t border-zinc-100 py-2.5 dark:border-zinc-800"><dt className="text-zinc-500">{k}</dt><dd>{v}</dd></div>)}
    {info?.multipart && info.paths.map(p=><dd className="truncate py-1 text-zinc-500" title={p} key={p}>{basename(p)}</dd>)}</dl>
  </section></Overlay>;
}

export function BatchDialog({jobs,history,busy,active,close,retry,cancel,add}:{
  jobs:Job[];history:Job[];busy:boolean;active:ActiveTask|null;close:()=>void;retry:()=>void;cancel:(all:boolean)=>void;add:()=>void;
}){
  const [showHistory,setHistory]=useState(false);
  const progress=active?.progress;
  const recent=showHistory?history:jobs;
  const counts=summarize(recent);
  const remaining=progress?.speedBps?Math.max(0,progress.totalBytes-progress.processedBytes)/progress.speedBps*1000:0;
  return <Overlay close={busy?undefined:close}><section className={panel}>
    <header className="flex items-center justify-between gap-4 border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
      <h2 className="flex items-center gap-2 text-sm font-semibold"><ListChecks size={18} className="text-blue-500"/>批量任务</h2>
      <div className="flex gap-1 rounded-lg bg-zinc-100 p-0.5 text-xs dark:bg-zinc-900">
        {["本次任务","会话记录"].map((name,i)=><button key={name} onClick={()=>setHistory(i===1)} className={`cursor-pointer rounded-md px-3 py-1.5 ${Number(showHistory)===i?"bg-white shadow-xs dark:bg-zinc-700":"text-zinc-500"}`}>{name}</button>)}
      </div>
      {!busy&&<button className="cursor-pointer" aria-label="关闭" onClick={close}><X size={17}/></button>}
    </header>
    <div className="min-h-40 overflow-auto px-5">
      {!recent.length && <div className="flex h-40 flex-col items-center justify-center gap-2 text-sm text-zinc-500"><Archive size={24}/>{showHistory?"本次会话还没有任务记录":"选择压缩包，批量解压或测试完整性"}</div>}
      {recent.map(j=><article key={j.id} className="border-b border-zinc-100 py-3 last:border-0 dark:border-zinc-800">
        <div className="flex items-center gap-2 text-sm">{j.kind==="test"?<ShieldCheck size={16} className="shrink-0 text-blue-500"/>:<Archive size={16} className="shrink-0 text-zinc-400"/>}
          <span className="truncate font-medium" title={j.path}>{basename(j.path)}</span>
          <span className="shrink-0 text-xs text-zinc-400">{j.kind==="test"?"测试":j.kind==="compress"?"压缩":"解压"}</span>
          <span className={`ml-auto shrink-0 text-xs ${j.status==="error"?"text-red-500":j.status==="completed"?"text-emerald-600":"text-zinc-500"}`}>{labels[j.status]}</span>
          {j.output&&<button className="cursor-pointer" title="显示输出位置" onClick={()=>void api.revealInFileManager(j.output!).catch(()=>{})}><FolderOpen size={14}/></button>}
        </div>
        {j.message&&<p className={`mt-1 max-h-28 overflow-auto pl-6 text-xs break-words whitespace-pre-wrap ${j.status==="error"?"text-red-500":"text-zinc-500 dark:text-zinc-400"}`}>{j.message}</p>}
        {j.status==="running"&& <div className="mt-2 pl-6">
          <div className="h-1 w-full overflow-hidden rounded bg-zinc-100 dark:bg-zinc-800"><div className="h-full bg-blue-500" style={{width:`${progress?.percent??0}%`}}/></div>
          <p className="mt-1 flex gap-3 text-xs text-zinc-500"><span className="min-w-0 flex-1 truncate">{progress?.currentFile||"正在检查文件…"}</span>
          {progress&&<span>{Math.floor(progress.percent)}% · {formatSpeed(progress.speedBps)} · 剩余 {remaining?formatDuration(remaining):"估算中"}</span>}</p>
        </div>}
      </article>)}
    </div>
    <footer className="flex flex-wrap items-center gap-2 border-t border-zinc-200 bg-zinc-50 px-5 py-3 text-xs dark:border-zinc-800 dark:bg-zinc-900">
      <p className="mr-auto flex items-center gap-1 text-zinc-500 dark:text-zinc-400">{!busy&&counts.completed>0&&<CheckCircle2 size={14} className="text-emerald-500"/>}成功 {counts.completed} · 失败 {counts.error} · 取消 {counts.cancelled} · 跳过 {counts.skipped}</p>
      {busy?<><button className={action} onClick={()=>cancel(false)}>取消当前</button><button className={action} onClick={()=>cancel(true)}>取消全部</button></>:<>
        {!showHistory && counts.error>0 && <button className={action} onClick={retry}>重试失败项</button>}
        <button className={action} onClick={add}>选择压缩包…</button>
        <button className={primary} onClick={close}>完成</button></>}
    </footer>
  </section></Overlay>;
}
