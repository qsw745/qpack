/* 本机模拟宿主通信。项目源文件按原样在内存转译，React、Zustand、Tauri SDK 全取自项目。 */
const { test, afterEach, after } = require("node:test");
const assert = require("node:assert/strict");
const { createRequire } = require("node:module");
const path = require("node:path");
const fs = require("node:fs");
const { JSDOM } = require("jsdom");
const rootDir = path.resolve(__dirname,"../..");
const real = createRequire(path.join(rootDir, "package.json"));
const ts = real("typescript");
const transpile = (mod, file) => {
  const source = fs.readFileSync(file, "utf8");
  const out = ts.transpileModule(source, { fileName:file,compilerOptions: {
    target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.CommonJS,jsx:ts.JsxEmit.ReactJSX,
    esModuleInterop:true
  }});
  mod._compile(out.outputText, file);
};
require.extensions[".ts"]=require.extensions[".tsx"]=transpile;
const dom = new JSDOM('<!doctype html><html><body><div id="root"></div></body></html>', {url:"http://localhost/",pretendToBeVisual:true});
for(const key of ["window","document","HTMLElement","Node","Event","MouseEvent","KeyboardEvent","Element","HTMLInputElement"])global[key]=dom.window[key];
global.IS_REACT_ACT_ENVIRONMENT=true;
const React = real("react");
const {act, createElement:h}=React;
const {createRoot}=real("react-dom/client");
const {mockIPC,clearMocks,mockWindows}=real("@tauri-apps/api/mocks");
const {listen,emit}=real("@tauri-apps/api/event");
const {PasswordModal}=real("./src/components/PasswordModal");
const {useArchiveTasks,initialProgress}=real("./src/hooks/useArchiveTasks");
const {useAppStore}=real("./src/stores/useAppStore");
const {BatchDialog}=real("./src/components/BatchDialog");
const {TaskProgressDialog}=real("./src/components/TaskProgressDialog");
const {summarize}=real("./src/lib/jobs");
const app=()=>useAppStore.getState(), active=()=>app().activeTask;
const content=()=>document.body.textContent;
const button=(title)=>Array.from(document.querySelectorAll("button")).find(b=>b.textContent.trim()===title);
const trashToggle=()=>document.querySelector("button[title^=解压成功后将原压缩包]");
const tick=()=>new Promise(resolve=>setImmediate(resolve));
const click=async b=>{ assert.ok(b,"按钮应存在"); assert.ok(!b.disabled,"按钮应可用"); await act(async()=>{b.click();await tick();}); };
const pause=()=>{let resolve,reject;const promise=new Promise((r,j)=>{resolve=r;reject=j;});return {promise,resolve,reject};};
const vol=(p)=>({firstPath:p,paths:[p],multipart:false,totalBytes:100,format:"zip"});
const conflict={hasConflict:true,conflictPath:"/out/中文.txt",suggestedRenameDir:"/out/目录 (2)"};
const fileResult=(other={})=>({
  outputDir:"/out",primaryTarget:"/out/中文.txt",primaryTargetIsDir:false,extractedFiles:1,
  totalBytes:123,elapsedMs:52,sourceRemovable:true,skippedFiles:0,failedFiles:0,writtenPaths:["/out/中文.txt"],conflicts:[],...other
});
const cancelled={code:"cancelled",message:"操作已取消"};
const encrypted={code:"password_required",message:"请输入密码"};
const damaged={code:"corrupt",message:"压缩包损坏"};
const volumeError={code:"missing_volume",message:"缺少分卷 a.zip.002"};
const source="/in/样本.zip", target="/out";
const paths=["/in/A.zip","/in/B.7z","/in/C.rar"];
const currentStatus=()=>q.jobs.map(item=>item.status);
const single=(opts={})=>q.single({archivePath:source,destDir:target,mode:"smart",standaloneWindow:false,...opts});
const batch=(ps=paths,kind="extract",standalone=false)=>q.startMany(ps,"here",target,kind,standalone);
const yieldRun=async start=>{let promise;await act(async()=>{promise=start();await tick();});return {promise};};
const finish=async (handle,finishFn)=>await act(async()=>{finishFn();await handle.promise;});
const direct=async start=>await act(async()=>{await start()});
const progress=async patch=>await act(async()=>{
  app().updateTaskProgress({...active().progress, ...patch});
});
const invokes=key=>env.calls.filter(c=>c.command===key).map(c=>c.args);
const options=key=>invokes(key).map(c=>c.options);
const lastOption=key=>options(key).at(-1);
let q,env,root;
function Host(){
  const [prompt,setPrompt]=React.useState(null);
  env.openPrompt=(title)=>new Promise(resolve=>setPrompt({title,resolve}));
  const closePrompt=val=>{setPrompt(null);prompt.resolve(val);};
  React.useEffect(()=>{
    const stop=listen("qpack://progress",e=>app().updateTaskProgress(e.payload));
    return ()=>{stop.then(fn=>fn())}
  },[]);
  q=useArchiveTasks(env.params);
  const task=useAppStore(s=>s.activeTask);
  return h(React.Fragment,{},prompt?h(PasswordModal,{open:true,title:prompt.title,onConfirm:closePrompt,onCancel:()=>closePrompt(null)}):null,q.visible?h(BatchDialog,{
    jobs:q.jobs,history:q.history,busy:q.busy,active:task,cancel:q.cancel,retry:q.retry,
    close:()=>q.setVisible(false),add:()=>{}
  }):null,task&&!task.batch?h(TaskProgressDialog,{onClose:app().clearActiveTask,onBrowseArchive:()=>{},onOpenSettings:()=>{}}):null);
}
async function mount(overrides={},settings={}){
  const remembered={current:null};
  env={calls:[],prompts:[],choices:[],answers:[],decisions:[],unknown:[],params:{
    remembered,
    requestPassword:async title=>{env.prompts.push(title);if(env.modal)return env.openPrompt(title);return env.answers.shift()??null;},
    requestConflictChoice:async(info,isBatch)=>{
      env.choices.push({info,isBatch});const choice=env.decisions.shift()??"cancel";
      if(isBatch&&env.rememberChoice&&choice!=="cancel")remembered.current=choice;
      return choice;
    }
  }};
  useAppStore.setState(useAppStore.getInitialState(),true);
  app().setSettings({...app().settings,openFolderAfterExtract:false,...settings});
  const handlers={
    inspect_volumes: ({path})=>vol(path),
    check_extract_conflict:()=>({...conflict,hasConflict:false}),
    extract_archive:()=>fileResult(),
    test_archive:()=>({elapsedMs:1200,totalBytes:2048,checkedFiles:3,volumes:1}),
    cancel_task:()=>true,resume_task:()=>true,pause_task:()=>true,
    trash_paths:()=>{},open_output_directory:()=>{},reveal_in_file_manager:()=>{},
    "plugin:window|set_title":()=>{},"plugin:window|close":()=>{},
    switch_to_main_window:()=>{},
    ...overrides
  };
  mockWindows("main");
  mockIPC(async(command,args)=>{
    env.calls.push({command,args});
    if(!handlers[command]){env.unknown.push(command);throw Error("未实现的 IPC 命令 "+command);}
    return handlers[command](args);
  },{shouldMockEvents:true});
  root=createRoot(document.getElementById("root"));
  await act(async()=>root.render(h(Host)));
  return env;
}
afterEach(async()=>{
  if(root)await act(async()=>root.unmount());
  root=null;
  clearMocks();
  assert.deepEqual(env?.unknown,[],"测试未触发其他宿主调用");
});
after(()=>{
  dom.window.close();
});

