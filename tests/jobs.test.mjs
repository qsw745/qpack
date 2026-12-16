import test from "node:test";
import assert from "node:assert/strict";
import {
  applyConflict, collidingInputs, distinctArchives, mayTrash, runSequential,
  summarize, targetExtension, FORMATS,
} from "../src/lib/jobs.ts";

const job = {kind:"extract",path:"d.zip",mode:"here",destDir:"tmp",status:"pending",id:"0"};
const success = {extractedFiles:3,sourceRemovable:true,skippedFiles:0,failedFiles:0};
for (const [label,params,result,allowed] of [
  ["完整成功", {},{},true],
  ["嵌套压缩包",{nested:true},{},false],
  ["只解压选中项目",{selectedPaths:["a"]},{},false],
  ["空压缩包",{},{extractedFiles:0},false],
  ["跳过文件",{},{skippedFiles:1},false],
  ["写入失败",{},{failedFiles:1},false],
  ["后端未授权",{},{sourceRemovable:false},false],
]) test("回收条件 / "+label,()=>assert.equal(mayTrash({...job,...params},{...success,...result}),allowed));

for(const [choice,overwrite,rename,dest] of [
  ["overwrite",true,false,"old"],["rename",false,true,"old"],
  ["skip",false,false,"old"],["folder",false,true,"new"],
]) test("冲突 / "+choice,()=>{
  const base={extractMode:"smart",destDir:"old",smartExtract:true,password:"中文"};
  const result=applyConflict(base,{suggestedRenameDir:"new"},choice);
  assert.deepEqual(result,{...base,overwrite,autoRename:rename,destDir:dest,
    smartExtract:choice!=="folder",extractMode:choice==="folder"?"here":"smart"});
  assert.equal(base.destDir,"old");
});
test("冲突 / 取消不读写",()=>assert.equal(applyConflict({},{},"cancel"),null));

for(const [path,format,result] of [
  ["C:\\图片\\壁纸.tar.gz","zip","C:\\图片\\壁纸.zip"],
  ["/tmp/项目.2.0.7z","tar-zst","/tmp/项目.2.0.tar.zst"],
  ["/磁盘/我的文档.DMG","seven-z","/磁盘/我的文档.7z"],
  ["/Desktop/中文","tar-bz2","/Desktop/中文.tar.bz2"],
  ["/home/a.tar.xz","dmg","/home/a.dmg"],
]) test("保留手填目录和名称 / "+format,()=>assert.equal(targetExtension(path,format),result));

for(const [label,list,conflict] of [
  ["同名",["/a/b.txt","/b/b.txt"],true],
  ["跨平台大小写",["C:\\目录\\A.txt","D:\\目录\\a.txt"],true],
  ["等价字符",["/a/é/","/b/e\u0301"],true],
  ["扩展名不同",["/a/a.txt","/b/a.csv"],false],
]) test("输入检查 / "+label,()=>assert.equal(collidingInputs(list),conflict));

test("文件选择清单 / 别名和分卷",()=>{
  assert.equal(new Set(FORMATS).size,FORMATS.length);
  for(const name of ["001","r00","z01","iso","dmg","cab","apk","esd","zstd","tbz2","txz","tgz","tzst","epub","lha"])
    assert.ok(FORMATS.includes(name));
});

test("同组分卷去重、损坏项保留、原顺序保留",async()=>{
  const paths=["a.zip.001","a.zip.002","a.zip.003"];
  const result=await distinctArchives([paths[2],"bad",paths[1],paths[0],"bad","z"],async p=>{
    if(p==="bad")throw Error();
    return p==="z"?{firstPath:p,paths:[p]}:{firstPath:paths[0],paths};
  });
  assert.deepEqual(result,[paths[0],"bad","z"]);
});

const jobs=[1,2,3,4].map(id=>({...job,id:String(id)}));
async function sequence(perform,stop=()=>false) {
  const events=[];
  await runSequential(jobs,stop,perform,row=>events.push(row),e=>e.message);
  return events;
}
test("按顺序执行且任务状态独立",async()=>{
  let active=0;
  const events=await sequence(async j=>{
    assert.equal(++active,1);
    await new Promise(resolve=>setTimeout(resolve,2));
    active--;
    return {output:j.id};
  });
  assert.deepEqual(events.map(j=>j.status),Array(4).fill(["running","completed"]).flat());
  assert.deepEqual(events.filter(j=>j.status==="completed").map(j=>j.output),["1","2","3","4"]);
  assert.ok(jobs.every(j=>j.status==="pending"));
});
test("单项损坏或取消继续，汇总区分跳过",async()=>{
  const events=await sequence(async j=>{
    if(j.id==="1")throw Error("损坏.zip");
    return {status:{"2":"cancelled","3":"skipped","4":"completed"}[j.id]};
  });
  assert.equal(events[1].message,"损坏.zip");
  assert.deepEqual(summarize(events.filter(j=>j.status!=="running")),
    {completed:1,error:1,cancelled:1,skipped:1,pending:0,running:0});
});
test("取消全部终止后续调用并逐项标记",async()=>{
  let stopped=false;
  let calls=0;
  const events=await sequence(async()=>{calls++; stopped=true;return {status:"cancelled"};},()=>stopped);
  assert.equal(calls,1);
  assert.equal(summarize(events).cancelled,4);
});
