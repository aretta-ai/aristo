// Source of truth for actual values is the index, but don't hide CLI errors:
// require an independent, one-to-one list record with the same location.
export function records(list,index) {
  const byId=new Map(), duplicates=new Set();
  for (const l of list) {
    if (byId.has(l.id)) duplicates.add(l.id);
    byId.set(l.id,l);
  }
  const result=new Map();
  for (const id of new Set([...Object.keys(index),...byId.keys()])) {
    if (id==="__meta__") continue;
    const e=index[id], l=byId.get(id);
    const {site,file,covered_region,text_hash,body_hash}=e??l;
    const match=site?.match(/^([\s\S]*) \(line (\d+)\)$/);
    const item={id,file,site:match?.[1]??site,line:match?Number(match[2]):null,
      covered_region,text_hash,body_hash};
    if (!e || !l || e.site!==l.site || e.file!==l.file || duplicates.has(id))
      item.inconsistent={list:l??null,index:e?.site??null,duplicate:duplicates.has(id)};
    result.set(id,item);
  }
  return result;
}
export const fields={file:"wrong-file",site:"wrong-site",covered_region:"wrong-region",
  line:"wrong-line",text_hash:"wrong-text",body_hash:"wrong-body"};
export function compare(expected,actual,decoys) {
  const failures=[], seen=new Set(), d=new Map(decoys.map(x=>[x.id,x]));
  for (const e of expected) {
    seen.add(e.id);
    const a=actual.get(e.id);
    const reason=!a?"missing":a.inconsistent?"list-index":
      Object.entries(fields).find(([key])=>e[key]!==a[key])?.[1];
    if (reason) failures.push({reason,expected:e,actual:a??null});
  }
  for (const [id,a] of actual) if (!seen.has(id)) {
    const decoy=d.get(id);
    failures.push({reason:decoy?"false-positive":"unexpected",expected:null,actual:a,decoy});
  }
  return failures;
}
