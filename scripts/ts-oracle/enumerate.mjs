// Front end independent of Aristo. Offsets here are TypeScript UTF-16 positions;
// the injection stage converts final spans to UTF-8 byte offsets.
// The TypeScript compiler, independent of tree-sitter. Install the pinned
// version next to this file (see README.md) or point ARISTO_ORACLE_TYPESCRIPT
// at another typescript.js.
const ts = (await import(process.env.ARISTO_ORACLE_TYPESCRIPT ?? "typescript")).default;
export const version = ts.version;
export const selectorName = site => site.includes(" ") ? site.slice(site.indexOf(" ")+1) : undefined;
const sk = ts.SyntaxKind;
const callable = n => n && (ts.isArrowFunction(n) || ts.isFunctionExpression(n));
const method = n => ts.isMethodDeclaration(n) || ts.isConstructorDeclaration(n);
const memberFn = n => method(n) || ts.isGetAccessor(n) || ts.isSetAccessor(n);
const sig = n => ts.isFunctionDeclaration(n) || method(n);
function bare(n, sf) {
  if (ts.isConstructorDeclaration(n)) return "constructor";
  if (!n.name) return "default";
  return ts.isStringLiteral(n.name) ? n.name.text : n.name.getText(sf);
}

// Collapse a contiguous signature run only when it actually has an implementation.
function* groups(nodes, sf) {
  for (let i=0;i<nodes.length;) {
    const first = nodes[i++];
    if (sig(first) && !first.body) {
      let j = i;
      while (j<nodes.length && nodes[j].kind===first.kind && bare(nodes[j],sf)===bare(first,sf)) {
        if (nodes[j++].body) {
          i=j;
          break;
        }
      }
    }
    yield [first,nodes[i-1]];
  }
}

