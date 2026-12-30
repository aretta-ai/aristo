import fs from "node:fs";
import path from "node:path";
import {enumerate} from "./enumerate.mjs";
import {repo} from "./paths.mjs";

const dir=path.join(repo,"crates/aristo-core/tests/fixtures/ts_corpus");
const expected=JSON.parse(fs.readFileSync(path.join(dir,"expected.json"),"utf8"));
const files=new Map();
let failed=0;
for (const r of expected) {
  if (!files.has(r.file)) {
    const source=fs.readFileSync(path.join(dir,r.file),"utf8");
    const targets=enumerate(r.file,source).targets.map(t=>({
      site:t.site,covered_region:t.covered_region,body:source.slice(t.lo,t.hi),
      line:source.slice(0,t.start).split("\n").length
    }));
    files.set(r.file,{targets,lines:source.split("\n")});
  }
  const {targets,lines}=files.get(r.file);
  const comment=lines[r.line-1];
  const site=comment.match(/\(\s*site\s*=\s*"([^"]+)"/)?.[1];
  const t=site ? targets.find(t=>t.site.slice(t.site.indexOf(" ")+1)===site)
    : targets.find(t=>t.line>r.line);
  if (!comment.includes("@aristo "+r.kind) || !t || ["site","covered_region","body"].some(k=>t[k]!==r[k])) {
    console.error(r.file+":"+r.line, {comment,expected:r,actual:t});
    failed++;
  }
}
console.log("Golden enumerator:", expected.length-failed,"passed,",failed,"failed,", files.size,"files");
if (failed || !expected.length) process.exitCode=1;