test("界面初始状态为空，切换压缩包后清空导航、选择与搜索",async()=>{
  await mount();
  assert.equal(q.busy,false);assert.equal(q.visible,false);assert.deepEqual(q.jobs,[]);assert.deepEqual(q.history,[]);assert.equal(active(),null);
  app().setCurrentDir("子目录");app().selectAll(["子目录/一","子目录/二"]);app().setSearchQuery("查找");
  app().setArchive({path:source});
  assert.deepEqual([app().currentDir,app().searchQuery,app().selectedPaths.size],["","",0]);
});
test("单包等待期间、成功后、关闭后状态正确且真实输出覆盖估算",async()=>{
  const latch=pause();
  await mount({extract_archive:()=>latch.promise});
  const handle=await yieldRun(()=>single());
  assert.equal(q.busy,true);assert.equal(q.running.current,true);assert.deepEqual(currentStatus(),["running"]);
  assert.equal(active().status,"running");assert.equal(active().canPause,false);assert.equal(active().progress.done,false);
  assert.equal(active().taskId,lastOption("extract_archive").taskId);assert.equal(active().canRemoveSource,true);
  await progress({totalBytes:999,processedBytes:500,percent:50,canPause:true,currentFile:"中文.txt"});
  await finish(handle,()=>latch.resolve(fileResult()));
  assert.equal(q.busy,false);assert.equal(q.running.current,false);assert.equal(q.visible,false);
  assert.deepEqual(currentStatus(),["completed"]);assert.equal(q.history.length,1);
  assert.equal(active().status,"completed");assert.equal(active().progress.done,true);assert.equal(active().progress.percent,100);
  assert.equal(active().progress.totalBytes,123);assert.equal(active().progress.processedBytes,123);
  assert.equal(active().primaryTarget,"/out/中文.txt");assert.match(content(),/已解压/);
  assert.equal(trashToggle().disabled,true);
  await click(button("关闭"));assert.equal(active(),null);
});
test("已完成任务不会被迟到的同编号进度重置",async()=>{
  await mount();await direct(()=>single());await progress({percent:1,done:false,paused:true});
  assert.equal(active().status,"completed");assert.equal(active().progress.percent,100);
});
test("任务编号隔离，并发启动第二个任务会被阻止",async()=>{
  const latch=pause();await mount({extract_archive:()=>latch.promise});
  const handle=await yieldRun(()=>single());await progress({taskId:"other",percent:99,paused:true});
  await direct(()=>single({archivePath:"/in/其它包.zip"}));
  assert.equal(active().progress.percent,0);assert.equal(active().status,"running");assert.equal(invokes("extract_archive").length,1);
  assert.equal(app().toast.type,"info");await finish(handle,()=>latch.resolve(fileResult()));
});
test("暂停按钮随引擎能力变化，恢复成功后切回运行",async()=>{
  const latch=pause();await mount({extract_archive:()=>latch.promise});
  const handle=await yieldRun(()=>single());
  assert.equal(button("暂停"),undefined);
  await progress({canPause:true,percent:14});await click(button("暂停"));assert.equal(active().status,"paused");assert.equal(active().progress.paused,true);
  await click(button("继续"));assert.equal(active().status,"running");assert.equal(active().progress.paused,false);
  assert.equal(invokes("pause_task")[0].taskId,active().taskId);assert.equal(invokes("resume_task")[0].taskId,active().taskId);
  await progress({canPause:false,currentFile:"正在保存…"});assert.equal(button("暂停"),undefined);
  await finish(handle,()=>latch.resolve(fileResult()));
});
test("暂停被后端拒绝时不伪造暂停状态",async()=>{
  const latch=pause();await mount({extract_archive:()=>latch.promise,pause_task:()=>false});
  const handle=await yieldRun(()=>single());await progress({canPause:true});await click(button("暂停"));
  assert.equal(active().status,"running");assert.equal(active().progress.paused,false);
  await finish(handle,()=>latch.resolve(fileResult()));
});
test("加密包预检要求密码，正确解锁后重新检查冲突并使用新编号",async()=>{
  const valid="临时本地测试值";
  await mount({check_extract_conflict:({options:o})=>{if(o.password!==valid)throw encrypted;return conflict;}});
  env.answers.push("仅本次错误值",valid);env.decisions.push("rename");
  await direct(()=>single());
  assert.equal(env.prompts.length,2);assert.match(env.prompts[1],/密码错误/);assert.equal(env.choices.length,1);
  const checked=options("check_extract_conflict");
  assert.equal(checked.length,3);assert.equal(new Set(checked.map(o=>o.taskId)).size,3);assert.equal(invokes("extract_archive").length,1);
  assert.equal(lastOption("extract_archive").taskId,checked[2].taskId);
  assert.equal(lastOption("extract_archive").password,valid);assert.equal(lastOption("extract_archive").overwrite,false);
  assert.equal(lastOption("extract_archive").autoRename,true);
  assert.equal(JSON.stringify([q.jobs,q.history,app()]).includes(valid),false);
});
test("解压阶段才发现密码错误，重试不能沿用第一次覆盖决定",async()=>{
  await mount({check_extract_conflict:()=>conflict,extract_archive:({options:o})=>{if(!o.password)throw encrypted;return fileResult();}});
  env.answers.push("临时本地测试值");env.decisions.push("overwrite","rename");await direct(()=>single());
  assert.deepEqual(options("extract_archive").map(o=>[o.overwrite,o.autoRename]),[[true,false],[false,true]]);
  assert.equal(env.choices.length,2);assert.equal(invokes("check_extract_conflict").length,2);
  assert.equal(active().status,"completed");
});
test("取消密码输入会中止当前操作，未调用写入或回收",async()=>{
  await mount({check_extract_conflict:()=>{throw encrypted;}});env.answers.push(null);await direct(()=>single());
  assert.equal(active(),null);assert.deepEqual(currentStatus(),["cancelled"]);assert.equal(invokes("extract_archive").length,0);assert.equal(invokes("trash_paths").length,0);
});
for(const [choice,label,overwrite,autoRename,dest,mode] of [
  ["overwrite","覆盖",true,false,target,"smart"],["rename","自动重命名",false,true,target,"smart"],
  ["skip","跳过",false,false,target,"smart"],["folder","另建目录",false,true,conflict.suggestedRenameDir,"here"],
]){
  test("冲突选择正确传给引擎 · "+label,async()=>{
    await mount({check_extract_conflict:()=>conflict});env.decisions.push(choice);await direct(()=>single());
    const o=lastOption("extract_archive");
    assert.deepEqual([o.overwrite,o.autoRename,o.destDir,o.extractMode,o.smartExtract],[overwrite,autoRename,dest,mode,mode==="smart"]);
    assert.equal(env.choices[0].isBatch,false);assert.equal(active().status,"completed");
  });
}
test("取消冲突对话框后不调用解压引擎",async()=>{
  await mount({check_extract_conflict:()=>conflict});env.decisions.push("cancel");await direct(()=>single());
  assert.equal(invokes("extract_archive").length,0);assert.deepEqual(currentStatus(),["cancelled"]);assert.equal(q.busy,false);
});
test("无需解决冲突时默认不覆盖，保留编码和选中路径",async()=>{
  await mount();app().setArchive({path:source});app().setEncodingOverride("GB18030");await direct(()=>single({selectedPaths:["说明.txt"]}));
  const o=lastOption("extract_archive");assert.deepEqual([o.overwrite,o.autoRename,o.encoding,o.selectedPaths],[false,true,"GB18030",["说明.txt"]]);
  assert.equal(active().canRemoveSource,false);assert.equal(trashToggle(),null);
});

