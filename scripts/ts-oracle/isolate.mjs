// Diagnostic only. Restore the original input and add one simple directive at
// the first rejected target. This does not modify any score or corpus.
import fs from "node:fs";
import path from "node:path";
import {enumerate,selectorName} from "./enumerate.mjs";
import {init,invoke,put} from "./cli.mjs";
import {sha} from "./inject.mjs";
import {corporaDir} from "./paths.mjs";

const dir=process.argv[2];
if (!dir) throw Error("Pass a completed score directory");
const score=JSON.parse(fs.readFileSync(path.join(dir,"score.json"),"utf8"));
if (!score.complete || score.binaryHash!==sha(fs.readFileSync(score.bin))) throw Error("incomplete or wrong binary");
const rows=[];
for (const cluster of Object.keys(score.clusters).filter(c=>c.endsWith(":rejected"))) {
  const folder=path.join(dir,"failures",cluster);
  for (const item of fs.readdirSync(folder).sort()) {
    const report=fs.readFileSync(path.join(folder,item),"utf8");
    const corpus=report.match(/^Corpus: (\S+)/m)[1];
    const {expected:e,detail}=JSON.parse(report.split("```json\n")[1].split("\n```")[0]);
    const file=e.file;
    const raw=fs.readFileSync(path.join(dir,corpus,"work",file),"utf8");
    const original=fs.readFileSync(path.join(corporaDir,corpus,file),"utf8");
    const index=enumerate(file,raw).targets.findIndex(t=>t.site===e.site &&
      Buffer.byteLength(raw.slice(0,t.lo))===e.bytes[0] && Buffer.byteLength(raw.slice(0,t.hi))===e.bytes[1]);
    const target=enumerate(file,original).targets[index];
    if (!target || target.site!==e.site) throw Error(file+": target mismatch");
    const selector=e.form==="site" ? "site = "+JSON.stringify(selectorName(e.site))+", " : "";
    const claim='// @aristo intent('+selector+'"one", verify = false, id = "one")\n';
    const mutant=selector ? original+"\n"+claim :
      original.slice(0,target.start)+"\n"+claim+original.slice(target.start);
    if (enumerate(file,mutant).errors.length) throw Error("invalid mutant: "+file);
    const root=path.join(dir,"isolation",corpus,e.id);
    init(root);
    put(path.join(root,file),mutant);
    const {error,actual}=invoke(score.bin,root);
    const result=error?"rejected":actual.has("one")?"accepted":"missing";
    let noDecorators;
    if (result==="accepted" && raw.includes("@oracleDecorator")) {
      const dest=path.join(dir,"no-decorators",corpus,e.id);
      init(dest);
      put(path.join(dest,file),raw.replace(/^[ \t]*@oracleDecorator\r?\n/gm,""));
      const variant=invoke(score.bin,dest);
      noDecorators={root:dest,accepted:!variant.error,error:variant.error};
    }
    rows.push({cluster,report:cluster+"/"+item,corpus,file,id:e.id,blocked:detail.blockedDirectives,
      result,error,root,noDecorators});
  }
}
put(path.join(dir,"isolation.json"),JSON.stringify(rows,null,2)+"\n");
console.log(rows.length,"files:",Object.fromEntries(Object.entries(Object.groupBy(rows,r=>r.result)).map(([k,v])=>[k,v.length])));
