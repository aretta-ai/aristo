import fs from "node:fs";
import path from "node:path";
import {spawnSync} from "node:child_process";
import {records} from "./compare.mjs";

const config="[doc]\ncommit_artifacts = false\n[telemetry]\nenabled = false\n[index]\nexclude = []\n";
const maxBuffer=512*1024*1024;
const env={...process.env,ARISTO_NO_UPDATE_NOTIFIER:"1",NO_COLOR:"1"};
export function put(file,text) {
  fs.mkdirSync(path.dirname(file),{recursive:true});
  fs.writeFileSync(file,text);
}
export function init(root) {
  put(path.join(root,"aristo.toml"),config);
}

function result(proc,op) {
  if (proc.error) throw proc.error;
  if (proc.status!==0) {
    const problem=(proc.stderr||proc.stdout).slice(0,2000);
    const err=new Error(op+" failed: "+problem);
    err.crash=!!proc.signal || proc.status===101 || proc.status>128 || /panicked at|signal \d+/.test(problem);
    throw err;
  }
  return proc.stdout;
}

export function readIndex(root) {
  // Use a TOML parser, not a line regex. Keep Bun away from corpus config;
  // the only input is the generated index, not any executable corpus file.
  const code='import fs from "node:fs"; process.stdout.write(JSON.stringify(Bun.TOML.parse(fs.readFileSync(process.argv.at(-1),"utf8"))));';
  const toml=spawnSync("bun",["-e",code,path.join(root,".aristo/index.toml")],
    {cwd:import.meta.dirname,env,maxBuffer,encoding:"utf8"});
  return JSON.parse(result(toml,"index.toml parse"));
}

export function invoke(bin,root,timed=false,stampOnly=false) {
  const options={cwd:root,env,maxBuffer,encoding:"utf8"};
  const command=["stamp","--skip-canon"];
  const start=performance.now();
  // Peak RSS in bytes: BSD time -l reports bytes, GNU time -v reports KiB.
  const flag=process.platform==="darwin" ? "-l" : "-v";
  const proc=timed ? spawnSync("/usr/bin/time",[flag,bin,...command],options) : spawnSync(bin,command,options);
  const ms=Math.round((performance.now()-start)*10)/10;
  const bsd=proc.stderr?.match(/(\d+)\s+maximum resident set size/)?.[1];
  const gnu=proc.stderr?.match(/Maximum resident set size \(kbytes\): (\d+)/)?.[1];
  const rss=Number(bsd ?? (gnu && gnu*1024))||null;
  const stats={ms,rss,stampExit:proc.status};
  try {
    result(proc,"stamp");
    if (stampOnly) return {stats};
    const index=readIndex(root);
    const list=spawnSync(bin,["list","--json"],options);
    const actual=records(JSON.parse(result(list,"list")),index);
    return {stats,actual};
  } catch(e) {
    const message=e.message.split(/\n\s*[0-9.]+ real\s|\n\s*Command being timed:/)[0].trim();
    return {stats,error:{message,crash:!!e.crash}};
  }
}

// Preserve an unsuccessful full-run measurement. Isolate a failed walk to its
// file(s) in fresh shards, never delete a row or silently count a retry as green.
export function extract(bin,root,files) {
  const actual=new Map(), blocked=new Map(), attempts=[];
  const scratch=fs.mkdtempSync(path.join(path.dirname(root),"replay-"));
  function collect(batch,cwd,timed=false) {
    if (!timed) {
      init(cwd);
      for (const file of batch) {
        const dest=path.join(cwd,file);
        fs.mkdirSync(path.dirname(dest),{recursive:true});
        fs.copyFileSync(path.join(root,file),dest);
      }
    }
    const run=invoke(bin,cwd,timed);
    attempts.push({...run.stats,files:batch.length,error:run.error});
    if (!run.error) {
      for (const [id,row] of run.actual) {
        if (actual.has(id)) row.inconsistent={duplicate:true};
        actual.set(id,row);
      }
      return;
    }
    const culprit=batch.find(file=>run.error.message.includes("/"+file+":") ||
      run.error.message.includes("parse "+file+":"));
    if (culprit || batch.length===1) blocked.set(culprit??batch[0],run.error);
    const rest=culprit ? batch.filter(f=>f!==culprit) : batch;
    if (batch.length<=1 || !rest.length) return;
    if (!culprit && !run.error.crash && !/parse|line \d+/i.test(run.error.message)) {
      // A non-source failure (e.g. invalid config) is global, not N independent file bugs.
      for (const file of rest) blocked.set(file,run.error);
      return;
    }
    const width=culprit && rest.length<=24 ? rest.length : Math.ceil(rest.length/2);
    for (let i=0;i<rest.length;i+=width)
      collect(rest.slice(i,i+width),path.join(scratch,String(attempts.length)));
  }
  try { collect(files,root,true); }
  finally { fs.rmSync(scratch,{recursive:true,force:true}); }
  let eligible;
  // Fail-fast perf is not a throughput measurement. Also time one clean stamp
  // on all non-blocked files together, retaining that workspace for profiling.
  if (blocked.size && blocked.size<files.length) {
    const subset=path.join(path.dirname(root),"eligible");
    init(subset);
    for (const file of files) if (!blocked.has(file)) {
      const dest=path.join(subset,file);
      fs.mkdirSync(path.dirname(dest),{recursive:true});
      fs.copyFileSync(path.join(root,file),dest);
    }
    const result=invoke(bin,subset,true,true);
    eligible={...result.stats,files:files.length-blocked.size,error:result.error};
  }
  return {actual,blocked,attempts,eligible};
}