test("批次按加入顺序执行，运行中展示字节速度、剩余时间和等候状态",async()=>{
  const gates=paths.map(()=>pause());let index=0,concurrent=0,peak=0;
  await mount({extract_archive:async()=>{concurrent++;peak=Math.max(peak,concurrent);try{return await gates[index++].promise;}finally{concurrent--;}}});
  const handle=await yieldRun(()=>batch());
  assert.equal(q.visible,true);assert.equal(q.busy,true);assert.equal(active().batch,true);
  assert.deepEqual(currentStatus(),["running","pending","pending"]);assert.equal(invokes("extract_archive").length,1);
  await progress({percent:25,currentFile:"进度条样本",speedBps:1024,processedBytes:1024,totalBytes:4096});
  assert.match(content(),/进度条样本/);assert.match(content(),/25% · 1.0 KB\/s · 剩余 00:00:03/);assert.match(content(),/等待/);
  await act(async()=>{gates[0].resolve(fileResult());await tick()});
  assert.deepEqual(currentStatus(),["completed","running","pending"]);assert.equal(active().archivePath,paths[1]);assert.equal(active().progress.percent,0);
  await act(async()=>{gates[1].resolve(fileResult());await tick()});
  assert.deepEqual(currentStatus(),["completed","completed","running"]);
  await finish(handle,()=>gates[2].resolve(fileResult()));
  assert.equal(peak,1);assert.equal(active(),null);assert.equal(q.busy,false);assert.equal(q.running.current,false);
  assert.deepEqual(options("extract_archive").map(o=>o.archivePath),paths);
  assert.equal(new Set(options("extract_archive").map(o=>o.taskId)).size,3);
  assert.match(content(),/成功 3 · 失败 0 · 取消 0 · 跳过 0/);
  await click(button("完成"));assert.equal(q.visible,false);assert.equal(q.history.length,3);
});
test("损坏包不阻断后续任务，重试仅执行失败项且保留旧会话记录",async()=>{
  let broken=true;
  await mount({extract_archive:({options:o})=>{if(broken&&o.archivePath===paths[1])throw damaged;return fileResult();}});
  await direct(()=>batch());assert.deepEqual(currentStatus(),["completed","error","completed"]);
  assert.match(content(),/压缩包损坏/);assert.match(content(),/成功 2 · 失败 1 · 取消 0 · 跳过 0/);
  const failed=q.jobs[1],oldTask=options("extract_archive")[1].taskId;
  broken=false;
  await click(button("重试失败项"));assert.deepEqual(currentStatus(),["completed"]);assert.equal(q.jobs[0].path,paths[1]);
  assert.notEqual(q.jobs[0].id,failed.id);assert.notEqual(lastOption("extract_archive").taskId,oldTask);
  assert.deepEqual(options("extract_archive").map(o=>o.archivePath),[...paths,paths[1]]);
  assert.equal(q.history.length,4);assert.equal(q.history.find(t=>t.id===failed.id).status,"error");
  await click(button("会话记录"));assert.match(content(),/成功 3 · 失败 1 · 取消 0 · 跳过 0/);
  await click(button("本次任务"));assert.match(content(),/成功 1 · 失败 0 · 取消 0 · 跳过 0/);
});
test("缺卷包单独报错，不影响下一包，未提交缺卷包解压",async()=>{
  await mount({inspect_volumes:({path:p})=>{if(p===paths[0])throw volumeError;return vol(p);}});
  await direct(()=>batch());assert.deepEqual(currentStatus(),["error","completed","completed"]);
  assert.equal(q.jobs[0].message,volumeError.message);assert.deepEqual(options("extract_archive").map(o=>o.archivePath),paths.slice(1));
});
test("选择同一组的第二卷、第一卷与重复路径时只处理一次",async()=>{
  const parts=["/in/archive.7z.001","/in/archive.7z.002","/in/archive.7z.003"];
  await mount({inspect_volumes:({path:p})=>parts.includes(p)?{...vol(parts[0]),paths:parts,multipart:true}:vol(p)});
  await direct(()=>batch([parts[1],parts[0],parts[2],source,source]));
  assert.deepEqual(options("extract_archive").map(o=>o.archivePath),[parts[0],source]);assert.equal(q.history.length,2);
});
test("同一批冲突决定仅本批复用，下一批重新询问",async()=>{
  await mount({check_extract_conflict:()=>conflict});env.rememberChoice=true;env.decisions.push("skip","rename");
  await direct(()=>batch());assert.equal(env.choices.length,1);assert.equal(env.choices[0].isBatch,true);
  assert.ok(options("extract_archive").every(o=>!o.autoRename&&!o.overwrite));
  assert.equal(env.params.remembered.current,null);
  await direct(()=>batch(paths.slice(0,2)));assert.equal(env.choices.length,2);
  assert.ok(options("extract_archive").slice(3).every(o=>o.autoRename&&!o.overwrite));
});
test("批量空输出计跳过、部分输出计成功并显示文件级跳过数",async()=>{
  await mount({extract_archive:({options:o})=>{
    if(o.archivePath===paths[0])return fileResult({extractedFiles:0,totalBytes:0,skippedFiles:3,sourceRemovable:false,conflicts:["x","y","z"]});
    if(o.archivePath===paths[1])return fileResult({extractedFiles:2,skippedFiles:1,sourceRemovable:false,conflicts:["u"]});
    throw damaged;
  }});
  await direct(()=>batch());assert.deepEqual(currentStatus(),["skipped","completed","error"]);
  assert.match(q.jobs[0].message,/写入 0 个文件 · 0 B · 跳过 3 · 冲突 3/);
  assert.match(q.jobs[1].message,/已解压 2 个文件 · 123 B · 跳过 1 · 冲突 1/);
  assert.match(content(),/成功 1 · 失败 1 · 取消 0 · 跳过 1/);
  assert.deepEqual(summarize(q.jobs),{pending:0,running:0,completed:1,error:1,cancelled:0,skipped:1});
});
for(const all of [false,true])test(all?"批量取消全部，待执行任务不调用引擎":"批量取消当前，其余任务继续执行",async()=>{
  const latch=pause();
  await mount({extract_archive:({options:o})=>o.archivePath===paths[0]?latch.promise:fileResult(),cancel_task:()=>{latch.reject(cancelled);return true;}});
  const handle=await yieldRun(()=>batch());const id=active().taskId;await click(button(all?"取消全部":"取消当前"));
  await act(async()=>{await handle.promise});
  assert.deepEqual(invokes("cancel_task"),[{taskId:id}]);assert.equal(invokes("extract_archive").length,all?1:3);
  assert.deepEqual(currentStatus(),all?["cancelled","cancelled","cancelled"]:["cancelled","completed","completed"]);
  assert.equal(active(),null);assert.equal(q.history.length,3);assert.equal(q.busy,false);
  assert.match(content(),all?/成功 0 · 失败 0 · 取消 3 · 跳过 0/:/成功 2 · 失败 0 · 取消 1 · 跳过 0/);
});
test("冲突检查尚未结束时取消本项，不会请求覆盖也不会提交解压",async()=>{
  const latch=pause();
  await mount({check_extract_conflict:({options:o})=>o.archivePath===paths[0]?latch.promise:{...conflict,hasConflict:false}});
  const handle=await yieldRun(()=>batch());assert.equal(active(),null);await click(button("取消当前"));
  await finish(handle,()=>latch.resolve(conflict));
  assert.deepEqual(currentStatus(),["cancelled","completed","completed"]);assert.equal(env.choices.length,0);
  assert.deepEqual(options("extract_archive").map(o=>o.archivePath),paths.slice(1));
});
test("完整性测试以任务形式进行，密码重试和失败隔离，不调用解压",async()=>{
  const testSecret="测试包临时输入";
  await mount({test_archive:({path:p,password})=>{
    if(p===paths[0]&&!password)throw encrypted;
    if(p===paths[1])throw damaged;
    return {checkedFiles:5,totalBytes:2048,elapsedMs:1250,volumes:1};
  }});env.answers.push(testSecret);
  await direct(()=>batch(paths,"test"));
  assert.deepEqual(currentStatus(),["completed","error","completed"]);
  assert.deepEqual(invokes("test_archive").map(o=>o.password),[null,testSecret,null,null]);
  assert.equal(JSON.stringify([q.history,q.jobs,app()]).includes(testSecret),false);
  assert.equal(invokes("extract_archive").length,0);assert.equal(invokes("check_extract_conflict").length,0);
  assert.match(content(),/完整性测试通过 · 5 个文件 · 2.0 KB · 1.25 秒/);
});
test("单任务完整性测试也打开批量任务窗口",async()=>{
  await mount();await direct(()=>q.startMany([source],"here",target,"test",false,false));
  assert.equal(q.visible,true);assert.equal(q.jobs.length,1);assert.equal(invokes("test_archive").length,1);assert.equal(active(),null);
});
test("批量模式不会因设置自动打开多个文件夹或回收任何来源",async()=>{
  await mount({extract_archive:()=>{app().patchActiveTask({deleteSourceAfterExtract:true});return fileResult();}},{openFolderAfterExtract:true,autoCloseProgressWindow:true});
  await direct(()=>batch());
  assert.equal(invokes("trash_paths").length,0);assert.equal(invokes("open_output_directory").length,0);assert.equal(invokes("reveal_in_file_manager").length,0);
  assert.equal(q.visible,true);assert.equal(q.history.length,3);
});
test("单任务取消后不接受过期进度，删除选项不会触发回收",async()=>{
  const latch=pause();await mount({extract_archive:()=>latch.promise,cancel_task:()=>{latch.reject(cancelled);return true;}});
  const handle=await yieldRun(()=>single());await click(trashToggle());await click(button("取消"));
  await act(async()=>{await handle.promise});await progress({percent:43,paused:true});
  assert.equal(active().status,"cancelled");assert.equal(active().progress.percent,0);assert.equal(invokes("trash_paths").length,0);assert.equal(q.busy,false);
});
test("单任务失败后保留可读错误，删除选项无效，滞后进度不会覆盖错误",async()=>{
  const latch=pause();await mount({extract_archive:()=>latch.promise});
  const handle=await yieldRun(()=>single());await click(trashToggle());await finish(handle,()=>latch.reject(damaged));
  await progress({percent:99,done:true});assert.equal(active().status,"error");assert.equal(active().errorMessage,damaged.message);
  assert.equal(active().progress.percent,0);assert.equal(invokes("trash_paths").length,0);
});
test("预检权限失败通过提示框给出明确原因，不写入输出",async()=>{
  await mount({check_extract_conflict:()=>{throw {code:"permission_denied",message:"无写入权限"};}});
  await direct(()=>single());assert.equal(app().toast.type,"error");assert.equal(app().toast.detail,"无写入权限");
  assert.equal(active(),null);assert.equal(invokes("extract_archive").length,0);assert.deepEqual(currentStatus(),["error"]);
});
test("默认成功不会回收原包",async()=>{
  await mount();await direct(()=>single());assert.equal(invokes("trash_paths").length,0);assert.equal(active().status,"completed");
});
for(const [label,res,allow] of [
  ["完整成功且无跳过",{},true],["引擎明确要求保留",{sourceRemovable:false},false],
  ["全部跳过",{extractedFiles:0,skippedFiles:2},false],["部分跳过",{skippedFiles:1},false],
  ["含失败文件",{failedFiles:1},false],["空包",{extractedFiles:0,totalBytes:0},false],
]){
  test("已明确勾选回收 · "+label+(allow?" · 允许":" · 保留"),async()=>{
    const latch=pause();await mount({extract_archive:()=>latch.promise});
    const handle=await yieldRun(()=>single());assert.equal(active().deleteSourceAfterExtract,false);
    await click(trashToggle());assert.equal(active().deleteSourceAfterExtract,true);
    await finish(handle,()=>latch.resolve(fileResult(res)));
    assert.deepEqual(invokes("trash_paths"),allow?[{paths:[source]}]:[]);
    if(!allow)assert.match(active().summary,/已保留原包/);
  });
}
for(const [label,partial,nested,multi] of [
  ["选中文件",true,false,false],["嵌套包",false,true,false],["分卷包",false,false,true],
]){
  test(label+"不显示回收选项，即使外部状态意外打开也不回收",async()=>{
    const latch=pause();
    await mount({extract_archive:()=>latch.promise,inspect_volumes:({path:p})=>({...vol(p),multipart:multi})});
    if(nested)app().setArchive({path:source,originPath:"/in/上级.zip"});
    const handle=await yieldRun(()=>single(partial?{selectedPaths:["中文.txt"]}:{}));
    assert.equal(active().canRemoveSource,false);assert.equal(trashToggle(),null);
    await act(async()=>app().patchActiveTask({deleteSourceAfterExtract:true}));
    await finish(handle,()=>latch.resolve(fileResult()));assert.equal(invokes("trash_paths").length,0);
  });
}
test("回收失败保留成功摘要与告警，并阻止自动关闭",async()=>{
  const latch=pause();await mount({extract_archive:()=>latch.promise,trash_paths:()=>{throw Error("测试回收被拒绝");}},{autoCloseProgressWindow:true});
  const handle=await yieldRun(()=>single());await click(trashToggle());await finish(handle,()=>latch.resolve(fileResult()));
  assert.equal(active().status,"completed");assert.match(active().summary,/原包未能移入回收站/);
});
test("自动关闭单任务时回到主窗口，并通过成功提示定位单文件",async()=>{
  await mount({},{autoCloseProgressWindow:true,openFolderAfterExtract:true});await direct(()=>single());
  assert.equal(active(),null);assert.equal(app().toast.type,"success");assert.equal(app().toast.actionReveal,true);
  assert.deepEqual(invokes("reveal_in_file_manager"),[{path:"/out/中文.txt"}]);
});
test("含跳过文件的单任务禁止自动关闭，并按真实字节汇总",async()=>{
  await mount({extract_archive:()=>fileResult({skippedFiles:2,totalBytes:4096,sourceRemovable:false})},{autoCloseProgressWindow:true});
  await direct(()=>single());assert.equal(active().skippedFiles,2);assert.match(active().summary,/4.0 KB · 跳过 2/);
});
test("独立窗口多包请求切换到主窗口，完成后保持汇总可见",async()=>{
  await mount();app().setStandaloneMode(true);await direct(()=>batch(paths,"extract",true));
  assert.equal(invokes("switch_to_main_window").length,1);assert.equal(app().standaloneMode,false);assert.equal(q.visible,true);
});
test("独立窗口自动关闭仅调用一次，防止重复关窗",async()=>{
  await mount({},{autoCloseProgressWindow:true});app().setStandaloneMode(true);await direct(()=>single({standaloneWindow:true}));
  assert.equal(invokes("plugin:window|close").length,1);
});
test("独立窗口预检失败后有可关闭的错误状态",async()=>{
  await mount({check_extract_conflict:()=>{throw damaged;}});app().setStandaloneMode(true);await direct(()=>single({standaloneWindow:true}));
  assert.equal(active().status,"error");assert.equal(active().standaloneWindow,true);assert.equal(active().errorMessage,damaged.message);assert.ok(button("关闭"));
});
test("Windows 盘符根目录的批量解压目的地应保留根分隔符",async()=>{
  await mount();const p="C:\\样本.zip";
  await direct(()=>q.startMany([p],"subfolder",null,"extract"));
  assert.equal(lastOption("extract_archive").destDir,"C:\\");
});
test("Unix 根目录中的压缩包在原位置解压时，目的地应为根目录",async()=>{
  await mount();await direct(()=>q.startMany(["/样本.zip"],"here",null,"extract"));
  assert.equal(lastOption("extract_archive").destDir,"/");
});

