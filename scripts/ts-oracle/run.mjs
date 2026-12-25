import fs from "node:fs";
import path from "node:path";
import {parseArgs} from "node:util";
import {createHash} from "node:crypto";
import {version} from "./enumerate.mjs";
import {inject,rng,sha,shuffled,decoyReplay} from "./inject.mjs";
import {compare} from "./compare.mjs";
import {init,extract,put,invoke} from "./cli.mjs";
import {drift} from "./drift.mjs";
import {failureWriter,publish} from "./report.mjs";
import {corporaDir,scoresDir,defaultBin,manifest} from "./paths.mjs";

const corpora=Object.keys(manifest.corpora);
const {values}=parseArgs({options:{corpus:{type:"string",multiple:true},seed:{type:"string",default:"1"},quick:{type:"boolean",default:false}}});
const names=[...new Set(values.corpus??corpora)];
for (const name of names) if (!corpora.includes(name)) throw Error("Unknown corpus: "+name+" (choose "+corpora.join(", ")+")");
if (!/^\d+$/.test(values.seed) || !Number.isSafeInteger(+values.seed)) throw Error("--seed must be a non-negative safe integer");
const seed=Number(values.seed), quick=values.quick;
for (const name of names) if (!fs.existsSync(path.join(corporaDir,name)))
  throw Error("Missing corpus "+name+" in "+corporaDir+": run fetch-corpora.mjs or pass --corpus");
const bin=path.resolve(process.env.ARISTO_BIN??defaultBin);
fs.accessSync(bin,fs.constants.X_OK);
const stamp=new Date().toISOString().replace(/[:.]/g,"-");
const dir=path.join(scoresDir,stamp);
fs.mkdirSync(dir,{recursive:true});
fs.mkdirSync(path.join(dir,"failures"));
console.log(dir);
const score={bin,binaryHash:sha(fs.readFileSync(bin)),typescript:version,seed,quick,requested:names,corpora:{},clusters:{}};
const skip=new Set(["target",".git","node_modules",".aristo"]);
function walk(root,rel="") {
  const files=[];
  for (const item of fs.readdirSync(path.join(root,rel),{withFileTypes:true})) {
    const file=path.join(rel,item.name);
    if (item.isDirectory() && !skip.has(item.name)) files.push(...walk(root,file));
    if (item.isFile() && /\.(?:[cm]?[jt]s|[jt]sx)$/.test(item.name)) files.push(file);
  }
  return files;
}
function sample(files,rand) {
  const candidates=shuffled(files,rand);
  const byExtension=new Map(candidates.map(f=>[f.endsWith(".d.ts")?".d.ts":path.extname(f),f]));
  return [...new Set([...byExtension.values(),...candidates])].slice(0,10).sort();
}
const histogram=(array,key)=>{
  const result=Object.create(null);
  for (const entry of array) result[entry[key]]=(result[entry[key]]??0)+1;
  return result;
};
const ndjson=rows=>rows.map(x=>JSON.stringify(x)+"\n").join("");

