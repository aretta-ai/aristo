import {createHash} from "node:crypto";
import {enumerate,selectorName} from "./enumerate.mjs";

export const sha = bytes => "sha256:"+createHash("sha256").update(bytes).digest("hex");
export const normalized = s => s.replace(/^\p{White_Space}+|\p{White_Space}+$/gu,"").replace(/[ \t\r\n\f]+/g," ");
export function rng(seed) {
  let state=createHash("sha256").update(String(seed)).digest().readUInt32LE();
  return () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let t = Math.imul(state ^ state>>>15, 1|state);
    t ^= t + Math.imul(t ^ t>>>7, 61|t);
    return ((t ^ t>>>14)>>>0)/4294967296;
  };
}
export function shuffled(a,rand) {
  a=a.slice();
  for (let i=a.length-1;i>0;i--) {
    const j=Math.floor(rand()*(i+1));
    [a[i],a[j]]=[a[j],a[i]];
  }
  return a;
}

// Convert an ordered sweep of UTF-16 positions to byte offsets in linear time,
// even for nested targets and files with thousands of single-line declarations.
function positions(source,offsets) {
  const map=new Map();
  let bytes=0,last=0,line=1;
  for (const at of [...new Set(offsets)].sort((a,b)=>a-b)) {
    const slice=source.slice(last,at);
    bytes+=Buffer.byteLength(slice);
    line+=slice.split("\n").length-1;
    map.set(at,{bytes,line});
    last=at;
  }
  return map;
}

// If a file fails on a positive target, keep its negatives independently
// observable. Replace only the known directive tokens with an equal-width word.
export function decoyReplay(source,expected) {
  const lines=source.split("\n");
  for (const e of expected) {
    const i=e.line-1;
    if (!lines[i].includes("@aristo intent")) throw Error("bad replay location: "+e.id);
    lines[i]=lines[i].replace("@aristo intent","@ignore intent");
  }
  return lines.join("\n");
}

const peer="function __oraclePeer() { return 0; }";
function appendDecoys(file,next,nl) {
  const decoys=[];
  let suffix=nl;
  function fake(kind,prefix,postfix) {
    const id="decoy_"+next();
    suffix+=prefix;
    decoys.push({id,file,kind:"decoy-"+kind,offset:suffix.length});
    suffix+='// @aristo intent("must not bind", verify = false, id = "'+id+'")'+postfix+nl;
  }
  fake("string","const __oracleString = '","';");
  fake("template","const __oracleTemplate = `literal"+nl,nl+"`;");
  fake("block","/*"+nl,nl+"*/");
  if (/\.(?:tsx|[cm]?jsx?)$/.test(file)) fake("jsx","const __oracleJSX = <span>"+nl,nl+"</span>;");
  return {suffix:suffix+peer+nl,decoys};
}