test("模拟 Tauri 真实事件总线传递动态暂停、进度和任务隔离",async()=>{
  const latch=pause();await mount({extract_archive:()=>latch.promise});
  const handle=await yieldRun(()=>single());
  const snap=active().progress;
  await act(async()=>emit("qpack://progress",{...snap,currentFile:"分段数据.bin",percent:55,canPause:true,processedBytes:550,totalBytes:1000}));
  assert.equal(active().progress.percent,55);assert.equal(active().progress.currentFile,"分段数据.bin");
  assert.ok(button("暂停"));
  await act(async()=>emit("qpack://progress",{...snap,taskId:"其它任务",percent:96,canPause:false}));
  assert.equal(active().progress.percent,55);
  await finish(handle,()=>latch.resolve(fileResult()));
  await act(async()=>emit("qpack://progress",{...snap,percent:83}));
  assert.equal(active().progress.percent,100);assert.equal(active().status,"completed");
});

const fillPassword=async value=>{await act(async()=>{
  const field=document.querySelector("input[type=password]");
  assert.ok(field);
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,"value").set.call(field,value);
  field.dispatchEvent(new Event("input",{bubbles:true}));
});};

test("真实密码框空值禁用、错误后清空、中文输入可提交且重试后重检",async()=>{
  const valid="测试本次输入";
  await mount({check_extract_conflict:({options:o})=>{if(o.password!==valid)throw encrypted;return conflict;}});
  env.modal=true;env.decisions.push("skip");
  const handle=await yieldRun(()=>single());
  const field=()=>document.querySelector("input[type=password]");
  assert.ok(field());assert.equal(button("确认").disabled,true);
  await fillPassword("错误测试值");await click(button("确认"));
  assert.match(content(),/密码错误/);assert.equal(field().value,"");assert.equal(button("确认").disabled,true);
  await fillPassword(valid);await click(button("确认"));await act(async()=>{await handle.promise});
  assert.equal(field(),null);assert.equal(active().status,"completed");
  assert.equal(invokes("check_extract_conflict").length,3);assert.equal(env.choices.length,1);
  assert.equal(JSON.stringify([q.history,q.jobs,app()]).includes(valid),false);
});