function run(name) {
  console.log(name+": instrumenting");
  const input=path.join(corporaDir,name),output=path.join(dir,name),root=path.join(output,"work");
  const allFiles=walk(input).sort(), files=quick ? sample(allFiles,rng([seed,name,"files"])) : allFiles;
  if (!files.length) throw Error("empty corpus "+name);
  const expected=[],decoys=[],diagnostics=[];
  const hash=createHash("sha256");
  const fail=failureWriter(dir,name,root,score.clusters);
  init(root);
  let id=0,targets=0;
  for (const file of files) {
    const original=fs.readFileSync(path.join(input,file));
    hash.update(file+"\0"+original.length+"\0").update(original);
    if (!original.equals(Buffer.from(original.toString()))) throw Error("invalid UTF-8: "+file);
    const result=inject(file,original.toString(),rng([seed,name,file]),()=>++id);
    if (result.errors.length) diagnostics.push({file,errors:result.errors});
    put(path.join(root,file),result.source);
    targets+=result.targets.length;
    fs.appendFileSync(path.join(output,"targets.ndjson"),ndjson(result.targets.map(t=>({file,...t}))));
    for (const e of result.expected) expected.push(e);
    for (const e of result.decoys) decoys.push(e);
  }
  put(path.join(output,"diagnostics.json"),JSON.stringify(diagnostics,null,2));
  put(path.join(output,"decoys.ndjson"),ndjson(decoys));
  console.log(name+": stamping",files.length,"files,",expected.length,"directives");
  const {actual,blocked,attempts,eligible}=extract(bin,root,files);
  put(path.join(output,"attempts.json"),JSON.stringify(attempts,null,2));
  const checked=expected.filter(e=>!blocked.has(e.file));
  const muted=decoys.filter(d=>blocked.has(d.file));
  let negativeError;
  if (muted.length) {
    const replay=path.join(output,"negatives");
    init(replay);
    for (const file of blocked.keys()) {
      const source=fs.readFileSync(path.join(root,file),"utf8");
      put(path.join(replay,file),decoyReplay(source,expected.filter(e=>e.file===file)));
    }
    const run=invoke(bin,replay);
    negativeError=run.error;
    if (negativeError) fail({reason:"decoy-replay",decoy:muted[0],detail:negativeError});
    else for (const [id,row] of run.actual) actual.set(id,row);
  }
  const failures=compare(checked,actual,decoys);
  const errorsById=new Map(failures.map(f=>[(f.expected??f.actual).id,f.reason]));
  for (const f of failures) fail(f);
  for (const [file,error] of blocked) {
    const line=Number(error.message.match(/line (\d+)/)?.[1]);
    const subset=expected.filter(e=>e.file===file);
    const representative=subset.find(e=>e.line===line)??subset[0]??{file,line,kind:"file"};
    fail({reason:error.crash?"crash":"rejected",expected:representative,actual:null,
      detail:{error,blockedDirectives:subset.length}});
  }
  if (attempts[0].error && !blocked.size)
    fail({reason:"batch-error",expected:expected[0]??{file:files[0]},detail:attempts[0].error});
  const c={files:files.length,available:allFiles.length,sourceHash:"sha256:"+hash.digest("hex"),
    targets,parseSkipped:diagnostics.length,expected:expected.length,kinds:histogram(expected,"kind"),
    forms:histogram(expected,"form"),extracted:actual.size,exact:0,attachment:0,text:0,body:0,
    blockedFiles:blocked.size,blockedDirectives:expected.length-checked.length,decoys:decoys.length,
    decoysChecked:decoys.length-(negativeError?muted.length:0),decoysReplayed:muted.length,negativeError,
    falsePositives:failures.filter(f=>f.decoy).length,unexpected:failures.filter(f=>f.reason==="unexpected").length,
    crashes:attempts.filter(a=>a.error?.crash).length+Number(!!eligible?.error?.crash)+Number(!!negativeError?.crash),
    perf:attempts[0],eligible,retries:attempts.length-1};
  const fd=fs.openSync(path.join(output,"comparisons.ndjson"),"w");
  let buffer="";
  for (const e of expected) {
    const a=actual.get(e.id);
    const reason=blocked.has(e.file)?"blocked":errorsById.get(e.id)??null;
    if (!reason) c.exact++;
    if (a && !a.inconsistent) {
      if (["file","site","covered_region","line"].every(k=>a[k]===e[k])) c.attachment++;
      if (a.body_hash===e.body_hash) c.body++;
      if (a.text_hash===e.text_hash) c.text++;
    }
    buffer+=JSON.stringify({expected:e,actual:a??null,reason})+"\n";
    if (buffer.length>262144) {fs.writeSync(fd,buffer);buffer="";}
  }
  fs.writeSync(fd,buffer);
  fs.closeSync(fd);
  console.log(name+":",c.exact+"/"+c.expected,"exact,",c.blockedFiles,"rejected files,",c.perf.ms,"ms; drift");
  c.drift=drift(bin,root,output,expected,actual,rng([seed,name,"drift"]),quick?2:12,fail);
  return c;
}
for (const name of names) {
  score.corpora[name]=run(name);
  publish(dir,score);
}
if (sha(fs.readFileSync(bin))!==score.binaryHash) throw Error("ARISTO_BIN changed during run; discard this mixed score");
score.complete=true;
score.pass=score.failures===0 && Object.values(score.corpora).every(c=>
  c.expected>0 && c.exact===c.expected && !c.parseSkipped && !c.crashes && !c.perf.error &&
  c.drift.samples>0 && !c.drift.crashes && Object.values(c.drift.passed).every(n=>n===c.drift.samples));
publish(dir,score);
console.log(score.pass?"PASS":"FAIL",score.failures,"failures:",dir+"/report.md");
if (!score.pass) process.exitCode=1;
