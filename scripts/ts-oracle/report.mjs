import fs from "node:fs";
import path from "node:path";
import {put} from "./cli.mjs";

const json=x=>JSON.stringify(x,null,2);
export function failureWriter(dir,name,root,clusters) {
  let lastPath,lines;
  return f=>{
    const row=f.expected??f.decoy??f.actual;
    const kind=row.kind??"unknown";
    const cluster=kind+":"+f.reason;
    const metric=clusters[cluster]??={count:0,examples:[]};
    const relative="failures/"+cluster+"/"+(++metric.count)+".md";
    if (metric.examples.length<3) metric.examples.push(relative);
    const file=path.join(root,row.file);
    if (file!==lastPath) {
      lastPath=file;
      lines=file.startsWith(root+"/") && fs.existsSync(file) ? fs.readFileSync(file,"utf8").split(/\r?\n/) : [];
    }
    const shown=new Set();
    for (const n of [row.line,row.targetLine]) if (n) {
      for (let i=Math.max(1,n-1);i<=Math.min(lines.length,n+3);i++) shown.add(i);
    }
    const snippet=[...shown].sort((a,b)=>a-b).map(n=>n+" | "+lines[n-1].slice(0,280)).join("\n");
    const body=row.bytes && lines.length ? fs.readFileSync(file).subarray(...row.bytes).toString().slice(0,400) : "";
    put(path.join(dir,relative),[
      "# "+cluster,"","Corpus: "+name+"  ","File: "+row.file+"  ","Kind: "+kind+"  ",
      "Scratch: "+file+"  ","ID: "+(row.id??"—"),"",
      "Expected vs actual:","","```json",json({expected:f.expected??null,actual:f.actual??null,detail:f.detail,decoy:f.decoy}),"```","",
      "Directive and target (line prefixes added; long lines clipped):","","```ts",snippet,"```","",
      "Original expected body, first 400 characters:","","```ts",body,"```",""
    ].join("\n"));
  };
}

function table(header,rows) {
  return [header,header.map(()=>"---"),...rows].map(cells=>"| "+cells.join(" | ")+" |").join("\n");
}
const ratio=(n,total)=>total ? n+"/"+total+" ("+(100*n/total).toFixed(2)+"%)" : "—";
export function publish(dir,score) {
  const entries=Object.entries(score.corpora);
  const clusters=Object.entries(score.clusters).sort(([a,x],[b,y])=>y.count-x.count || a.localeCompare(b));
  score.failures=clusters.reduce((n,[,c])=>n+c.count,0);
  const out=[
    "# Aristo TypeScript differential oracle","",
    "Seed **"+score.seed+"** · "+(score.quick?"quick":"full")+" · TS "+score.typescript+" · "+score.bin,
    "", "Binary: "+score.binaryHash,"",
    "## S2 · Attachment and extraction","",
    table(["Corpus","Files","Targets","Directives","Extracted","Exact","Attachment","Body","Text","Decoy FP / seen","Blocked files","Crashes"],
      entries.map(([name,c])=>[name,c.files,c.targets,c.expected,c.extracted,ratio(c.exact,c.expected),
        ratio(c.attachment,c.expected),ratio(c.body,c.expected),ratio(c.text,c.expected),
        c.falsePositives+" / "+c.decoysChecked,c.blockedFiles,c.crashes])),
    "", "Exact = file, site, line, region and both hashes, with list/index agreement. Denominators include directives blocked by a failed file. Negatives in rejected files are checked independently by muting positives, preserving byte lengths. Each rejected file has one failure report plus all its rows in comparisons.ndjson.",
    "", "## S3 · Drift","",
    table(["Corpus","Exercised","No baseline (replaced)","Body edit","Other function","Blank above","Rewrap","Crashes"],entries.map(([name,c])=>
      [name,c.drift.samples,c.drift.blocked,...Object.values(c.drift.passed).map(n=>ratio(n,c.drift.samples)),c.drift.crashes])),
    "", "## S6 · Cold stamp --skip-canon","",
    table(["Corpus","Files","Directives","Wall (ms)","Peak RSS (MiB)","Exit","Retry calls"],entries.map(([name,c])=>
      [name,c.files,c.expected,c.perf.ms,c.perf.rss?(c.perf.rss/1048576).toFixed(1):"—",c.perf.stampExit??"signal",c.retries])),
    "", "Only exit 0 is a full-corpus timing. Failed runs retain the first measurement; retries isolate files for S2, never silently replace a measurement.",
    "", "### S6 · Successful-file cohort (only after a failed full stamp)","",
    table(["Corpus","Files","Directives","Wall (ms)","Peak RSS (MiB)","Exit"],entries.filter(([,c])=>c.eligible)
      .map(([name,c])=>[name,c.eligible.files,c.expected-c.blockedDirectives,c.eligible.ms,
        c.eligible.rss?(c.eligible.rss/1048576).toFixed(1):"—",c.eligible.stampExit??"signal"])),
    "", "The eligible/ workspace omits only files independently blocked in S2. Its timing is not a full-corpus pass.",
    "", "## Top failure clusters ("+score.failures+" failures)","",
    clusters.length?table(["Cluster","Count","Example"],clusters.slice(0,25).map(([label,v])=>
      [label,v.count,"[repro]("+v.examples[0]+")"])):"None.",
    "", "## Coverage notes","",
    ...entries.map(([name,c])=>"- "+name+": "+c.parseSkipped+" original files with compiler diagnostics; "+
      c.blockedDirectives+" directives and "+(c.decoys-c.decoysChecked)+" decoys blocked; "+c.decoysReplayed+" decoys replayed; "+c.unexpected+" unexpected ids."),
    "", "See <corpus>/comparisons.ndjson, targets.ndjson, decoys.ndjson, drift.json, diagnostics.json and attempts.json. Workspaces containing injected sources are under <corpus>/work/.",""
  ];
  put(path.join(dir,"report.md"),out.join("\n"));
  put(path.join(dir,"score.json"),json(score)+"\n");
}
