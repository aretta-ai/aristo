import {test} from "node:test";
import assert from "node:assert/strict";
import {enumerate} from "./enumerate.mjs";
import {inject, sha, normalized, rng, edits} from "./inject.mjs";
import {compare, records} from "./compare.mjs";

function bodies(src, file="sample.ts") {
  const {targets, errors} = enumerate(file, src);
  assert.deepEqual(errors, []);
  return targets.map(t => [t.site,t.covered_region,src.slice(t.lo,t.hi)]);
}

test("export, declare, async generator, overload folding, nested statements", () => {
  assert.deepEqual(bodies(`export function f(a:string): string;
export function f(a:number): number;
export function f(a:any) { return a; }
export declare function g(): void;
export default async function* () { yield 1; }`), [
    ["fn f","function","{ return a; }"], ["fn f","statement","return a;"],
    ["fn g","function","export declare function g(): void;"],
    ["fn default","function","{ yield 1; }"], ["fn default","statement","yield 1;"]
  ]);
});

test("decorated abstract class, accessor, constructor, private field, methods and properties", () => {
  const body = "{ abstract read(): T; #x = 4; get x(){return this.#x;} constructor(){} @log f = () => 1; static g = function*(){}; }";
  assert.deepEqual(bodies("@sealed export abstract class C "+body), [
    ["class C","type",body], ["fn C.read","function","abstract read(): T"],
    ["field C.#x","field","#x = 4"], ["fn C.x","function","{return this.#x;}"],
    ["fn C.x","statement","return this.#x;"], ["fn C.constructor","function","{}"],
    ["fn C.f","function","1"], ["fn C.g","function","{}"]
  ]);
});

test("module, namespace, enum, interface and type alias exact spans", () => {
  const body = "{ export interface I<T> { a:T } type X = [1, 2]; const enum E { A=1, B } }";
  assert.deepEqual(bodies('declare module "x" '+body+' namespace A.B {}'), [
    ["mod x","module_inline_body",body], ["interface I","type","{ a:T }"],
    ["type X","type","[1, 2]"], ["enum E","type","{ A=1, B }"],
    ["field E.A","field","A=1"], ["field E.B","field","B"],
    ["mod A.B","module_inline_body","{}"]
  ]);
});

test("JSX, object literal methods, top-level fallback and nested statement spans", () => {
  const decl = "export const o = { f(){}, g: () => <div/> };";
  assert.deepEqual(bodies(decl+" let a = () => ({x:1}); const b = function(){if(x){h();}}; run();","x.jsx"), [
    ["const o","statement",decl], ["fn o.f","function","{}"], ["fn o.g","function","<div/>"],
    ["fn a","function","({x:1})"], ["fn b","function","{if(x){h();}}"],
    ["fn b","statement","if(x){h();}"], ["fn b","statement","h();"], ["stmt","statement","run();"]
  ]);
});

test("text normalization mirrors Rust, body bytes stay verbatim", () => {
  assert.equal(normalized(" \tπ \r\n  b\u00a0c "), "π b\u00a0c");
  assert.equal(sha("test"),"sha256:9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08");
  assert.notEqual(sha("a\r\n"),sha("a\n"));
});

const src = "\ufeff// 🐱\r\n"+Array.from({length:80}, (_,i)=>
  "export class A"+i+" { f() { return 'λ'; } }\r\n").join("");
function sample(seed=73) {
  let i=0;
  return inject("x.tsx",src,rng(seed),()=>++i);
}
test("deterministic injection, nested bodies, decoys, CRLF, UTF-8 offsets and directive lines", () => {
  const a = sample(), lines=a.source.split("\n");
  assert.deepEqual(a,sample());
  assert.notEqual(a.source,sample(74).source);
  assert.deepEqual(a.errors,[]);
  assert.ok(a.decoys.length >= 4);
  assert.equal(a.expected.length+a.decoys.length, a.source.match(/@aristo intent/g).length);
  assert.match(a.source,/\/\*\* Oracle/);
  assert.match(a.source,/@oracleDecorator/);
  for (const form of ["single","continuation","stacked","site"]) assert.ok(a.expected.some(r=>r.form===form));
  for (const row of a.expected) {
    assert.ok(lines[row.line-1].includes("@aristo intent("));
    assert.ok(lines.slice(row.line-1,row.line+2).join("").includes('"'+row.id+'"'));
    const body = Buffer.from(a.source).subarray(...row.bytes);
    assert.equal(sha(body),row.body_hash);
    if(row.kind==="statement") assert.equal(body.toString(),"return 'λ';");
  }
});

test("drift edits isolate one byte, foreign body, blank line and rewrapping", () => {
  const a=sample(), r=a.expected.find(x=>x.form==="continuation" && x.kind==="method");
  const variants=edits(a.source,r);
  assert.deepEqual(Object.keys(variants),["inside","foreign","blank","rewrap"]);
  const b=Buffer.from(a.source), v=Buffer.from(variants.inside.source);
  assert.equal(b.length,v.length);
  assert.equal(b.filter((x,i)=>x!==v[i]).length,1);
  assert.notEqual(variants.inside.body_hash,r.body_hash);
  for (const key of ["foreign","blank","rewrap"]) {
    assert.notEqual(variants[key].source,a.source);
    assert.equal(variants[key].body_hash,r.body_hash);
  }
});