test("真实批量密码框点击取消，本项保留为取消，后续包继续",async()=>{
  await mount({check_extract_conflict:({options:o})=>{if(o.archivePath===paths[0])throw encrypted;return {...conflict,hasConflict:false};}});
  env.modal=true;
  const handle=await yieldRun(()=>batch());
  assert.ok(document.querySelector("input[type=password]"));assert.equal(q.busy,true);
  await click(button("取消"));await act(async()=>{await handle.promise});
  assert.deepEqual(currentStatus(),["cancelled","completed","completed"]);assert.equal(active(),null);
  assert.deepEqual(options("extract_archive").map(o=>o.archivePath),paths.slice(1));
});
test("使用 Windows UNC 共享目录时保留完整父路径",async()=>{
  await mount();const p="\\\\server\\share\\资料\\样本.zip";
  await direct(()=>q.startMany([p],"here",null,"extract"));
  assert.equal(lastOption("extract_archive").destDir,"\\\\server\\share\\资料");
});
test("部分结果自动定位真实文件，目录结果调用打开目录",async()=>{
  await mount({extract_archive:()=>fileResult({primaryTarget:"/out/目录",primaryTargetIsDir:true})},{openFolderAfterExtract:true});
  await direct(()=>single());
  assert.deepEqual(invokes("open_output_directory"),[{path:"/out/目录"}]);assert.equal(invokes("reveal_in_file_manager").length,0);
});
test("跳过全部文件时不自动打开或定位已有文件",async()=>{
  await mount({extract_archive:()=>fileResult({extractedFiles:0,skippedFiles:2,totalBytes:0,sourceRemovable:false})},{openFolderAfterExtract:true});
  await direct(()=>single());assert.equal(invokes("reveal_in_file_manager").length,0);assert.equal(invokes("open_output_directory").length,0);
  assert.deepEqual(currentStatus(),["skipped"]);assert.equal(active().skippedFiles,2);
});
for (const standaloneWindow of [true, false]) {
  for (const extractedFiles of [0, 1]) {
    const title = extractedFiles ? "部分解压" : "已全部跳过";
    test(`${standaloneWindow ? "访达独立窗口" : "应用内进度窗"} · ${title}的标题与文件统计一致`,async()=>{
      await mount({
        check_extract_conflict:()=>conflict,
        extract_archive:()=>fileResult({extractedFiles,skippedFiles:2,totalBytes:extractedFiles*123,
          sourceRemovable:false,conflicts:["甲","乙"],elapsedMs:1750})
      },{autoCloseProgressWindow:true});
      env.decisions.push("skip");
      await direct(()=>single({standaloneWindow}));
      assert.equal(lastOption("extract_archive").overwrite,false);
      const expected = `${title} 样本.zip`;
      if (standaloneWindow) assert.equal(invokes("plugin:window|set_title").at(-1).value,expected+" - QPack");
      else assert.ok(content().includes(expected),content());
      assert.ok(content().includes(extractedFiles ? "部分文件已跳过" : "所有文件均已跳过"));
      assert.doesNotMatch(content(),/解压操作已成功完成/);
      assert.match(active().summary,/跳过 2 · 冲突 2 · 1\.75 秒/);
      assert.equal(q.history[0].status,extractedFiles?"completed":"skipped");
      assert.equal(invokes("trash_paths").length,0);
      assert.equal(invokes("plugin:window|close").length,0);
      assert.ok(button("关闭"));
    });
  }
}
test("独立窗口 · 正常解压使用实际引擎耗时且保留成功提示",async()=>{
  await mount({extract_archive:()=>fileResult({elapsedMs:2345})});
  await direct(()=>single({standaloneWindow:true}));
  assert.equal(invokes("plugin:window|set_title").at(-1).value,"100% 已解压 样本.zip - QPack");
  assert.match(content(),/解压操作已成功完成/);
  assert.match(active().summary,/2\.35 秒/);
});
test("取消后清空停止标记，下一批任务正常运行",async()=>{
  const latch=pause();let first=true;
  await mount({extract_archive:()=>first?latch.promise:fileResult(),cancel_task:()=>{latch.reject(cancelled);return true;}});
  const handle=await yieldRun(()=>batch());await click(button("取消全部"));await act(async()=>{await handle.promise});
  assert.deepEqual(currentStatus(),["cancelled","cancelled","cancelled"]);
  first=false;await direct(()=>batch());assert.deepEqual(currentStatus(),["completed","completed","completed"]);
  assert.equal(q.history.length,6);assert.equal(q.busy,false);assert.equal(q.running.current,false);
});