export function enumerate(file, source) {
  const dialect = /\.tsx$/.test(file) ? ts.ScriptKind.TSX :
    /\.[cm]?jsx?$/.test(file) ? ts.ScriptKind.JSX : ts.ScriptKind.TS;
  const sf = ts.createSourceFile(file,source,ts.ScriptTarget.Latest,true,dialect);
  const errors = sf.parseDiagnostics.map(d => ({
    start:d.start, code:d.code, message:ts.flattenDiagnosticMessageText(d.messageText," ")
  }));
  const targets=[], bindings=new Map(), blocks=new Set();
  const span = n => [n.getStart(sf),n.end];
  function braces(n) {
    const open=n.getChildren(sf).find(c=>c.kind===sk.OpenBraceToken);
    return [open?.getStart(sf) ?? n.end,n.end];
  }
  function memberSpan(n) {
    // TS includes the separator; the contract's class-member node does not.
    const last = n.getLastToken(sf);
    if (last?.kind===sk.SemicolonToken || last?.kind===sk.CommaToken) {
      const children = n.getChildren(sf);
      return [n.getStart(sf),children.at(-2)?.end ?? last.pos];
    }
    return span(n);
  }
  function add(n,kind,site,covered_region,[lo,hi],extra={}) {
    const insideKey=!!ts.findAncestor(n,ts.isComputedPropertyName);
    targets.push({start:n.getStart(sf),kind,site,covered_region,lo,hi,insideKey,...extra});
  }
  function statements(block,site,objectContext) {
    if (blocks.has(block)) return;
    blocks.add(block);
    function walk(n) {
      if (ts.isBlock(n) || ts.isCaseClause(n) || ts.isDefaultClause(n)) {
        for (const stmt of n.statements) {
          add(stmt,"statement",site,"statement",span(stmt),{owner:block.pos,objectContext});
          walk(stmt);
        }
      } else if (!ts.isFunctionLike(n) && !ts.isClassLike(n)) ts.forEachChild(n,walk);
    }
    walk(block);
  }
  function fn(first,kind,name,body,fallback,extra) {
    const site="fn "+name;
    add(first,kind,site,"function",body ? span(body) : fallback,extra);
    if (body && ts.isBlock(body)) statements(body,site);
  }
  function members(c,name) {
    for (const [first,m] of groups(c.members,sf)) {
      const label=name+"."+bare(m,sf);
      if (memberFn(m)) {
        const kind = !m.body ? "method-signature" : ts.isConstructorDeclaration(m) ? "constructor" :
          ts.isGetAccessor(m) ? "getter" : ts.isSetAccessor(m) ? "setter" : "method";
        fn(first,kind,label,m.body,m.body ? null : memberSpan(m),{decoratable:first===m && !!m.body && kind==="method"});
      } else if (ts.isPropertyDeclaration(m)) {
        if (callable(m.initializer)) {
          fn(first,ts.isArrowFunction(m.initializer)?"class-property-arrow":"class-property-function",
             label,m.initializer.body);
        } else add(first,"class-field","field "+label,"field",memberSpan(m));
      }
    }
  }
  function variable(n,d,selectorOnly) {
    const name=bare(d,sf), init=d.initializer;
    const anchor=selectorOnly?d:n;
    if (callable(init)) {
      fn(anchor,ts.isArrowFunction(init)?"arrow":"function-expression",name,init.body,null,{selectorOnly});
      return;
    }
    add(anchor,"variable","const "+name,"statement",span(n),{selectorOnly});
  }
  function boundMembers(d) {
    const name=bare(d,sf), init=d.initializer;
    if (init && ts.isObjectLiteralExpression(init) && d.parent.flags & ts.NodeFlags.Const) {
      for (const p of init.properties) {
        const label=name+"."+bare(p,sf);
        if (ts.isMethodDeclaration(p) && p.body) fn(p,"object-method",label,p.body);
        else if (ts.isPropertyAssignment(p) && p.initializer && ts.isArrowFunction(p.initializer))
          fn(p,"object-arrow",label,p.initializer.body);
      }
    }
  }
  function items(nodes) {
    for (const [first,n] of groups(nodes,sf)) {
      const name=bare(n,sf);
      if (ts.isFunctionDeclaration(n)) fn(first,n.body?"function":"signature",name,n.body,span(n));
      else if (ts.isClassDeclaration(n)) {
        add(n,"class","class "+name,"type",braces(n),{decoratable:true});

      } else if (ts.isInterfaceDeclaration(n)) add(n,"interface","interface "+name,"type",braces(n));
      else if (ts.isTypeAliasDeclaration(n)) add(n,"type-alias","type "+name,"type",span(n.type));
      else if (ts.isEnumDeclaration(n)) {
        add(n,"enum","enum "+name,"type",braces(n));
        for (const m of n.members) add(m,"enum-member","field "+name+"."+bare(m,sf),"field",span(m));
      } else if (ts.isModuleDeclaration(n) && n.body) {
        let nested=n, label=name;
        while (nested.body && ts.isModuleDeclaration(nested.body)) {
          nested=nested.body;
          label+="."+bare(nested,sf);
        }
        if (nested.body && ts.isModuleBlock(nested.body)) {
          // 'declare global' is an augmentation, not a namespace/module declaration.
          if (n.flags & ts.NodeFlags.GlobalAugmentation) add(n,"top-statement","stmt","statement",span(n));
          else add(n,"module","mod "+label,"module_inline_body",span(nested.body));
          items(nested.body.statements);
        } else add(n,"top-statement","stmt","statement",span(n));
      } else if (ts.isVariableStatement(n)) {
        for (const [i,d] of n.declarationList.declarations.entries()) {
          if (ts.isIdentifier(d.name)) variable(n,d,i>0);
          else if (!i) add(n,"top-statement","stmt","statement",span(n));
        }
      } else add(n,"top-statement","stmt","statement",span(n));
    }
  }
  items(sf.statements);

  // Discover all implementation blocks, including callbacks within expressions
  // and class/object members inside functions. Do not enter template literals.
  function visit(n) {
    if (ts.isTemplateExpression(n)) return;
    if (ts.isVariableDeclaration(n) || ts.isFunctionDeclaration(n) || ts.isClassDeclaration(n)
        || ts.isModuleDeclaration(n) || ts.isTypeAliasDeclaration(n) || ts.isEnumDeclaration(n)
        || ts.isInterfaceDeclaration(n)) {
      const name=bare(n,sf);
      bindings.set(name,(bindings.get(name)??0)+1);
    }
    if (ts.isVariableDeclaration(n) && ts.isIdentifier(n.name)) boundMembers(n);
    if (ts.isClassDeclaration(n)) members(n,bare(n,sf));
    if (ts.isClassExpression(n)) {
      const owner=ts.isVariableDeclaration(n.parent) ? n.parent : n;
      if (owner.name && ts.isIdentifier(owner.name)) members(n,bare(owner,sf));
    }
    if (ts.isFunctionLike(n) && n.body && ts.isBlock(n.body) && !blocks.has(n.body)) {
      let name=n.name && !memberFn(n) ? bare(n,sf) : "anonymous";
      const prop=ts.isPropertyAssignment(n.parent) ? n.parent : n;
      let objectContext;
      if (ts.isVariableDeclaration(n.parent) && ts.isIdentifier(n.parent.name)) name=bare(n.parent,sf);
      else if (ts.isExportAssignment(n.parent)) name="default";
      else if (ts.isObjectLiteralExpression(prop.parent) && ts.isVariableDeclaration(prop.parent.parent)
          && ts.isIdentifier(prop.parent.parent.name)) {
        // The v1 stretch assigns sites only to const-bound methods and arrows.
        // Those were handled by boundMembers. Retain other property names as
        // context for review, not as invented sites for accessors/var bindings.
        objectContext="fn "+bare(prop.parent.parent,sf)+"."+bare(prop,sf);
      }
      statements(n.body,"fn "+name,objectContext);
    }
    ts.forEachChild(n,visit);
  }
  visit(sf);
  targets.sort((a,b)=>a.start-b.start);
  for (const t of targets) {
    const owner=selectorName(t.site)?.split(".")[0];
    t.unique=owner!==undefined && owner!=="default" && bindings.get(owner)===1;
  }
  return {targets,errors};
}