test("list and index must agree; absence, extra ids, wrong hashes and locations fail", () => {
  const r=sample().expected[0], {id,file,site,line}=r;
  const entry={...r,site:site+" (line "+line+")"};
  const list=[{id,file,site:entry.site}];
  const actual=records(list,{[id]:entry,__meta__:{}});
  assert.deepEqual(compare([r],actual,[]),[]);
  assert.equal(compare([r],new Map(),[])[0].reason,"missing");
  assert.equal(compare([],actual,[{id,file}])[0].reason,"false-positive");
  for(const [field,reason] of [["site","wrong-site"],["line","wrong-line"],["covered_region","wrong-region"],["text_hash","wrong-text"],["body_hash","wrong-body"]]) {
    assert.equal(compare([r],new Map([[id,{...r,[field]:"wrong"}]]),[])[0].reason,reason);
  }
  assert.equal(compare([r],records([],{[id]:entry}),[])[0].reason,"list-index");
  assert.equal(compare([r],records([...list,...list],{[id]:entry}),[])[0].reason,"list-index");
});

test("decoys never modify an ASI-terminated final body", () => {
  for(const src of ["export const n = 1","declare function f(): void","run()"]) {
    let i=0;
    const a=inject("x.ts",src,rng(1),()=>++i);
    const {targets,errors}=enumerate("x.ts",a.source);
    assert.deepEqual(errors,[]);
    assert.equal(a.source.slice(targets[0].lo, targets[0].hi),src);
    assert.equal(a.expected[0].body_hash,sha(src));
  }
});

test("ambiguous selector never targets a shadowed binding", () => {
  let i=0;
  const a=inject("x.ts","function outer() { const inner = 2; } const inner = ()=>0;",()=>0,()=>++i);
  assert.ok(!a.source.includes('site = "inner"'));
});

test("anonymous callback blocks, local classes, local object methods and named expressions",()=>{
  const src="it('x', () => { const O = {run() { foo(); }}; const C = class {n=3;}; }); map(function twice(){return 2;});";
  const rows=bodies(src);
  assert.ok(rows.some(([site,,body])=>site==="fn anonymous" && body.startsWith("const O =")));
  assert.ok(rows.some(([site,,body])=>site==="fn O.run" && body==="foo();"));
  assert.ok(rows.some(([site,,body])=>site==="field C.n" && body==="n=3"));
  assert.ok(rows.some(([site,,body])=>site==="fn twice" && body==="return 2;"));
});

test("do not mutate computed names when injecting inside callbacks", () => {
  let i=0;
  const src="class X { [(() => { return 'x'; })()]() { hello(); } }";
  const a=inject('computed.ts',src,rng(2),()=>++i);
  assert.ok(a.expected.some(e=>e.site==="fn X.[(() => { return 'x'; })()]"));
  assert.ok(a.targets.some(t=>t.site==="fn anonymous"));
});

test("bound object accessor and function-valued property statements keep qualified context", () => {
  const src="const storage = { get length() { return store.size; }, load: function() { return 0; } };";
  const result=enumerate("x.ts",src).targets;
  assert.ok(result.some(t=>t.objectContext==="fn storage.length" && src.slice(t.lo,t.hi)==="return store.size;"));
  assert.ok(result.some(t=>t.objectContext==="fn storage.load" && src.slice(t.lo,t.hi)==="return 0;"));
});

test("a decoy-only replay mutes only known directive lines, preserving bytes and negative cases", async()=>{
  const {decoyReplay}=await import("./inject.mjs");
  const a=sample();
  const replay=decoyReplay(a.source,a.expected);
  assert.equal(Buffer.byteLength(replay),Buffer.byteLength(a.source));
  assert.equal(replay.match(/@aristo intent/g).length,a.decoys.length);
  for (const d of a.decoys) assert.ok(replay.split("\n")[d.line-1].includes(d.id));
});

test("only const methods and arrow properties introduce object sites under v1", () => {
  const src="const a={get x(){return 1;}, f: function(){return 2;}, m(){return 3;}, g:()=>{return 4;}}; let b={n(){return 5;}};";
  const rows=enumerate("x.ts",src).targets.filter(t=>t.kind==="statement");
  assert.deepEqual(rows.map(t=>t.site),["fn anonymous","fn anonymous","fn a.m","fn a.g","fn anonymous"]);
  assert.deepEqual(rows.map(t=>t.objectContext),["fn a.x","fn a.f",undefined,undefined,"fn b.n"]);
});

test("secondary bindings are enumerable and addressable only by selector", () => {
  const src="export const a = 1, second = () => 2, third = 3;";
  assert.deepEqual(bodies(src),[
    ["const a","statement",src],["fn second","function","2"],["const third","statement",src]
  ]);
  let i=0;
  const a=inject("vars.ts",src,rng(2),()=>++i);
  assert.equal(a.expected.find(r=>r.site==="fn second").form,"site");
  assert.match(a.source,/site = "third"/);
  assert.ok(a.source.includes(src));
});

test("TS1249: synthetic decorators never decorate an overload signature", () => {
  const src="class C { f(x: string): string; f(x: any) { return x; } }";
  let i=0; const a=inject("x.ts",src,()=>0.11,()=>++i);
  assert.doesNotMatch(a.source,/@oracleDecorator\s+f\(x: string/);
  assert.ok(a.expected.some(t=>t.site==="fn C.f" && t.covered_region==="function"));
});

test("explicit selectors never truncate quoted object keys at spaces", () => {
  let i=0;
  const a=inject("names.ts",'const positions = { "nested allOf": () => 1 };',()=>0,()=>++i);
  const r=a.expected.find(t=>t.site==="fn positions.nested allOf");
  assert.ok(r);
  if (r.form==="site") assert.match(a.source,/site = "positions.nested allOf"/);
});