export function inject(file,original,rand,next) {
  const {targets,errors}=enumerate(file,original);
  if (errors.length) return {source:original,errors,expected:[],decoys:[],targets:[]};
  const nl=original.includes("\r\n") ? "\r\n" : "\n";
  const names=new Map(), owners=new Map();
  for (const t of targets) {
    if (t.kind==="statement") {
      if (!owners.has(t.owner)) owners.set(t.owner,[]);
      owners.get(t.owner).push(t);
    } else {
      const name=selectorName(t.site);
      names.set(name,(names.get(name)??0)+1);
    }
  }
  const chosen=new Set([...owners.values()].map(a=>a[Math.floor(rand()*a.length)]));
  let source="", prev=0;
  const expected=[], explicit=[];
  function directive(index,form,indent,selector="") {
    const id="auto_"+next();
    const claim="Oracle  claim for "+id+" (stable)";
    const text=form==="continuation" ? claim.replace(" for ",nl+indent+"//     for ") : claim;
    const line='// @aristo intent('+selector+'"'+text+'", verify = false, id = "'+id+'")'+nl;
    const entry={file,id,index,form,text_hash:sha(normalized(claim))};
    if (selector) explicit.push({line,entry});
    else {
      expected.push({...entry,offset:source.length});
      source+=line+indent;
    }
  }
  for (const [i,t] of targets.entries()) {
    // A comment in an expression used as a computed property name would also
    // become part of the enclosing member's site. Enumerate, don't inject there.
    if (t.insideKey || (t.kind==="statement" && !chosen.has(t))) continue;
    const name=selectorName(t.site);
    if (t.kind!=="statement" && t.unique && name && names.get(name)===1 && /^[\w$]+(?:\.[\w$ ]+)?$/.test(name)
        && (t.selectorOnly || rand()<0.10)) {
      directive(i,"site","","site = "+JSON.stringify(name)+", ");
      continue;
    }
    if (t.selectorOnly) continue;
    source+=original.slice(prev,t.start);
    prev=t.start;
    const before=original.slice(original.lastIndexOf("\n",t.start-1)+1,t.start);
    const indent=before.match(/^[ \t]*/)[0];
    if (/\S/.test(before)) source+=nl+indent;
    directive(i,rand()<0.30 ? "continuation" : "single",indent);
    if (rand()<0.10) directive(i,"stacked",indent);
    if (rand()<0.12) source+="/** Oracle documentation. */"+nl+indent;
    if (t.decoratable && !/\.d\.[cm]?ts$/.test(file) && rand()<0.20) source+="@oracleDecorator"+nl+indent;
  }
  source+=original.slice(prev)+nl;
  for (const {line,entry} of explicit) {
    expected.push({...entry,offset:source.length});
    source+=line;
  }

  // Reparse rather than applying independent offsets to nested spans. Outer
  // hashes must include *all* bytes of mutations inside their own bodies.
  const {decoys,suffix}=appendDecoys(file,next,nl);
  const boundary=source.length;
  for (const d of decoys) d.offset+=boundary;
  source+=suffix;
  const check=enumerate(file,source);
  check.targets=check.targets.filter(t=>t.start<boundary);
  const changed=check.targets.length!==targets.length ||
    targets.some((t,i)=>t.kind!==check.targets[i].kind || t.site!==check.targets[i].site || check.targets[i].hi>boundary);
  if (check.errors.length || changed) {
    const i=targets.findIndex((t,i)=>t.kind!==check.targets[i]?.kind || t.site!==check.targets[i]?.site);
    const at=check.targets[i]?.start??check.errors[0]?.start??0;
    throw new Error("injection changed AST: "+file+" "+JSON.stringify({
      errors:check.errors.slice(0,2),before:targets[i],after:check.targets[i],snippet:source.slice(Math.max(0,at-75),at+125)
    }));
  }
  const loc=positions(source,[...expected.map(r=>r.offset),...decoys.map(r=>r.offset),
    ...check.targets.flatMap(t=>[t.start,t.lo,t.hi])]);
  const bytes=Buffer.from(source);
  const spans=check.targets.map(({kind,site,covered_region,start,lo,hi,objectContext,selectorOnly})=>({
    kind,site,covered_region,objectContext,selectorOnly,targetLine:loc.get(start).line,bytes:[loc.get(lo).bytes,loc.get(hi).bytes]
  }));
  for (const row of expected) {
    Object.assign(row,spans[row.index],{line:loc.get(row.offset).line});
    row.body_hash=sha(bytes.subarray(...row.bytes));
    delete row.index;
    delete row.offset;
  }
  for (const d of decoys) {
    d.line=loc.get(d.offset).line;
    delete d.offset;
  }
  return {source,expected,decoys,errors,targets:spans};
}

// A reversible one-byte edit. Select only continuations having an ordinary
// space/tab in the target. The foreign edit targets the unannotated peer.
export function edits(source,row) {
  const buf=Buffer.from(source), [lo,hi]=row.bytes;
  const idx=buf.subarray(lo,hi).findIndex(b=>b===32 || b===9);
  if (idx===-1 || row.form!=="continuation") return null;
  buf[lo+idx]=buf[lo+idx]===32 ? 9 : 32;
  const lines=source.split("\n"), i=row.line-1;
  const nl=lines[i].endsWith("\r") ? "\r\n" : "\n";
  const before=lines.slice(0,i).join("\n")+(i ? "\n" : "");
  const foreign=source.lastIndexOf(peer);
  if (foreign<0) throw Error("missing peer");
  const pair=lines.slice(i,i+2).join("\n");
  const wrapped=pair.replace(/  claim\r?\n\s*\/\/\s*for /," claim  for ")
    .replace(", verify",","+nl+"//       verify");
  if (pair===wrapped || !wrapped.includes(row.id)) throw Error("bad continuation");
  return {
    inside:{source:buf.toString(),body_hash:sha(buf.subarray(lo,hi))},
    foreign:{source:source.slice(0,foreign)+peer.replace("0","1")+source.slice(foreign+peer.length),body_hash:row.body_hash},
    blank:{source:before+nl+source.slice(before.length),body_hash:row.body_hash},
    rewrap:{source:before+wrapped+source.slice(before.length+pair.length),body_hash:row.body_hash}
  };
}
