import { useCallback, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api, basename, dirname, errorCode, errorMessage, formatBytes } from "../lib/api";
import { applyConflict, distinctArchives, mayTrash, runSequential, type ConflictChoice, type Job } from "../lib/jobs";
import { useAppStore } from "../stores/useAppStore";
import type { ExtractConflictInfo, ExtractMode, ExtractOptions, TaskProgress } from "../types/archive";

type Params = {
  requestPassword: (title:string)=>Promise<string|null>;
  requestConflictChoice: (info:ExtractConflictInfo, batch:boolean)=>Promise<ConflictChoice>;
  remembered: {current: ConflictChoice | null};
};

export function taskId() {
  return crypto.randomUUID?.() ?? (Date.now() + "-" + Math.random().toString(36).slice(2));
}
export function initialProgress(id:string, kind:TaskProgress["kind"], currentFile=""):TaskProgress {
  return { taskId:id, kind, currentFile, processedItems:0, totalItems:0, processedBytes:0,totalBytes:0,currentFileBytes:0,
    currentFileTotalBytes:0,currentFilePercent:0,percent:0,elapsedMs:0,speedBps:0,paused:false,done:false };
}

export function useArchiveTasks({requestPassword, requestConflictChoice, remembered}: Params) {
  const [jobs,setJobs]=useState<Job[]>([]);
  const [history,setHistory]=useState<Job[]>([]);
  const [busy,setBusy]=useState(false);
  const [visible,setVisible]=useState(false);
  const running=useRef(false);
  const stop=useRef(false);
  const cancelled=useRef(false);
  const record=useCallback((job:Job) => setHistory(prev=>[job,...prev]),[]);
  const cancel=useCallback((all:boolean)=>{
    cancelled.current=true;
    if(all) stop.current=true;
    const current=useAppStore.getState().activeTask;
    if(current) void api.cancelTask(current.taskId).catch(()=>{});
  },[]);

  const run=useCallback(async (requested:Job[], standalone=false, forceList=false)=>{
    if (!requested.length) return;
    const store=useAppStore.getState();
    if(running.current || ["running","paused"].includes(store.activeTask?.status ?? "")) {
      store.showToast({type:"info",title:"请等待当前任务结束"});
      return;
    }
    const batch=forceList || requested.length>1 || requested[0].kind==="test";
    running.current=true;
    stop.current=false;
    remembered.current=null;
    setBusy(true);
    setJobs(requested);
    setVisible(batch);
    try {
      if(batch && standalone) {
        await api.switchToMainWindow();
        store.setStandaloneMode(false);
      }
      const perform=async (job:Job):Promise<Partial<Job>>=>{
        cancelled.current=false;
        let password:string|undefined;
        const title=basename(job.path);
        const cfg=useAppStore.getState().settings;
        const wasCancelled=()=>cancelled.current || stop.current;
        const abort={status:"cancelled" as const, message:"已取消"};
        while(!wasCancelled()){
          const id=taskId();
          try {
            const volumes=await api.inspectVolumes(job.path);
            let extraction:ExtractOptions = { archivePath:volumes.firstPath,destDir:job.destDir,extractMode:job.mode,
              smartExtract:job.mode==="smart",selectedPaths:job.selectedPaths, encoding:job.encoding,password,
              taskId:id, overwrite:false,autoRename:true };
            if(job.kind==="extract"){
              // 密码重试时必须重新检查，不允许探测失败后默认为覆盖。
              const conflict=await api.checkExtractConflict(extraction);
              if(wasCancelled())return abort;
              if(conflict.hasConflict){
                const choice=remembered.current ?? await requestConflictChoice(conflict,batch);
                const selected=applyConflict(extraction,conflict,choice);
                if(!selected)return abort;
                extraction=selected;
              }
            }
            if(wasCancelled())return abort;
            const canRemoveSource=!batch && !job.nested && !job.selectedPaths?.length && !volumes.multipart;
            store.startTask({taskId:id,kind:job.kind,title, archivePath:job.path,destDir:extraction.destDir,
              standaloneWindow:standalone && !batch,status:"running",batch, canRemoveSource,canPause:false,
              progress:initialProgress(id, job.kind,job.kind==="test"?"正在测试完整性":"正在读取压缩包…"),
              openFolderAfterDone:!batch && cfg.openFolderAfterExtract,autoCloseAfterDone:!batch && cfg.autoCloseProgressWindow,
              deleteSourceAfterExtract:false});
            if(job.kind==="test"){
              const report=await api.testArchive(job.path,id,password);
              const duration=(report.elapsedMs/1000).toFixed(2);
              return {message:`完整性测试通过 · ${report.checkedFiles} 个文件 · ${formatBytes(report.totalBytes)} · ${duration} 秒`};
            }
            const res=await api.extractArchive(extraction);
            const task=useAppStore.getState().activeTask;
            let note="";
            if(task?.deleteSourceAfterExtract && canRemoveSource) {
              if(mayTrash(job,res)) {
                try{await api.trashPaths([job.path]);}catch{note=" · 原包未能移入回收站";}
              }else note=" · 已保留原包";
            }
            const allSkipped=res.extractedFiles===0 && res.skippedFiles>0;
            const summary=`${allSkipped ? "写入" : "已解压"} ${res.extractedFiles} 个文件 · ${formatBytes(res.totalBytes)}`+
              (res.skippedFiles?` · 跳过 ${res.skippedFiles}`:"")+
              (res.conflicts.length?` · 冲突 ${res.conflicts.length}`:"")+
              ` · ${(res.elapsedMs/1000).toFixed(2)} 秒`+note;
            const output=res.primaryTarget || res.outputDir;
            const isDir=!res.primaryTarget || res.primaryTargetIsDir;
            store.patchActiveTask({status:"completed",summary,destDir:res.outputDir,primaryTarget:output,primaryTargetIsDir:isDir,
              elapsedMs:res.elapsedMs,extractedFiles:res.extractedFiles,skippedFiles:res.skippedFiles,
              progress:{...(task?.progress ?? initialProgress(id,"extract",title)),percent:100,currentFilePercent:100,
                totalItems:res.extractedFiles,processedItems:res.extractedFiles,totalBytes:res.totalBytes,processedBytes:res.totalBytes,done:true}});
            if(!batch && task?.openFolderAfterDone && res.extractedFiles) {
              void (isDir?api.openOutputDirectory(output):api.revealInFileManager(output)).catch(()=>{});
            }
            if(!batch && task?.autoCloseAfterDone && !note && !res.skippedFiles){
              store.clearActiveTask();
              if(!standalone) store.showToast({type:"success",title:summary,detail:output,actionPath:output,actionReveal:!isDir});
            }
            return {status:allSkipped ? "skipped" : "completed",message:summary,output:allSkipped ? undefined : output};
          }catch(err){
            const code=errorCode(err);
            if(code==="password_required"){
              store.clearActiveTask();
              if(wasCancelled())return abort;
              const answer=await requestPassword(password?`密码错误，请重新输入「${title}」的密码`:`请输入「${title}」的密码`);
              if(!answer)return abort;
              password=answer;
              continue;
            }
            if(code==="cancelled" || wasCancelled()){
              store.patchActiveTask({status:"cancelled"});
              return abort;
            }
            const message=errorMessage(err);
            if(!batch) {
              if(useAppStore.getState().activeTask?.taskId===id) store.patchActiveTask({status:"error",errorMessage:message});
              else if(standalone) store.startTask({taskId:id,kind:job.kind,title,archivePath:job.path,destDir:job.destDir,
                status:"error",errorMessage:message,standaloneWindow:true,progress:initialProgress(id,job.kind,title),
                openFolderAfterDone:false,autoCloseAfterDone:false,deleteSourceAfterExtract:false});
              else store.showToast({type:"error",title:"无法解压",detail:message});
            }
            return {status:"error",message};
          }finally {
            if(batch)store.clearActiveTask();
          }
        }
        return abort;
      };
      await runSequential(requested,()=>stop.current,perform,(job)=>{
        setJobs(prev=>prev.map(j=>j.id===job.id?job:j));
        if(job.status!=="running")record(job);
      },errorMessage);
      if(!batch && standalone && !useAppStore.getState().activeTask) await getCurrentWindow().close().catch(()=>{});
    }finally {
      running.current=false;setBusy(false);remembered.current=null;
    }
  },[requestPassword,requestConflictChoice,remembered,record]);

  const startMany=useCallback(async (paths:string[],mode:ExtractMode,dest:string|null,kind:"extract"|"test",standalone=false,forceList=true)=>{
    const unique=await distinctArchives(paths,api.inspectVolumes);
    const selected=useAppStore.getState().archive;
    await run(unique.map(path=>({id:taskId(),path,mode,kind,status:"pending",
      nested:selected?.path===path && !!selected.originPath,destDir:dest || dirname(path)})),standalone,forceList);
  },[run]);

  const single=useCallback((p:{archivePath:string;destDir:string;mode:ExtractMode;selectedPaths?:string[];standaloneWindow:boolean})=>{
    const state=useAppStore.getState();
    const here=state.archive?.path===p.archivePath;
    return run([{id:taskId(),path:p.archivePath,destDir:p.destDir,mode:p.mode,kind:"extract",status:"pending",
      selectedPaths:p.selectedPaths,nested:here && !!state.archive?.originPath,encoding:here?state.encodingOverride:"auto"}],p.standaloneWindow);
  },[run]);

  return {jobs,history,busy,visible,setVisible,cancel,single,startMany,record,running,
    retry:()=>run(jobs.filter(j=>j.status==="error").map(j=>({...j,id:taskId(),status:"pending",message:undefined})),false,true)};
}