// jsdom 无原生布局与 <dialog> 默认行为。测试只模拟视口、焦点和未阻止 Escape 后的浏览器 cancel 事件。
const {ArchiveBrowser} = real("./src/components/ArchiveBrowser");
const dialog = ()=>document.querySelector("dialog[open]");
const list = ()=>document.querySelector('[aria-label="压缩包文件列表"]');
const checkbox = name=>document.querySelector('input[aria-label="选择 '+name+'"]');
const eye = name=>document.querySelector('button[aria-label="预览 '+name+'"]');
const row = name=>document.querySelector('span[title="'+name+'"]');
const search = ()=>document.querySelector("input[type=text]");
const textPreview = ()=>document.querySelector("textarea[aria-label=文件内容]")?.value;
const press=async (key,target=document.activeElement,options={})=>{
  const event=new KeyboardEvent("keydown",{key,bubbles:true,cancelable:true,...options});
  await act(async()=>{
    target.dispatchEvent(event);
    if(key==="Escape"&&!event.defaultPrevented&&dialog()){
      dialog().dispatchEvent(new Event("cancel",{bubbles:false,cancelable:true}));
    }
    await tick();
  });
  return event.defaultPrevented;
};
const changeSearch = async value=>await act(async()=>{
  const field=search();
  field.focus();
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,"value").set.call(field,value);
  field.dispatchEvent(new Event("input",{bubbles:true}));
});
const enterArchive = async (overrides={},names=["A.txt","B.txt","子目录/","子目录/资料.txt","C.zip"])=>{
  Object.defineProperties(window.HTMLElement.prototype,{
    clientWidth:{get(){return 860;},configurable:true},
    clientHeight:{get(){return 432;},configurable:true},
    scrollTo:{value:function(x,y){this.scrollTop=(typeof x==="object"?x.top:y)||0;},configurable:true}
  });
  window.HTMLDialogElement.prototype.showModal=function(){
    this._previous=document.activeElement;this.open=true;
    this.querySelector("[autofocus],button:not(:disabled),input:not(:disabled)")?.focus();
  };
  window.HTMLDialogElement.prototype.close=function(){this.open=false;this._previous?.focus();};
  await mount({preview_entry:({entryPath})=>new TextEncoder().encode("内容 "+entryPath).buffer,...overrides});
  const entries=names.map((p,i)=>({path:p,name:p.replace(/\/$/,"").split("/").pop(),size:5,compressedSize:2,encrypted:false,index:i,isDir:p.endsWith("/"),modified:null}));
  const archive={path:source,fileName:"样本.zip",fileCount:4,dirCount:1,format:"zip",formatLabel:"ZIP",detectedEncoding:"UTF-8",archiveSize:10,totalUncompressedSize:25,engine:"Rust",entries};
  env.extracted=[];
  const nothing=()=>{};
  await act(async()=>{
    app().setArchive(archive);
    root.render(h(React.StrictMode,{},h(ArchiveBrowser,{onExtractFile:x=>env.extracted.push(x),onExtractSelected:nothing,onSmartExtractAll:nothing,onExtractHereAll:nothing,onExtractSubfolderAll:nothing,onExtractAllToFolder:nothing})));
    await tick();
  });
};
test("快捷键 · 选中行后空格仅发起一次预览，Esc 退回并保留选择，再按 Esc 清除选择",async()=>{
  await enterArchive();
  await click(row("A.txt"));
  assert.equal(document.activeElement,list());assert.deepEqual([...app().selectedPaths],["A.txt"]);
  assert.equal(await press(" "),true);
  assert.ok(dialog());assert.equal(invokes("preview_entry").length,1);assert.equal(textPreview(),"内容 A.txt");
  await press("Escape");assert.equal(dialog(),null);assert.deepEqual([...app().selectedPaths],["A.txt"]);
  assert.equal(document.activeElement,list());await press("Escape");assert.equal(app().selectedPaths.size,0);
});
test("快捷键 · 勾选复选框后焦点转回列表，空格打开中文说明，Esc 可退出再打开",async()=>{
  await enterArchive({},["安装与试用说明.txt","SHA256SUMS.txt"]);
  const box=checkbox("安装与试用说明.txt");box.focus();await click(box);assert.equal(document.activeElement,list());
  await press(" ");assert.equal(textPreview(),"内容 安装与试用说明.txt");assert.equal(box.checked,true);
  await press("Escape");assert.equal(dialog(),null);await press(" ");assert.equal(textPreview(),"内容 安装与试用说明.txt");
  assert.equal(invokes("preview_entry").length,2);
});
test("快捷键 · 方向键跳过压缩包和目录，回车与眼睛按钮均可预览",async()=>{
  await enterArchive({},["A.txt","B.zip","B文件夹/","C.txt"]);
  await click(row("A.txt"));await press("Enter");assert.equal(textPreview(),"内容 A.txt");
  await press("ArrowRight");assert.equal(textPreview(),"内容 C.txt");await press("ArrowLeft");assert.equal(textPreview(),"内容 A.txt");
  await press("Escape");await click(eye("C.txt"));assert.equal(textPreview(),"内容 C.txt");
  assert.deepEqual(invokes("preview_entry").map(o=>o.entryPath),["A.txt","C.txt","A.txt","C.txt"]);
});
test("快捷键 · 无选中、输入法合成或长按时不重复弹窗",async()=>{
  await enterArchive();await press(" ",list());assert.equal(dialog(),null);
  await click(row("A.txt"));await press(" ",list(),{isComposing:true});await press(" ",list(),{repeat:true});
  assert.equal(dialog(),null);assert.equal(invokes("preview_entry").length,0);
});
test("快捷键 · 在搜索框输入空格不弹预览，Esc 清空搜索并回到列表",async()=>{
  await enterArchive();await click(row("A.txt"));
  await press("f",list(),{metaKey:true});assert.equal(document.activeElement,search());
  assert.equal(await press(" "),false);assert.equal(dialog(),null);
  await changeSearch("资料");assert.equal(app().selectedPaths.size,0);assert.equal(app().searchQuery,"资料");
  await press("Escape");assert.equal(app().searchQuery,"");assert.equal(document.activeElement,list());
});
test("快捷键 · 搜索结果中打开目录后清空搜索及隐含选择，退回上级重新定位",async()=>{
  await enterArchive();await changeSearch("子目录");await click(row("子目录"));await press("Enter");
  assert.equal(app().currentDir,"子目录");assert.equal(app().searchQuery,"");assert.equal(app().selectedPaths.size,0);
  assert.ok(row("子目录/资料.txt"));await press("Backspace");assert.equal(app().currentDir,"");assert.deepEqual([...app().selectedPaths],["子目录"]);
});
test("快捷键 · 全选与反选仅针对当前可见文件",async()=>{
  await enterArchive();await click(row("A.txt"));await press("i",list(),{ctrlKey:true,shiftKey:true});
  assert.deepEqual([...app().selectedPaths].sort(),["B.txt","C.zip","子目录"].sort());
  await changeSearch("资料");await press("a",list(),{metaKey:true});assert.deepEqual([...app().selectedPaths],["子目录/资料.txt"]);
});
test("快捷键 · 批量任务弹窗、动态任务或压缩对话框存在时不触发背景预览",async()=>{
  await enterArchive();await click(row("A.txt"));
  const modal=document.createElement("section");modal.setAttribute("aria-modal","true");document.body.append(modal);
  await press(" ",list());modal.remove();
  app().openCompressModal([]);await press(" ",list());app().closeCompressModal();
  app().startTask({taskId:"queued",status:"running",progress:initialProgress("queued","extract")});await press(" ",list());app().clearActiveTask();
  assert.equal(invokes("preview_entry").length,0);assert.equal(dialog(),null);
});
test("快捷键 · 读取尚未结束时 Esc 退出，迟到的读取结果不覆盖第二次预览",async()=>{
  const pending=pause();await enterArchive({preview_entry:({entryPath:p})=>p==="A.txt"?pending.promise:new TextEncoder().encode(p).buffer});
  await click(row("A.txt"));await press(" ");assert.match(content(),/正在读取文件/);
  await press("Escape");assert.equal(dialog(),null);
  await click(row("B.txt"));await press(" ");assert.equal(textPreview(),"B.txt");
  await act(async()=>{pending.resolve(new TextEncoder().encode("A.txt").buffer);await tick()});assert.equal(textPreview(),"B.txt");
});
test("快捷键 · 右键菜单打开时空格不抢占，Esc 只关菜单",async()=>{
  await enterArchive();const name=row("A.txt");
  await act(async()=>{name.dispatchEvent(new MouseEvent("contextmenu",{bubbles:true,cancelable:true,clientX:100,clientY:120}));});
  assert.deepEqual([...app().selectedPaths],["A.txt"]);await press(" ",list());assert.equal(dialog(),null);
  await press("Escape",list());assert.deepEqual([...app().selectedPaths],["A.txt"]);await press(" ",list());assert.ok(dialog());
});
test("快捷键 · 内层包打开前 Esc 取消，迟到的临时路径只关闭一次",async()=>{
  const pending=pause();
  await enterArchive({open_nested_archive:()=>pending.promise,close_archive_session:()=>{}});
  await click(row("C.zip"));await press(" ");await press("Escape");assert.equal(dialog(),null);
  await act(async()=>{pending.resolve("/temp/test.zip");await tick()});
  assert.deepEqual(invokes("close_archive_session"),[{archivePath:"/temp/test.zip"}]);assert.equal(app().archive.path,source);
});
test("快捷键 · 加密预览输入框中空格和方向键不切换文件，Esc 可关",async()=>{
  await enterArchive({preview_entry:()=>{throw encrypted;}});
  await click(row("A.txt"));await press(" ");const field=document.querySelector("input[type=password]");assert.ok(field);
  await press(" ",field);await press("ArrowRight",field);assert.equal(invokes("preview_entry").length,1);
  await press("Escape",field);assert.equal(dialog(),null);assert.deepEqual([...app().selectedPaths],["A.txt"]);
});
test("快捷键 · 超限提示可转为只解压当前预览项",async()=>{
  await enterArchive({preview_entry:()=>{throw {code:"too_large",message:"超过预览大小上限"};}});
  await click(row("A.txt"));await press(" ");assert.match(content(),/超过预览大小上限/);
  await click(button("解压此文件…"));assert.deepEqual(env.extracted,["A.txt"]);assert.equal(dialog(),null);
});

test("完成后不再显示提交阶段的正在保存提示", async()=>{
  const latch=pause();
  await mount({extract_archive:()=>latch.promise});
  const h=await yieldRun(()=>single());
  const status="正在保存已完成的文件…";
  await progress({currentFile:status,canPause:false,percent:99});
  assert.ok(content().includes(status));
  await finish(h,()=>latch.resolve(fileResult()));
  assert.match(content(),/解压操作已成功完成/);
  assert.ok(!content().includes(status));
});

test("快捷键 · 密码框消失后焦点回到预览窗口，直接按右键能看下一个文件", async()=>{
  let unlocked=false;
  await enterArchive({preview_entry:({entryPath})=>{
    if(!unlocked)throw encrypted;
    return new TextEncoder().encode(entryPath).buffer;
  }},["A.txt","B.txt"]);
  await click(eye("A.txt"));
  await fillPassword("样本密码");
  unlocked=true;
  await click(button("确认"));
  assert.equal(textPreview(),"A.txt");
  assert.ok(dialog().contains(document.activeElement));
  await press("ArrowRight");
  assert.equal(textPreview(),"B.txt");
});
