// Replayable inspection sample. The reviewer inspects the actual lines and
// boundaries, independent of the re-hash check (OpenSSL via macOS shasum).
import fs from "node:fs";
import path from "node:path";
import {execFileSync} from "node:child_process";
import {rng,shuffled} from "./inject.mjs";
const dir=process.argv[2];
if (!dir) throw Error("Pass a completed score directory");
const score=JSON.parse(fs.readFileSync(path.join(dir,"score.json"),"utf8"));
const review=[],differences=[],extras=[];
for (const name of Object.keys(score.corpora)) {
  const lines=fs.readFileSync(path.join(dir,name,"comparisons.ndjson"),"utf8").trim().split("\n");
  const rows=lines.map(line=>JSON.parse(line)).filter(r=>r.actual);
  const sample=shuffled(rows,rng([score.seed,name,"audit"]));
  for (const row of sample.slice(0,2)) review.push({name,...row});
  for (const row of sample.slice(2,4)) extras.push({name,...row});
  for (const row of rows) if (row.reason) differences.push({name,...row});
}
review.push(...shuffled(differences,rng([score.seed,"mismatches"])).filter(r=>!review.some(x=>x.name===r.name && x.expected.id===r.expected.id)).slice(0,2));
review.push(...shuffled(extras,rng([score.seed,"extras"])).slice(0,Math.max(0,20-review.length)));
const sum=bytes=>"sha256:"+execFileSync("/usr/bin/shasum",["-a","256"],{input:bytes,encoding:"utf8"}).split(" ")[0];
const short=s=>s.length<=200?s:s.slice(0,112)+" … "+s.slice(-80);
for (const [i,{name,expected:e,actual:a,reason}] of review.entries()) {
  const buf=fs.readFileSync(path.join(dir,name,"work",e.file)), body=buf.subarray(...e.bytes);
  const lines=buf.toString().split(/\r?\n/);
  const claim="Oracle claim for "+e.id+" (stable)";
  const hdr=lines.slice(e.line-1,e.line+Number(e.form==="continuation")).join("\n").trim();
  if (!hdr.includes(e.id) || sum(body)!==e.body_hash || sum(claim)!==e.text_hash) throw Error(e.id);
  console.log((i+1)+". "+name+"/"+e.file+":"+e.line+" "+e.id+" "+e.kind+" "+e.form+" "+(reason??"exact"));
  console.log("  "+short(hdr)+"\n  target L"+e.targetLine+" "+short(lines[e.targetLine-1].trim()));
  console.log("  expected "+short(e.site)+" "+e.covered_region+" ["+e.bytes+"] "+e.body_hash.slice(7,17)+" "+e.text_hash.slice(7,17));
  console.log("  actual   "+short(a.site)+" "+a.covered_region+" L"+a.line+" "+a.body_hash.slice(7,17)+" "+a.text_hash.slice(7,17));
  console.log("  body "+JSON.stringify(short(body.toString())));
}
