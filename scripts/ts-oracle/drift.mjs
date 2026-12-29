import fs from "node:fs";
import path from "node:path";
import {edits,shuffled} from "./inject.mjs";
import {init,invoke,put} from "./cli.mjs";

const cases=["inside","foreign","blank","rewrap"];
export function drift(bin,root,output,expected,actual,rand,n,fail) {
  const rows=[], passed=Object.fromEntries(cases.map(c=>[c,0]));
  const candidates=shuffled(expected.filter(e=>e.form==="continuation"),rand);
  // Sample across kinds, and use at most one sample per file. Selection does
  // not depend on whether Aristo extracted the anchor; if a file has no
  // baseline, record that and continue to fill the sample from the same order.
  const kinds=new Set(),files=new Set();
  let crashes=0,blocked=0;
  for (const distinct of [true,false]) {
    for (const row of candidates) {
      if (files.size-blocked===n) break;
      if ((distinct && kinds.has(row.kind)) || files.has(row.file)) continue;
      const source=fs.readFileSync(path.join(root,row.file),"utf8");
      const variants=edits(source,row);
      if (!variants) continue;
      if (!actual.size && blocked>=n) break;
      files.add(row.file);
      const baseline=actual.get(row.id);
      const record={id:row.id,file:row.file,kind:row.kind,checks:{}};
      rows.push(record);
      if (!baseline) {
        record.blocked=true;
        blocked++;
        continue;
      }
      kinds.add(row.kind);
      const workspace=path.join(output,"drift",row.id);
      init(workspace);
      const target=path.join(workspace,row.file);
      put(target,source);
      const initial=invoke(bin,workspace);
      if (initial.error?.crash) crashes++;
      const original=initial.actual?.get(row.id);
      const valid=original?.body_hash===row.body_hash && original?.text_hash===row.text_hash &&
        baseline.body_hash===row.body_hash && baseline.text_hash===row.text_hash;
      for (const [name,variant] of Object.entries(variants)) {
        put(target,variant.source);
        const result=invoke(bin,workspace);
        if (result.error?.crash) crashes++;
        const a=result.actual?.get(row.id);
        const ok=valid && a && !a.inconsistent && a.site===row.site && a.covered_region===row.covered_region &&
          a.text_hash===row.text_hash && a.body_hash===variant.body_hash &&
          (name==="inside" ? a.body_hash!==original.body_hash : a.body_hash===original.body_hash);
        record.checks[name]=!!ok;
        if (ok) passed[name]++;
        else {
          const repro=path.join(output,"drift-failed",row.id,name);
          init(repro);
          put(path.join(repro,row.file),variant.source);
          fail({reason:"drift-"+name,expected:{...row,body_hash:variant.body_hash,
            line:row.line+Number(name==="blank")},actual:a??null,
            detail:{baseline,original,error:result.error??initial.error,repro}});
        }
        // Restore the baseline between trials so each restamp sees exactly
        // one independent edit rather than a transition between two edits.
        if (name!=="rewrap") {
          put(target,source);
          const reset=invoke(bin,workspace);
          if (reset.error?.crash) crashes++;
          if (reset.actual?.get(row.id)?.body_hash!==original?.body_hash)
            fail({reason:"drift-restore",expected:row,actual:reset.actual?.get(row.id)??null,detail:reset.error});
        }
      }
      fs.rmSync(workspace,{recursive:true,force:true});
    }
  }
  put(path.join(output,"drift.json"),JSON.stringify(rows,null,2)+"\n");
  return {samples:rows.length-blocked,blocked,passed,crashes};
}
