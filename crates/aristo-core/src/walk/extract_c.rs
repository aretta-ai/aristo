//! Parse a C source string and extract every Aristo comment-directive annotation.
//!
//! C has no attribute syntax, so annotations ride in **comment directives**
//! placed on the line immediately above the function they describe:
//!
//! ```c
//! // @aristo intent("recover replays every intact record, newest wins", verify = "test", id = "recover_newest_wins")
//! int db_open(const char *dir) { /* ... */ }
//! ```
//!
//! The directive keyword (`intent` / `assume`) picks the kind. The parenthesized
//! argument list uses the **exact same grammar** as the Rust `#[aristo::intent(...)]`
//! macro — positional text string, then `verify = ...`, `parent = ...`, `id = ...` —
//! parsed by the shared `AnnotationArgs` grammar so the two languages can never
//! drift apart. "Same shape, different skin."
//!
//! Scope (narrow by design, expanding per slice):
//!
//! - **Function, type, and statement directives.** A directive attaches to the
//!   function or the `struct` / `union` / `enum` definition (tagged or
//!   `typedef`) on the next line; or, inside a function body, to the statement
//!   on the next line (`CoveredRegion::Statement` — the C analog of Rust's
//!   `intent_stmt!`), at any nesting depth.
//! - **Attachment is by adjacency, or by explicit target.** A directive with no
//!   `site` attaches to the item on the line directly below it (a blank-line gap
//!   detaches it). A directive whose first argument is `site = "name"` instead
//!   attaches to the function or type named `name` anywhere in the file — the
//!   escape hatch for targets adjacency can't reach. Macros are not expanded.
//! - Use consecutive `//` lines or a single `/* @aristo ... */` block.
//!   Code generation still uses only line comments.
//! - **The covered region is the item's brace-delimited body** (`{ ... }`) — a
//!   function's block, or a type's field / enumerator list — hashed verbatim,
//!   like a Rust `fn` block or struct body, so a code edit flips `body_hash`
//!   while a prose-only edit to the directive does not. A prototype
//!   covers its signature instead, including the semicolon.

use std::collections::HashMap;
use tree_sitter::{Node, Parser};

use crate::index::CoveredRegion;
use crate::walk::directive::{self, strip_keyword, Style};
use crate::walk::extract::{make_annotation, AnnotationForm, ExtractError, ExtractedAnnotation};

#[aristo::intent(
    "C annotations return in source order — top of file first — mirroring the \
     Rust extractor's contract. The parse tree is walked top-to-bottom and \
     results are pushed in encounter order; collecting through any unordered \
     structure, or sorting, would break the stable index ordering the \
     downstream fixtures index into positionally.",
    verify = "test",
    id = "extract_c_returns_annotations_in_source_order"
)]
pub fn extract_from_c_source(source: &str) -> Result<Vec<ExtractedAnnotation>, ExtractError> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_c::LANGUAGE.into())
        .map_err(|e| ExtractError::CParse(format!("tree-sitter-c language load failed: {e}")))?;
    let tree = parser
        .parse(source, None)
        .ok_or_else(|| ExtractError::CParse("tree-sitter returned no parse tree".to_string()))?;
    let root = tree.root_node();
    let uncertain = uncertain_owners(root, source);
    let src_bytes = source.as_bytes();

    // Pass 1: index every top-level item — by bare name (for `site = "..."`,
    // which may target an item defined anywhere in the file) and by start row
    // (for adjacency).
    let mut items: Vec<CItem> = Vec::new();
    let mut by_name: HashMap<String, usize> = HashMap::new();
    let mut item_at_row: HashMap<usize, usize> = HashMap::new();
    let mut previous_row = None;
    let mut cursor = root.walk();
    for child in root.children(&mut cursor) {
        if child.kind() == "comment" {
            continue;
        }
        // Only the first syntax node on a line can be adjacent. Reserve
        // its place before filtering so an unsupported item blocks a
        // later one without hiding the later item's explicit selector.
        let row = child.start_position().row;
        let first_on_line = previous_row.replace(row) != Some(row);
        if let Some(item) = c_item(&child, source) {
            if uncertain.contains(&child.id()) {
                continue;
            }
            let idx = items.len();
            // First definition wins on a duplicate name (C forbids two anyway;
            // this just keeps `site` resolution deterministic).
            by_name.entry(item.name.clone()).or_insert(idx);
            if first_on_line {
                item_at_row.insert(row, idx);
            }
            items.push(item);
        }
        // A tagged definition can be nested in an object declaration
        // or typedef. It competes by tag, not by the object's spelling.
        if matches!(child.kind(), "declaration" | "type_definition") {
            if let Some(tag) = child
                .child_by_field_name("type")
                .and_then(|n| c_tagged_type_item(&n, source))
            {
                by_name.entry(tag.name.clone()).or_insert(items.len());
                items.push(tag);
            }
        }
    }

    unique_sites(&items, &mut by_name, source);
    if let Some(line) = macro_directive(root, source, &mut parser) {
        return Err(ExtractError::CParse(format!(
            "line {line}: @aristo directive inside a macro definition"
        )));
    }
    let claims = directive::directives(root, source, Style::C)
        .collect::<Result<Vec<_>, _>>()
        .map_err(ExtractError::CParse)?;

    // Pass 2: gather each contiguous run of directive comments and resolve it.
    // Comments are tree-sitter "extra" nodes interleaved among the top-level
    // declarations. A directive with `site = "..."` attaches to the named item;
    // otherwise it attaches to the item on the line directly below its run.
    // Runs resolve in source order, so annotations come out in source order.
    let mut found = Vec::new();
    let mut run: Vec<&Claim> = Vec::new();
    // Row of the last `// @aristo` directive of ANY kind — adjacency to the
    // item below the block is measured from here, so a foreign directive
    // (e.g. inspect) between an intent and its item does not detach it.
    let mut last_directive_row: Option<usize> = None;
    let mut cursor = root.walk();
    for child in root.children(&mut cursor) {
        if child.kind() == "comment" {
            // A comment not directly below the previous directive breaks the block.
            if let Some(last) = last_directive_row {
                if child.start_position().row <= last {
                    continue;
                }
                if child.start_position().row != last + 1 {
                    resolve_run(&run, &items, &by_name, &item_at_row, source, &mut found);
                    run.clear();
                    last_directive_row = None;
                }
            }
            let text = child.utf8_text(src_bytes).unwrap_or("");
            if let Some(dir) = claim_at(&claims, child) {
                last_directive_row = Some(dir.last.end_position().row);
                run.push(dir);
            } else if !run.is_empty() || is_aristo_directive(text) {
                // Ordinary documentation may intervene, like other directives.
                last_directive_row = Some(child.end_position().row);
            }
        } else {
            // Any non-comment node ends the run; its adjacent item (if any) was
            // recorded in pass 1, so `resolve_run` finds it by row.
            resolve_run(&run, &items, &by_name, &item_at_row, source, &mut found);
            run.clear();
            last_directive_row = None;
            // Statement-form directives live inside function bodies; descend.
            if child.kind() == "function_definition" && !uncertain.contains(&child.id()) {
                if let Some(name) = c_function_name(&child, source) {
                    let site = format!("fn {name}");
                    if let Some(body) = child.child_by_field_name("body") {
                        walk_stmt_directives(
                            &body, &site, &items, &by_name, source, &claims, &mut found,
                        );
                    }
                }
            }
        }
    }
    resolve_run(&run, &items, &by_name, &item_at_row, source, &mut found);

    // A directive outside a declaration or statement list cannot vanish.
    let mut rows = found.iter();
    for d in claims {
        if rows.next().map(|row| row.line) != Some(d.line) {
            return Err(ExtractError::CParse(format!(
                "line {}: unknown, ambiguous or unsupported @aristo target",
                d.line
            )));
        }
    }
    if let Some(line) = directive::hidden(root, source, &found, Style::C) {
        return Err(ExtractError::CParse(format!(
            "line {line}: @aristo directive hidden by a syntax error"
        )));
    }
    Ok(found)
}

// A macro's replacement list is one opaque preproc_arg token. Parse just
// that token to distinguish an actual comment from a marker inside a string.
pub(super) fn macro_directive(root: Node, source: &str, parser: &mut Parser) -> Option<usize> {
    for arg in directive::nodes(root).filter(|n| n.kind() == "preproc_arg") {
        let value = &source[arg.byte_range()];
        if !value.contains(directive::DIRECTIVE_MARKER) {
            continue;
        }
        let tree = parser.parse(value, None)?;
        for comment in directive::nodes(tree.root_node()).filter(|n| n.kind() == "comment") {
            if !matches!(directive::parse(comment, value, Style::C), Ok(None)) {
                return Some(arg.start_position().row + comment.start_position().row + 1);
            }
        }
    }
    None
}

type Claim<'t> = directive::Directive<Node<'t>>;

// The shared lexer consumes continuation comments. Only the opening
// node owns a directive, and the final node governs adjacency.
fn claim_at<'a, 't>(claims: &'a [Claim<'t>], node: Node<'t>) -> Option<&'a Claim<'t>> {
    let idx = claims
        .binary_search_by_key(&node.start_byte(), |d| d.first.start_byte())
        .ok()?;
    claims.get(idx)
}

/// A bare selector cannot distinguish a type tag from a function of
/// the same name. Only a single implementation can displace a prototype.
fn unique_sites(items: &[CItem], by_name: &mut HashMap<String, usize>, source: &str) {
    if by_name.len() == items.len() {
        return;
    }
    let mut repeated = std::collections::HashSet::new();
    for (idx, item) in items.iter().enumerate() {
        let Some(first) = by_name.get_mut(&item.name) else {
            continue;
        };
        let previous = &items[*first];
        if previous.body == item.body {
            continue;
        }
        let declared = |item: &CItem| item.body.kind() == "declaration";
        if item.region == CoveredRegion::Function && previous.region == item.region {
            let signature = |entry: &CItem| {
                let owner = if declared(entry) {
                    entry.body
                } else {
                    entry.body.parent()?
                };
                let ty = owner.child_by_field_name("type")?;
                let mut key = String::new();
                let declarator = owner.child_by_field_name("declarator")?;
                for part in owner.named_children(&mut owner.walk()) {
                    if part == ty || part.kind() == "type_qualifier" || part == declarator {
                        key.push_str(&declarator_key(part, source, part.start_byte()));
                    }
                }
                Some(key)
            };
            if matches!((signature(previous), signature(item)), (Some(a), Some(b)) if a == b) {
                match (declared(previous), declared(item)) {
                    (true, true) => {
                        repeated.insert(&item.name);
                        continue;
                    }
                    (true, false) => {
                        *first = idx;
                        continue;
                    }
                    (false, true) => continue,
                    (false, false) => {}
                }
            }
        }
        by_name.remove(&item.name);
    }
    for name in repeated {
        if by_name
            .get(name)
            .is_some_and(|&idx| items[idx].body.kind() == "declaration")
        {
            by_name.remove(name);
        }
    }
}

/// Match the type tokens, ignoring comments and parameter names. C
/// includes return declarators; C++ overloads start at the parameter list.
pub(super) fn declarator_key(decl: Node, source: &str, start: usize) -> String {
    let mut key = String::new();
    for token in crate::walk::directive::nodes(decl) {
        if token.start_byte() < start || token.child_count() != 0 || token.kind() == "comment" {
            continue;
        }
        if token.kind() == "identifier" && is_parameter_name(token) {
            continue;
        }
        key.push(' ');
        key.push_str(&source[token.byte_range()]);
    }
    key
}

fn is_parameter_name(mut n: Node) -> bool {
    while let Some(parent) = n.parent() {
        match parent.kind() {
            "parameter_declaration" | "optional_parameter_declaration" => {
                return parent.child_by_field_name("declarator") == Some(n);
            }
            "reference_declarator" => n = parent,
            "pointer_declarator" | "array_declarator"
                if parent.child_by_field_name("declarator") == Some(n) =>
            {
                n = parent
            }
            _ => break,
        }
    }
    false
}

/// Resolve one contiguous run of directives to their target items and push the
/// resulting annotations (in run order = source order). A directive with
/// `site` resolves by name; otherwise by adjacency to the item directly below
/// the run. A directive with no resolvable target (unknown `site`, or no item
/// below) is diagnosed by the final pass.
fn resolve_run(
    run: &[&Claim],
    items: &[CItem],
    by_name: &HashMap<String, usize>,
    item_at_row: &HashMap<usize, usize>,
    source: &str,
    found: &mut Vec<ExtractedAnnotation>,
) {
    if run.is_empty() {
        return;
    }
    for pending in run {
        let target = match &pending.site {
            Some(name) => by_name.get(name).copied(),
            None => pending.adjacent().ok().and_then(|target| {
                let idx = *item_at_row.get(&target.start_position().row)?;
                // A row match can be an unrelated item after an unsupported
                // declaration. Require containment in the actual syntax node.
                let body = items[idx].body;
                (target.start_byte() <= body.start_byte() && body.end_byte() <= target.end_byte())
                    .then_some(idx)
            }),
        };
        if let Some(idx) = target {
            if let Some(ann) = build_c_annotation(pending, &items[idx], pending.line, source) {
                found.push(ann);
            }
        }
    }
}

/// Preprocessor branches and unexpanded type macros can produce recovery
/// nodes inside a complete C definition. They do not change the body range.
/// A missing delimiter or a wholly unparsed expression is different.
pub(super) fn complete_body(body: Node) -> bool {
    if !body.has_error() {
        return true;
    }
    let Some(end) = body
        .child_count()
        .checked_sub(1)
        .and_then(|i| body.child(i))
    else {
        return false;
    };
    if end.kind() != "}" || end.is_missing() {
        return false;
    }
    !directive::nodes(body).any(|n| {
        n.is_error()
            && n.parent().is_some_and(|p| {
                matches!(p.kind(), "return_statement" | "expression_statement")
                    && p.named_child_count() == 1
            })
    })
}

/// Build one [`ExtractedAnnotation`] from a directive attached to a C item.
/// Reuses the (already-parsed) shared argument grammar and annotation builder
/// verbatim, so hashing and field semantics are identical across languages.
fn build_c_annotation(
    dir: &Claim,
    item: &CItem,
    line: usize,
    source: &str,
) -> Option<ExtractedAnnotation> {
    if item.body.kind() == "compound_statement" && !complete_body(item.body) {
        return None;
    }
    // A prototype covers its signature. Other items cover their brace-delimited region (a function's `{ ... }` block,
    // or a type's `{ ... }` field / enumerator list), excluding the signature
    // and the directive — so a prose-only edit to the directive leaves
    // body_hash unchanged, and only a code edit to the body flips it.
    let body_text = source
        .get(item.body.start_byte()..item.body.end_byte())?
        .to_string();
    Some(make_annotation(
        dir.kind,
        AnnotationForm::Attribute,
        dir.args.clone(),
        &item.site,
        line,
        item.region,
        body_text,
    ))
}

/// Read each claim in this body once. A named selector still resolves
/// at file scope; an adjacent expression fragment is not a statement.
fn walk_stmt_directives(
    body: &Node,
    enclosing_site: &str,
    items: &[CItem],
    by_name: &HashMap<String, usize>,
    source: &str,
    claims: &[Claim],
    found: &mut Vec<ExtractedAnnotation>,
) {
    let first = claims.partition_point(|d| d.first.start_byte() < body.start_byte());
    for d in claims[first..]
        .iter()
        .take_while(|d| d.first.start_byte() < body.end_byte())
    {
        if std::iter::successors(d.first.parent(), Node::parent)
            .find(|n| n.kind() == "function_definition")
            != body.parent()
        {
            continue;
        }
        let annotation = if let Some(name) = &d.site {
            by_name
                .get(name)
                .and_then(|&idx| build_c_annotation(d, &items[idx], d.line, source))
        } else {
            d.adjacent()
                .ok()
                .filter(|n| n.end_byte() <= body.end_byte())
                .filter(|n| is_statement(*n))
                .and_then(|n| build_c_stmt_annotation(d, &n, enclosing_site, d.line, source))
        };
        if let Some(ann) = annotation {
            found.push(ann);
        }
    }
}

fn is_statement(node: Node) -> bool {
    !node.has_error()
        && (node.kind().ends_with("_statement")
            || matches!(
                node.kind(),
                "declaration"
                    | "type_definition"
                    | "struct_specifier"
                    | "union_specifier"
                    | "enum_specifier"
                    | "preproc_if"
                    | "preproc_ifdef"
            ))
}

/// Build a statement-form annotation: covered region is the whole statement's
/// bytes, the form is `Statement`, and the site is the enclosing function.
fn build_c_stmt_annotation(
    dir: &Claim,
    stmt: &Node,
    enclosing_site: &str,
    line: usize,
    source: &str,
) -> Option<ExtractedAnnotation> {
    let body_text = source.get(stmt.start_byte()..stmt.end_byte())?.to_string();
    Some(make_annotation(
        dir.kind,
        AnnotationForm::Statement,
        dir.args.clone(),
        enclosing_site,
        line,
        CoveredRegion::Statement,
        body_text,
    ))
}

// ─── inspect directives (I-2): field-accessor codegen input ──────────────

/// A parsed `// @aristo inspect(...)` directive: the codegen input for one
/// read-only field accessor. Unlike `intent`/`assume` (which feed the index),
/// `inspect` feeds `aristo instrument gen-c`, so it is extracted separately
/// and carries no proof fields — only what codegen needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CInspectDirective {
    /// The enclosing type's name — the `<Type>` in `aristo_inspect_<Type>_<field>`.
    pub type_name: String,
    /// The struct member to snapshot (required).
    pub field: String,
    /// The accessor's C return type, verbatim (required). Clone mode needs a
    /// public/standard type; projection mode uses the projector's return type.
    pub ret: String,
    /// Projection mode: the name of an author-written pure function
    /// `ret with(const <FieldType> *)`. `None` = clone mode (`return self->field`).
    pub with: Option<String>,
    /// Optional override for the `<field>` suffix of the accessor name.
    pub name: Option<String>,
    /// 1-indexed line of the directive.
    pub line: usize,
}

impl CInspectDirective {
    /// The generated accessor's name: `aristo_inspect_<Type>_<suffix>`, where
    /// `suffix` is `name` if given, else `field`.
    pub fn accessor_name(&self) -> String {
        let suffix = self.name.as_deref().unwrap_or(&self.field);
        format!("aristo_inspect_{}_{}", self.type_name, suffix)
    }
}

/// Parsed key=value args of an inspect directive, before type-attachment.
struct InspectArgs {
    field: String,
    ret: String,
    with: Option<String>,
    name: Option<String>,
}

impl syn::parse::Parse for InspectArgs {
    fn parse(input: syn::parse::ParseStream) -> syn::Result<Self> {
        let (mut field, mut ret, mut with, mut name) = (None, None, None, None);
        while !input.is_empty() {
            let key: syn::Ident = input.parse()?;
            input.parse::<syn::Token![=]>()?;
            let val: syn::LitStr = input.parse()?;
            match key.to_string().as_str() {
                "field" => field = Some(val.value()),
                "ret" => ret = Some(val.value()),
                "with" => with = Some(val.value()),
                "name" => name = Some(val.value()),
                other => {
                    return Err(syn::Error::new(
                        key.span(),
                        format!("unknown inspect arg `{other}`"),
                    ))
                }
            }
            if input.peek(syn::Token![,]) {
                input.parse::<syn::Token![,]>()?;
            }
        }
        Ok(InspectArgs {
            field: field.ok_or_else(|| input.error("inspect requires `field`"))?,
            ret: ret.ok_or_else(|| input.error("inspect requires `ret`"))?,
            with,
            name,
        })
    }
}

/// True if a `//` comment is any `// @aristo …` directive (of any kind).
fn is_aristo_directive(comment_text: &str) -> bool {
    comment_text
        .strip_prefix("//")
        .map(|b| b.trim_start().starts_with("@aristo"))
        .unwrap_or(false)
}

/// Recognize `// @aristo inspect(...)` and parse its args. Returns `None` when
/// the comment is not an inspect directive at all; `Some(Ok)` when it parses;
/// `Some(Err(msg))` when it IS an inspect directive but its args are malformed
/// — which is a hard error, because gen-c is the only thing that validates a
/// comment directive (unlike intent/assume, whose macro layer reports).
fn parse_inspect_directive(comment_text: &str) -> Option<Result<InspectArgs, String>> {
    let body = comment_text.strip_prefix("//")?.trim_start();
    let rest = body.strip_prefix("@aristo")?.trim_start();
    let rest = strip_keyword(rest, "inspect")?.trim();
    // A recognized `inspect` keyword commits: from here, any parse failure is a
    // malformed inspect directive, not a "different directive".
    let inner = match rest.strip_prefix('(').and_then(|r| r.strip_suffix(')')) {
        Some(inner) => inner,
        None => return Some(Err("expected `inspect(...)`".to_string())),
    };
    Some(syn::parse_str::<InspectArgs>(inner).map_err(|e| e.to_string()))
}

/// Collect the direct field names of a struct/union body, and whether every
/// member was understood. Returns `(names, complete)`: `complete` is false if
/// any member could not be reduced to a simple field name (anonymous member,
/// bitfield shape we don't model, etc.). Callers must only reject an unknown
/// field when `complete` is true — a codegen tool must never reject a *valid*
/// field it merely failed to parse.
#[aristo::intent(
    "`complete` is false whenever ANY struct member could not be reduced to a \
     plain field name — an anonymous union/struct member, a bitfield, or any \
     shape this walker does not model. The unknown-field check MUST gate on \
     `complete`: rejecting a field when the member list is only partially \
     understood would fail a build on VALID code (a false negative), which for \
     a codegen tool is worse than the silent-drop it replaced. Widening the \
     set of members treated as \"understood\" without proving they are truly \
     enumerable re-opens the false-reject hole.",
    verify = "test",
    id = "c_struct_field_completeness_gates_unknown_field_rejection"
)]
fn c_struct_field_names(body: &Node, source: &str) -> (Vec<String>, bool) {
    let mut names = Vec::new();
    let mut complete = true;
    let mut cursor = body.walk();
    for decl in body.named_children(&mut cursor) {
        if decl.kind() != "field_declaration" {
            // A non-field member (nested struct def, static assert, etc.) — we
            // can't vouch for completeness.
            complete = false;
            continue;
        }
        let mut found_one = false;
        let mut dc = decl.walk();
        for child in decl.named_children(&mut dc) {
            if let Some(n) = field_declarator_name(&child, source) {
                names.push(n);
                found_one = true;
            }
        }
        // A field_declaration with no resolvable declarator (anonymous union
        // member, bitfield-only) means we didn't see everything.
        if !found_one {
            complete = false;
        }
    }
    (names, complete)
}

/// Descend a struct member's declarator to its `field_identifier`, past pointer
/// / array wrappers. `None` for a member with no plain field name.
fn field_declarator_name(node: &Node, source: &str) -> Option<String> {
    let mut cur = *node;
    for _ in 0..16 {
        if cur.kind() == "field_identifier" {
            return cur.utf8_text(source.as_bytes()).ok().map(|s| s.to_string());
        }
        cur = cur.child_by_field_name("declarator")?;
    }
    None
}

#[aristo::intent(
    "inspect directives attach to the type on the line directly below a \
     contiguous block of `// @aristo` directive lines — an intervening \
     intent/assume directive does NOT break the block (adjacency is measured \
     from the last aristo directive of any kind), but a plain comment or a \
     blank-line gap does. This keeps a struct's intent and its inspect \
     directives freely interleavable above it while a reformatter that \
     inserts a blank line still (correctly) detaches them.",
    verify = "test",
    id = "extract_c_inspect_attaches_across_mixed_directive_block"
)]
pub fn extract_c_inspect_directives(source: &str) -> Result<Vec<CInspectDirective>, ExtractError> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_c::LANGUAGE.into())
        .map_err(|e| ExtractError::CParse(format!("tree-sitter-c language load failed: {e}")))?;
    let tree = parser
        .parse(source, None)
        .ok_or_else(|| ExtractError::CParse("tree-sitter returned no parse tree".to_string()))?;
    let root = tree.root_node();
    let src_bytes = source.as_bytes();

    let mut found = Vec::new();
    // Every malformed inspect directive (F1) and unknown-field reference (F2)
    // is collected here and reported together — a codegen input error, since
    // nothing else validates a comment directive.
    let mut problems: Vec<String> = Vec::new();
    // A block of contiguous `// @aristo` directive lines; we collect the
    // inspect args and track the row of the last directive of ANY kind so a
    // Type item directly below the block attaches.
    let mut run: Vec<(InspectArgs, usize)> = Vec::new(); // (args, start_row)
    let mut last_directive_row: Option<usize> = None;
    let mut cursor = root.walk();
    for child in root.children(&mut cursor) {
        if child.kind() == "comment" {
            // A comment not directly below the previous directive breaks the
            // block. (`last_directive_row` is reassigned below in both arms, so
            // only the run needs clearing here.)
            if let Some(last) = last_directive_row {
                if child.start_position().row != last + 1 {
                    run.clear();
                }
            }
            let text = child.utf8_text(src_bytes).unwrap_or("");
            if is_aristo_directive(text) {
                match parse_inspect_directive(text) {
                    Some(Ok(args)) => run.push((args, child.start_position().row)),
                    Some(Err(msg)) => {
                        problems.push(format!("line {}: {msg}", child.start_position().row + 1))
                    }
                    None => {} // a non-inspect aristo directive (intent/assume/expose)
                }
                last_directive_row = Some(child.end_position().row);
            } else {
                // A plain comment breaks the block.
                run.clear();
                last_directive_row = None;
            }
        } else if let Some(item) = c_item(&child, source) {
            if item.region == CoveredRegion::Type && !run.is_empty() {
                if let Some(last) = last_directive_row {
                    if child.start_position().row == last + 1 {
                        // F2: reject a field the struct doesn't declare — but
                        // only when we're sure we enumerated all fields, never
                        // rejecting a valid field we merely failed to parse.
                        let (fields, complete) = c_struct_field_names(&item.body, source);
                        for (args, start_row) in &run {
                            if complete && !fields.contains(&args.field) {
                                problems.push(format!(
                                    "line {}: field `{}` is not declared in `{}`",
                                    start_row + 1,
                                    args.field,
                                    item.name
                                ));
                                continue;
                            }
                            found.push(CInspectDirective {
                                type_name: item.name.clone(),
                                field: args.field.clone(),
                                ret: args.ret.clone(),
                                with: args.with.clone(),
                                name: args.name.clone(),
                                line: start_row + 1,
                            });
                        }
                    }
                }
            }
            run.clear();
            last_directive_row = None;
        } else {
            run.clear();
            last_directive_row = None;
        }
    }
    if !problems.is_empty() {
        return Err(ExtractError::CInspectInvalid(problems.join("\n")));
    }
    Ok(found)
}

// ─── expose directives (I-4): reach a TU-local function from a harness ────

/// A parsed `// @aristo expose` directive: a request to emit a type-checked
/// prototype for one function so a harness can call it. The function is marked
/// `ARISTO_TU_LOCAL` (external linkage when instrumented); this makes its
/// signature callable without the harness hand-writing an unchecked prototype.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CExposeDirective {
    /// The function's name (for ordering / diagnostics).
    pub name: String,
    /// The verbatim source signature — everything from the function's first
    /// token up to (not including) the `{`. It keeps any `ARISTO_TU_LOCAL`
    /// prefix, which expands to nothing when the harness compiles instrumented,
    /// so the emitted `<signature>;` is exactly the real declaration.
    pub signature: String,
    /// 1-indexed line of the directive.
    pub line: usize,
}

/// Recognize `// @aristo expose`. `None` = not an expose directive; `Some(Ok)`
/// = the bare form we support; `Some(Err)` = the `expose(as = "...")` forwarder
/// form, which renames the symbol and is not built yet (documented, deferred).
fn parse_expose_directive(comment_text: &str) -> Option<Result<(), String>> {
    let body = comment_text.strip_prefix("//")?.trim_start();
    let rest = body.strip_prefix("@aristo")?.trim_start();
    let rest = strip_keyword(rest, "expose")?.trim();
    if rest.is_empty() {
        return Some(Ok(()));
    }
    match rest.strip_prefix('(').and_then(|r| r.strip_suffix(')')) {
        Some(inner) if inner.trim().is_empty() => Some(Ok(())),
        Some(inner) => Some(Err(format!(
            "the `expose({})` forwarder form is not yet supported; use bare \
             `// @aristo expose` on a function marked `ARISTO_TU_LOCAL`",
            inner.trim()
        ))),
        None => Some(Err("expected `// @aristo expose` (bare)".to_string())),
    }
}

/// The verbatim signature of a function definition: source bytes from the
/// function's start up to its body's opening brace, trimmed. Robust to the
/// `ARISTO_TU_LOCAL` macro prefix (which tree-sitter mis-parses into an ERROR
/// node) precisely because it uses byte ranges, not the mangled parse tree.
fn c_function_signature(func: &Node, source: &str) -> Option<String> {
    let body = func.child_by_field_name("body")?;
    let sig = source.get(func.start_byte()..body.start_byte())?;
    Some(sig.trim().to_string())
}

#[aristo::intent(
    "The exposed prototype is the function's VERBATIM source signature (bytes \
     up to the body brace), not a signature rebuilt from tree-sitter fields. A \
     function carrying the `ARISTO_TU_LOCAL` macro prefix mis-parses into an \
     ERROR node (the macro is read as the return type and the real return type \
     as an error), so reconstructing `<type> <declarator>` from the tree would \
     emit a WRONG prototype. Byte-range extraction is immune: the emitted \
     `<signature>;` is exactly the real declaration, and `ARISTO_TU_LOCAL` \
     expands to nothing when the harness compiles instrumented.",
    verify = "test",
    id = "expose_prototype_is_verbatim_signature_not_reconstructed"
)]
pub fn extract_c_expose_directives(source: &str) -> Result<Vec<CExposeDirective>, ExtractError> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_c::LANGUAGE.into())
        .map_err(|e| ExtractError::CParse(format!("tree-sitter-c language load failed: {e}")))?;
    let tree = parser
        .parse(source, None)
        .ok_or_else(|| ExtractError::CParse("tree-sitter returned no parse tree".to_string()))?;
    let root = tree.root_node();
    let src_bytes = source.as_bytes();

    let mut found = Vec::new();
    let mut problems: Vec<String> = Vec::new();
    // Number of expose directives in the current contiguous `// @aristo` block.
    let mut pending_expose = 0usize;
    let mut last_directive_row: Option<usize> = None;
    let mut cursor = root.walk();
    for child in root.children(&mut cursor) {
        if child.kind() == "comment" {
            if let Some(last) = last_directive_row {
                if child.start_position().row != last + 1 {
                    pending_expose = 0;
                }
            }
            let text = child.utf8_text(src_bytes).unwrap_or("");
            if is_aristo_directive(text) {
                match parse_expose_directive(text) {
                    Some(Ok(())) => pending_expose += 1,
                    Some(Err(msg)) => {
                        problems.push(format!("line {}: {msg}", child.start_position().row + 1))
                    }
                    None => {}
                }
                last_directive_row = Some(child.end_position().row);
            } else {
                pending_expose = 0;
                last_directive_row = None;
            }
        } else {
            if child.kind() == "function_definition" && pending_expose > 0 {
                if let Some(last) = last_directive_row {
                    if child.start_position().row == last + 1 {
                        match (
                            c_function_name(&child, source),
                            c_function_signature(&child, source),
                        ) {
                            (Some(name), Some(signature)) => {
                                // Emit once even if several expose directives stack.
                                found.push(CExposeDirective {
                                    name,
                                    signature,
                                    line: child.start_position().row + 1,
                                });
                            }
                            _ => problems.push(format!(
                                "line {}: could not resolve the exposed function's signature",
                                child.start_position().row + 1
                            )),
                        }
                    }
                }
            }
            pending_expose = 0;
            last_directive_row = None;
        }
    }
    if !problems.is_empty() {
        return Err(ExtractError::CInspectInvalid(problems.join("\n")));
    }
    Ok(found)
}

/// A C item an annotation can attach to: the bare `name` (for `site = "..."`
/// resolution), the display `site` label, the node whose bytes feed
/// `body_hash`, and the covered-region kind.
struct CItem<'t> {
    name: String,
    site: String,
    body: Node<'t>,
    region: CoveredRegion,
}

/// Resolve the top-level C item a directive attaches to. C-1 covered
/// functions; C-2 adds tagged and typedef `struct` / `union` / `enum`
/// definitions (covered region = the `{ ... }` field / enumerator list).
fn c_item<'t>(node: &Node<'t>, source: &str) -> Option<CItem<'t>> {
    match node.kind() {
        "function_definition" | "declaration" => {
            let name = c_function_name(node, source)?;
            let body = if node.kind() == "declaration" {
                *node
            } else {
                node.child_by_field_name("body")?
            };
            Some(CItem {
                site: format!("fn {name}"),
                name,
                body,
                region: CoveredRegion::Function,
            })
        }
        // `struct Name { ... };` / `union` / `enum` — a bare tagged definition
        // is a top-level specifier (not wrapped in a `declaration`).
        "class_specifier" | "struct_specifier" | "union_specifier" | "enum_specifier" => {
            c_tagged_type_item(node, source)
        }
        // `typedef struct { ... } Name;` — the site name is the new typedef
        // name; the body is the (usually anonymous) specifier's list.
        "type_definition" => c_typedef_type_item(node, source),
        _ => None,
    }
}

/// The enclosing typedef is the declared name, not a second selector
/// for the same byte range.
pub(super) fn type_region<'t>(node: Node<'t>, source: &str) -> Option<(String, Node<'t>)> {
    if node.parent().is_some_and(|n| n.kind() == "type_definition") {
        return None;
    }
    let item = c_item(&node, source)?;
    (item.region == CoveredRegion::Type).then_some((item.site, item.body))
}

/// A bare top-level `struct Name { ... };` (also union / enum): name and body
/// come from the specifier itself.
fn c_tagged_type_item<'t>(spec: &Node<'t>, source: &str) -> Option<CItem<'t>> {
    let keyword = type_keyword(spec)?;
    let name = spec
        .child_by_field_name("name")?
        .utf8_text(source.as_bytes())
        .ok()?
        .to_string();
    // A specifier with no `{ ... }` body is a *reference* (`struct Foo x;`),
    // not a definition — there is nothing to cover, so it does not attach.
    let body = spec.child_by_field_name("body")?;
    Some(CItem {
        site: format!("{keyword} {name}"),
        name,
        body,
        region: CoveredRegion::Type,
    })
}

/// `typedef struct { ... } Name;` — the site name is the typedef name; the
/// body is the specifier's list.
fn c_typedef_type_item<'t>(td: &Node<'t>, source: &str) -> Option<CItem<'t>> {
    let spec = td.child_by_field_name("type")?;
    let keyword = type_keyword(&spec)?;
    let body = spec.child_by_field_name("body")?;
    let name = td
        .child_by_field_name("declarator")?
        .utf8_text(source.as_bytes())
        .ok()?
        .to_string();
    Some(CItem {
        site: format!("{keyword} {name}"),
        name,
        body,
        region: CoveredRegion::Type,
    })
}

fn type_keyword(spec: &Node) -> Option<&'static str> {
    match spec.kind() {
        "class_specifier" => Some("class"),
        "struct_specifier" => Some("struct"),
        "union_specifier" => Some("union"),
        "enum_specifier" => Some("enum"),
        _ => None,
    }
}

// The two tokens occur in source order. A definition in the true arm
// of a guard cannot expand a name inside its #elif or #else arm.
fn can_expand(definition: Node, token: Node) -> bool {
    std::iter::successors(definition.parent(), Node::parent).all(|guard| {
        !guard
            .child_by_field_name("alternative")
            .is_some_and(|other| {
                definition.end_byte() <= other.start_byte()
                    && other.start_byte() <= token.start_byte()
                    && token.end_byte() <= other.end_byte()
            })
    })
}

// C and C++ remove backslash-newlines before recognizing identifiers
// or preprocessing directives. Keep the cumulative byte displacement at
// each join; the original tree still owns comment lines and body bytes.
fn logical_lines(source: &str) -> (std::borrow::Cow<'_, str>, Vec<(usize, usize)>) {
    let mut joined = String::new();
    let mut gaps = Vec::new();
    let mut start = 0;
    for (at, _) in source.match_indices('\\') {
        let end = if source[at..].starts_with("\\\n") {
            at + 2
        } else if source[at..].starts_with("\\\r\n") {
            at + 3
        } else {
            continue;
        };
        joined.push_str(&source[start..at]);
        gaps.push((joined.len(), end - joined.len()));
        start = end;
    }
    if gaps.is_empty() {
        return (source.into(), gaps);
    }
    joined.push_str(&source[start..]);
    (joined.into(), gaps)
}

// Index every physical fragment of a split or macro-dependent name, not
// just its first token: recovery can expose a suffix as a complete name.
fn uncertain_names(root: Node, source: &str) -> std::collections::HashSet<usize> {
    let (source, gaps) = logical_lines(source);
    let tree = (!gaps.is_empty()).then(|| {
        let mut parser = Parser::new();
        parser
            .set_language(&root.language())
            .expect("language of a parsed tree");
        parser
            .parse(source.as_bytes(), None)
            .expect("parser has a language and no cancellation")
    });
    let root = tree.as_ref().map_or(root, |tree| tree.root_node());

    let mut macros: HashMap<&str, Vec<Node>> = HashMap::new();
    let mut uncertain = std::collections::HashSet::new();
    for part in super::directive::nodes(root) {
        match part.kind() {
            "preproc_function_def" | "preproc_def" => {
                if let Some(name) = part.child_by_field_name("name") {
                    macros
                        .entry(&source[name.byte_range()])
                        .or_default()
                        .push(part);
                }
            }
            "preproc_call" if part.parent() == Some(root) => {
                if let (Some(directive), Some(arg)) = (
                    part.child_by_field_name("directive"),
                    part.child_by_field_name("argument"),
                ) {
                    if &source[directive.byte_range()] == "#undef" {
                        macros.remove(source[arg.byte_range()].trim());
                    }
                }
            }
            "identifier" | "field_identifier" | "type_identifier" | "namespace_identifier" => {
                let invoked = macros.get(&source[part.byte_range()]).is_some_and(|defs| {
                    defs.iter().any(|&def| {
                        (def.kind() == "preproc_def"
                            || part
                                .parent()
                                .is_some_and(|n| n.kind() == "function_declarator"))
                            && can_expand(def, part)
                    })
                });
                let range = part.byte_range();
                if range.is_empty() {
                    continue;
                }
                let first = gaps.partition_point(|&(pos, _)| pos <= range.start);
                let last = gaps.partition_point(|&(pos, _)| pos < range.end);
                if !invoked && first == last {
                    continue;
                }
                let shift = gaps[..first].last().map_or(0, |&(_, shift)| shift);
                uncertain.insert(range.start + shift);
                uncertain.extend(gaps[first..last].iter().map(|(pos, shift)| pos + shift));
            }
            _ => {}
        }
    }
    uncertain
}

/// Keep the affected declarations out of both the item and statement walks.
/// An export qualifier is harmless; expanding the declarator itself is not.
pub(super) fn uncertain_owners(root: Node, source: &str) -> std::collections::HashSet<usize> {
    let mut uncertain = std::collections::HashSet::new();
    if !source.contains(['#', '\\']) {
        return uncertain;
    }
    let names = uncertain_names(root, source);
    if names.is_empty() {
        return uncertain;
    }
    for part in directive::nodes(root).filter(|n| {
        matches!(
            n.kind(),
            "identifier" | "field_identifier" | "type_identifier" | "namespace_identifier"
        ) && names.contains(&n.start_byte())
    }) {
        let mut child = part;
        for parent in std::iter::successors(part.parent(), Node::parent) {
            // Only the name path supplies ownership; a macro in the
            // return type is not part of the function's name.
            if parent.child_by_field_name("type") == Some(child) {
                break;
            }
            child = parent;
            match parent.kind() {
                "function_definition"
                | "declaration"
                | "field_declaration"
                | "class_specifier"
                | "struct_specifier"
                | "union_specifier"
                | "namespace_definition"
                | "namespace_alias_definition" => {
                    uncertain.insert(parent.id());
                    break;
                }
                "function_declarator"
                | "nested_namespace_specifier"
                | "template_type"
                | "qualified_identifier"
                | "pointer_declarator"
                | "parenthesized_declarator"
                | "reference_declarator" => {}
                _ => break,
            }
        }
    }
    uncertain
}

/// Resolve the function nearest the declared identifier. Crossing a pointer
/// clears the outer parameter list: `(*callback)(int)` is a variable but
/// `(*get(void))(int)` names a function. Directly nested lists, as in
/// `API(name)(int)`, require macro expansion, not a guess at the name.
pub(super) fn function_declarator(node: Node) -> Option<Node> {
    let mut cursor = node.walk();
    let mut declarations = node.children_by_field_name("declarator", &mut cursor);
    let current = declarations.next()?;
    if declarations.next().is_some() {
        return None;
    }
    declared_function(current)
}

pub(super) fn inner_declarator(node: Node) -> Option<Node> {
    node.named_children(&mut node.walk())
        .find(|n| !n.is_extra())
}

pub(super) fn declared_function(mut current: Node) -> Option<Node> {
    let mut function = None;
    loop {
        current = match current.kind() {
            "pointer_declarator" => {
                function = None;
                current.child_by_field_name("declarator")?
            }
            "reference_declarator" => {
                function = None;
                inner_declarator(current)?
            }
            "parenthesized_declarator" => inner_declarator(current)?,
            "function_declarator" => {
                let name = current.child_by_field_name("declarator")?;
                if name.kind() == "function_declarator" {
                    return None;
                }
                function = Some(current);
                name
            }
            _ => return function,
        };
    }
}

fn c_function_name(func: &Node, source: &str) -> Option<String> {
    let mut name = function_declarator(*func)?.child_by_field_name("declarator")?;
    while name.kind() == "parenthesized_declarator" {
        name = inner_declarator(name)?;
    }
    // C recovery can turn `Cache::get` into an error followed by an
    // ordinary-looking `get` declarator. A dropped owner changes the site,
    // unlike an unexpanded export qualifier.
    if func.has_error()
        && directive::nodes(*func)
            .take_while(|n| n.start_byte() < name.start_byte())
            .any(|n| n.is_error() && source[n.byte_range()].trim_end().ends_with("::"))
    {
        return None;
    }
    (name.kind() == "identifier" && !name.is_missing())
        .then(|| source[name.byte_range()].to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash::text_hash;
    use crate::index::AnnotationKind;
    use crate::walk::extract::ParentRaw;

    fn extract(s: &str) -> Vec<ExtractedAnnotation> {
        extract_from_c_source(s).expect("test source must parse as C")
    }

    #[test]
    fn comments_are_not_a_parenthesized_declarator_name() {
        let body = "{ return 3; }";
        let src =
            format!("// @aristo intent(\"load\")\nint (/* api */ (/* id */ load))(void) {body}");
        let row = &extract(&src)[0];
        assert_eq!(row.site, "fn load");
        assert_eq!(row.body_hash, crate::hash::body_hash(body));
    }

    #[test]
    fn split_identifiers_never_bind_their_last_fragment() {
        for splice in ["\\\n", "\\\r\n\\\r\n", "\\\n\\\n\\\n"] {
            let claim = "// @aristo intent(site=\"port\", \"prototype\")";
            let proto = "int port(void);";
            let src = format!("{proto}\nint im{splice}port(void) {{ return 8; }}\n{claim}");
            let ann = &extract(&src)[0];
            assert_eq!(ann.body_hash, crate::hash::body_hash(proto));
            assert_eq!(ann.line, src.lines().count());
            let implicit =
                format!("// @aristo intent(\"load\")\nint im{splice}port(void) {{return 9;}}");
            assert!(extract_from_c_source(&implicit)
                .unwrap_err()
                .to_string()
                .contains("line 1:"));
        }
    }

    #[test]
    fn macro_identity_uses_logical_lines_but_hashes_keep_physical_bytes() {
        for define in [
            "#de\\\nfine READ fetch",
            "#define RE\\\n\\\nAD fetch",
            "#d\\\r\nefine RE\\\r\nAD fetch",
        ] {
            let proto = "int READ(void);";
            let src = format!("{proto}\n{define}\nint READ(void) {{return 9;}}\n// @aristo intent(site=\"READ\", \"original\")");
            let ann = &extract(&src)[0];
            assert_eq!(ann.body_hash, crate::hash::body_hash(proto));
            assert_eq!(ann.line, src.lines().count());
            let src =
                format!("{define}\n// @aristo intent(\"load\")\nint READ(void) {{return 0;}}");
            let err = extract_from_c_source(&src).unwrap_err();
            assert!(err
                .to_string()
                .contains(&format!("line {}:", define.lines().count() + 1)));
        }
        let body = "{return 1 + \\\r\n 2;}";
        let src =
            format!("#define LONG \\\r\n 3\n// @aristo intent(\"sum\")\nint sum(void) {body}");
        let row = &extract(&src)[0];
        assert_eq!(row.line, 3);
        assert_eq!(row.body_hash, crate::hash::body_hash(body));
    }

    #[test]
    fn repeated_declarations_need_a_single_compatible_implementation() {
        for source in [
            "int read(int);\nint read(float n) { return 1; }",
            "int read(int *);\nint read(int n) { return 1; }",
            "int *read(int);\nint read(int n) { return 1; }",
            "const int *read(int);\nint *read(int n) { return 0; }",
            "int (*read(int))(float);\nint (*read(int n))(double) { return 0; }",
            "int read(int);\nint read(int n);",
        ] {
            let src = format!("{source}\n// @aristo intent(site=\"read\", \"type\")");
            assert!(extract_from_c_source(&src)
                .unwrap_err()
                .to_string()
                .contains("line 3:"));
        }
        for source in [
            "int *read(int);\nint *read(int n) { return 0; }",
            "extern int read(int);\nint read(int n) { return 0; }",
            "int (*read(int))(float);\nint (*read(int n))(float) { return 0; }",
        ] {
            let src = format!("{source}\n// @aristo intent(site=\"read\", \"type\")");
            assert_eq!(
                extract(&src)[0].body_hash,
                crate::hash::body_hash("{ return 0; }")
            );
        }

        let src = "int read(int);\nint read(int n);\nint read(int x) { return 2; }\n// @aristo intent(site=\"read\", \"type\")";
        assert_eq!(
            extract(src)[0].body_hash,
            crate::hash::body_hash("{ return 2; }")
        );
    }

    #[test]
    fn a_tag_and_a_typedef_for_the_same_body_are_one_target() {
        let src = "typedef struct Node {int n;} Node;\n// @aristo intent(site=\"Node\", \"type\")";
        assert_eq!(
            extract(src)[0].body_hash,
            crate::hash::body_hash("{int n;}")
        );
    }

    #[test]
    fn macro_visibility_ends_at_an_exclusive_branch_or_an_unconditional_undef() {
        for source in [
            "#if MS\n#define WRITE _write\n#elif OLD\n#define WRITE(name) name\n#else\nint WRITE(void) {return 1;}\n#endif",
            "#define WRITE _write\n#undef WRITE\nint WRITE(void) {return 1;}",
        ] {
            let mut parser = Parser::new();
            parser.set_language(&tree_sitter_c::LANGUAGE.into()).unwrap();
            let tree = parser.parse(source, None).unwrap();
            assert!(uncertain_owners(tree.root_node(), source).is_empty(), "{source}");
        }
    }

    #[test]
    fn selectors_see_tags_inside_declarations() {
        for decl in [
            "struct List { int n; } head;",
            "typedef struct List { int n; } Node;",
        ] {
            let src =
                format!("{decl}\nint List(void);\n// @aristo intent(site=\"List\", \"which?\")");
            assert!(extract_from_c_source(&src)
                .unwrap_err()
                .to_string()
                .contains("line 3:"));
        }
    }

    #[test]
    fn a_claim_cannot_hide_a_second_block_on_its_line() {
        let src = "/* @aristo intent(\"one\") */ /* @aristo intent(site=\"two\", \"two\") */\nint one(void) {return 0;}\nint two(void) {return 1;}";
        let err = extract_from_c_source(src).unwrap_err();
        assert!(err.to_string().contains("line 1:"), "{err}");
    }

    #[test]
    fn prototypes_need_literal_names_too() {
        for src in [
            "#define API(n) n(void)\nint API(open);\n// @aristo intent(site=\"API\", \"open\")",
            "int re\\\nad(void);\n// @aristo intent(site=\"ad\", \"read\")",
        ] {
            let err = extract_from_c_source(src).unwrap_err();
            assert!(err.to_string().contains("line 3:"), "{err}");
        }
    }

    #[test]
    fn macro_names_become_literal_again_after_undef() {
        let src = "#define READ fetch\n#undef READ\n// @aristo intent(\"read\")\nint READ(void) {return 8;}";
        let row = &extract(src)[0];
        assert_eq!(row.site, "fn READ");
        assert_eq!(row.body_hash, crate::hash::body_hash("{return 8;}"));
    }

    #[test]
    fn splices_cannot_make_a_macro_or_suffix_look_like_a_function_name() {
        for (prefix, name) in [
            ("#de\\\nfine READ fetch\n", "READ"),
            ("#define RE\\\r\n\\\r\nAD fetch\n", "READ"),
            ("", "re\\\n\\\nad"),
        ] {
            let src =
                format!("{prefix}// @aristo intent(\"load\")\nint {name}(void) {{return 1;}}");
            let line = prefix.lines().count() + 1;
            let err = extract_from_c_source(&src).unwrap_err();
            assert!(err.to_string().contains(&format!("line {line}:")), "{err}");
        }
    }

    #[test]
    fn uncertain_declarators_never_stand_in_for_a_file_scope_function() {
        for (decl, implementation, site) in [
            ("int (API)(void);", "int API(load) { return 1; }", "API"),
            ("int ad(void);", "int re\\\nad(void) { return 1; }", "ad"),
        ] {
            let src = format!("#define API(n) n(void)\n{decl}\n{implementation}\n// @aristo intent(site=\"{site}\", \"declaration\")");
            let rows = extract(&src);
            assert_eq!(rows[0].body_hash, crate::hash::body_hash(decl), "{src}");
        }
        let src = "#define EXPORT(n) n(void)\n// @aristo intent(\"load\")\nint EXPORT(load) { return 2; }";
        assert!(extract_from_c_source(src)
            .unwrap_err()
            .to_string()
            .contains("line 2:"));
    }

    #[test]
    fn nested_statement_cannot_borrow_an_outer_function_site() {
        let src = "int outer(void) {\nint inner(void) {\n// @aristo intent(\"inner\")\nreturn 3;\n}\nreturn inner();\n}";
        let err = extract_from_c_source(src).unwrap_err();
        assert!(err.to_string().contains("line 3:"), "{err}");
    }

    #[test]
    fn macro_comments_need_a_line_diagnostic_even_inside_opaque_arguments() {
        for (line, src) in [
            (
                2,
                "#define X 1 \\\n// @aristo intent(\"x\")\nint b(void) {}",
            ),
            (1, "#define X 1 // @aristo intent(\"x\")\nint b(void) {}"),
        ] {
            let error = extract_from_c_source(src).unwrap_err().to_string();
            assert!(error.contains(&format!("line {line}:")), "{src}: {error}");
        }
        assert!(extract(r#"#define TEXT "// @aristo intent(\"not code\")""#).is_empty());
    }

    #[test]
    fn a_macro_name_is_not_a_function_site() {
        for (line, source) in [
            (2, "#define API(x) x\n// @aristo intent(\"read\")\nint API(read)(void) { return 1; }"),
            (3, "#define API(x) x\n#ifdef FLAG\n// @aristo intent(\"read\")\nint API(read)(void) { return 1; }\n#endif"),
            (2, "int API(read)(void) { return 1; }\n// @aristo intent(site=\"API\", \"read\")"),
        ] {
            let error = extract_from_c_source(source).unwrap_err().to_string();
            assert!(error.contains(&format!("line {line}:")), "{source}: {error}");
        }
    }

    #[test]
    fn a_row_match_must_belong_to_the_adjacent_declaration() {
        for src in [
            "// @aristo intent(\"state\")\nint state; int other(void) { return 2; }",
            "// @aristo intent(\"attribute gap\")\n[[nodiscard]]\n\nint f(void) { return 1; }",
        ] {
            let err = extract_from_c_source(src).unwrap_err();
            assert!(err.to_string().contains("line 1:"), "{err}");
        }
    }

    #[test]
    fn c_recovery_preserves_complete_bodies_without_inventing_a_declarator() {
        for (signature, body) in [
            ("API int read(void)", "{ return 1; }"),
            ("int EXPORT read(unsigned long n)", "{ return (int)n; }"),
            ("static int read(_Atomic(int) *x)", "{ return *x; }"),
            ("int read(x) int x;", "{ return x; }"),
            ("int read(int x)", "{ EACH(i) { x += i; } return x; }"),
            (
                "int read(int x)",
                "{\n#if A\n x++;\n#else\n x--;\n#endif\n return x;\n}",
            ),
        ] {
            let src = format!("// @aristo intent(\"read\")\n{signature} {body}");
            let rows = extract(&src);
            assert_eq!(rows[0].site, "fn read", "{src}");
            assert_eq!(rows[0].body_hash, crate::hash::body_hash(body));
        }
        for broken in [
            "int read(void) { return +; }",
            "int read(void) {",
            "API(read) { return 1; }",
            "int Cache::read() { return 1; }",
            "int api::Box::read() const { return 2; }",
            "const int *Cache::read() { return 0; }",
        ] {
            let src = format!("// @aristo intent(\"read\")\n{broken}");
            let err = extract_from_c_source(&src).unwrap_err();
            assert!(err.to_string().contains("line 1:"), "{err}");
        }
    }

    #[test]
    fn a_parenthesized_function_name_is_not_a_pointer_variable() {
        for src in [
            "int (max)(int a) { return a; }",
            "int (*max(void))(int) { return 0; }",
        ] {
            let rows = extract(&format!("// @aristo intent(\"max\")\n{src}"));
            assert_eq!(rows[0].site, "fn max");
        }
    }

    #[test]
    fn only_file_scope_declarations_participate_in_explicit_lookups() {
        let source = "// @aristo intent(site=\"open\", \"external\")\nint open(const char *name);\nint other(void) { struct open { int count; }; return 1; }";
        let rows = extract(source);
        assert_eq!(rows[0].site, "fn open");
        assert_eq!(
            rows[0].body_hash,
            crate::hash::body_hash("int open(const char *name);")
        );
        let source = format!("{source}\nint open(const char *name) {{ return 3; }}");
        assert_eq!(
            extract(&source)[0].body_hash,
            crate::hash::body_hash("{ return 3; }")
        );
    }

    #[test]
    fn distinct_declarations_cannot_share_a_bare_selector() {
        for declarations in [
            "int f(void) { return 1; }\nint f(void) { return 2; }",
            "struct f { int x; };\nint f(struct f *);",
            "struct f { int x; };\nint f(struct f *x) { return x->x; }",
        ] {
            let src = format!("// @aristo intent(site=\"f\", \"named\")\n{declarations}");
            assert!(extract_from_c_source(&src)
                .unwrap_err()
                .to_string()
                .contains("line 1:"));
        }
    }

    #[test]
    fn unsafe_adjacency_reports_the_directive_instead_of_another_name() {
        for (line, src) in [
            (1, "int a(void) {} // @aristo intent(\"a\")\nint b(void) {}"),
            (
                1,
                "// @aristo intent(\"a\", // details\n// @aristo intent(\"b\")\nint b(void) {}",
            ),
        ] {
            let error = extract_from_c_source(src).unwrap_err().to_string();
            assert!(error.contains(&format!("line {line}:")), "{src}: {error}");
        }
    }

    #[test]
    fn continuations_use_their_first_line_and_adjoin_the_end_of_the_run() {
        let source = r#"// @aristo intent("call", // named argument below
//     id="call")
// documentation
int value(int x) {
    // @aristo assume("unused",
    //     id="statement")
    return x;
}"#;
        let rows = extract(source);
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].line, rows[0].id.as_deref()), (1, Some("call")));
        assert_eq!(
            (rows[1].line, rows[1].id.as_deref()),
            (5, Some("statement"))
        );
        assert_eq!(rows[1].body_hash, crate::hash::body_hash("return x;"));
    }

    #[test]
    fn extracts_intent_directive_above_function() {
        let src = "\
// @aristo intent(\"adds one to the input\", verify = \"test\", id = \"add_one\")
int add_one(int x) { return x + 1; }
";
        let ann = extract(src);
        assert_eq!(ann.len(), 1);
        assert_eq!(ann[0].kind, AnnotationKind::Intent);
        assert_eq!(ann[0].form, AnnotationForm::Attribute);
        assert_eq!(ann[0].text, "adds one to the input");
        assert_eq!(ann[0].verify.as_deref(), Some("\"test\""));
        assert_eq!(ann[0].id.as_deref(), Some("add_one"));
        assert_eq!(ann[0].site, "fn add_one");
        assert_eq!(ann[0].covered_region, CoveredRegion::Function);
        assert_eq!(ann[0].line, 1);
    }

    #[test]
    fn unsupported_first_item_never_hands_its_directive_to_a_later_definition() {
        for first in [
            "int ALIAS(void) { return 1; }",
            "int EXPORT(one) { return 1; }",
            "int API(one)(void) { return 1; }",
            "int *ALIAS(void) { return 0; }",
            "int value = 1;",
            "int (*callback)(void);",
            "struct One;",
            "struct One value;",
            "struct { int a; };",
            "union { int a; };",
            "enum { ONE };",
            "typedef int One;",
            "typedef struct One One;",
            "???;",
            ";",
        ] {
            let prefix = "#define ALIAS one\n#define EXPORT(name) name(void)\n";
            let pair = format!("{first} int two(void) {{ return 2; }}");
            let src = format!("{prefix}// @aristo intent(\"first\")\n{pair}");
            let err = extract_from_c_source(&src).unwrap_err();
            assert!(err.to_string().contains("line 3:"), "{src}: {err}");

            let named = format!("{prefix}// @aristo intent(site=\"two\", \"named\")\n{pair}");
            let rows = extract(&named);
            assert_eq!(rows[0].site, "fn two", "{first}");
            assert_eq!(rows[0].body_hash, crate::hash::body_hash("{ return 2; }"));
        }
    }

    #[test]
    fn leading_comment_does_not_hide_the_first_definition_on_a_shared_line() {
        let src = "// @aristo intent(\"first\")\n/* docs */ int one(void) {return 1;} int two(void) {return 2;}";
        let rows = extract(src);
        assert_eq!(rows[0].site, "fn one");
        assert_eq!(rows[0].body_hash, crate::hash::body_hash("{return 1;}"));
    }

    #[test]
    fn adjacent_directive_targets_first_function_on_shared_line() {
        let ann = extract(
            r#"// @aristo intent("returns one")
// @aristo intent(site = "two", "returns two")
int one(void) { return 1; } int two(void) { return 2; }
"#,
        );
        assert_eq!(ann.len(), 2);
        assert_eq!(ann[0].site, "fn one");
        assert_eq!(ann[0].body_hash, crate::hash::body_hash("{ return 1; }"));
        assert_eq!(ann[1].site, "fn two");
        assert_eq!(ann[1].body_hash, crate::hash::body_hash("{ return 2; }"));
    }

    #[test]
    fn extracts_assume_directive_has_no_verify() {
        let src = "\
// @aristo assume(\"the OS zero-fills freshly mmapped pages\")
int reads_zeroed(void) { return 0; }
";
        let ann = extract(src);
        assert_eq!(ann.len(), 1);
        assert_eq!(ann[0].kind, AnnotationKind::Assume);
        assert_eq!(ann[0].verify, None);
    }

    #[test]
    fn parses_parent_singular_and_list() {
        let src = "\
// @aristo intent(\"child\", parent = \"ancestor\")
int a(void) { return 0; }
// @aristo intent(\"multi\", parent = [\"one\", \"two\"])
int b(void) { return 0; }
";
        let ann = extract(src);
        assert_eq!(ann.len(), 2);
        assert_eq!(ann[0].parent, Some(ParentRaw::Single("ancestor".into())));
        assert_eq!(
            ann[1].parent,
            Some(ParentRaw::Multiple(vec!["one".into(), "two".into()]))
        );
    }

    #[test]
    fn resolves_name_of_pointer_returning_function() {
        let src = "\
// @aristo intent(\"allocates a buffer of n bytes\")
char *make_buf(int n) { return 0; }
";
        let ann = extract(src);
        assert_eq!(ann.len(), 1);
        assert_eq!(ann[0].site, "fn make_buf");
    }

    #[test]
    fn blank_line_between_directive_and_function_detaches() {
        let src = "\
// @aristo intent(\"detached — a blank line breaks adjacency\")

int f(void) { return 0; }
";
        assert!(extract_from_c_source(src)
            .unwrap_err()
            .to_string()
            .contains("line 1"));
    }

    #[test]
    fn non_directive_comment_is_ignored() {
        let src = "\
// an ordinary comment
int f(void) { return 0; }
";
        assert!(extract(src).is_empty());
    }

    #[test]
    fn stacked_directives_both_attach() {
        let src = "\
// @aristo intent(\"describes behaviour\")
// @aristo assume(\"relies on an external invariant\")
int f(void) { return 0; }
";
        let ann = extract(src);
        assert_eq!(ann.len(), 2, "a contiguous run of directives all attach");
        assert_eq!(ann[0].kind, AnnotationKind::Intent);
        assert_eq!(ann[1].kind, AnnotationKind::Assume);
        assert_eq!(ann[0].site, "fn f");
        assert_eq!(ann[1].site, "fn f");
    }

    #[test]
    fn returns_annotations_in_source_order() {
        let src = "\
// @aristo intent(\"first\")
int a(void) { return 0; }
// @aristo intent(\"second\")
int b(void) { return 0; }
// @aristo intent(\"third\")
int c(void) { return 0; }
";
        let ann = extract(src);
        assert_eq!(ann.len(), 3);
        assert_eq!(ann[0].text, "first");
        assert_eq!(ann[1].text, "second");
        assert_eq!(ann[2].text, "third");
        assert!(ann[0].line < ann[1].line);
        assert!(ann[1].line < ann[2].line);
    }

    #[test]
    fn source_without_directives_returns_empty() {
        let src = "int plain(void) { return 42; }\n";
        assert!(extract(src).is_empty());
    }

    #[test]
    fn malformed_args_report_the_directive_line() {
        let src = "\
// @aristo intent(no_text = \"x\")
int bad(void) { return 0; }
";
        assert!(extract_from_c_source(src)
            .unwrap_err()
            .to_string()
            .contains("line 1"));
    }

    #[test]
    fn text_hash_is_populated() {
        let ann = extract("// @aristo intent(\"hello\")\nint x(void) { return 0; }\n");
        assert_eq!(ann[0].text_hash, text_hash("hello"));
    }

    #[test]
    fn body_hash_changes_with_body_but_not_with_text() {
        let a = extract("// @aristo intent(\"v1\")\nint f(void) { return 1; }\n");
        let b = extract("// @aristo intent(\"v2\")\nint f(void) { return 1; }\n");
        let c = extract("// @aristo intent(\"v1\")\nint f(void) { return 2; }\n");
        // Text-only edit: body_hash stable, text_hash differs.
        assert_ne!(a[0].text_hash, b[0].text_hash);
        assert_eq!(
            a[0].body_hash, b[0].body_hash,
            "body unchanged → hash stable"
        );
        // Body edit: body_hash flips.
        assert_ne!(
            a[0].body_hash, c[0].body_hash,
            "body changed → hash changes"
        );
    }

    // ─── type sites (C-2): struct / union / enum ─────────────────────────

    #[test]
    fn extracts_directive_on_tagged_struct() {
        let src = "\
// @aristo intent(\"a live key maps to the newest record's location\", id = \"keydir_entry\")
struct Entry {
    unsigned long file_id;
    unsigned long offset;
};
";
        let ann = extract(src);
        assert_eq!(ann.len(), 1);
        assert_eq!(ann[0].site, "struct Entry");
        assert_eq!(ann[0].covered_region, CoveredRegion::Type);
    }

    #[test]
    fn extracts_directive_on_enum_and_union() {
        let src = "\
// @aristo intent(\"record tag discriminates a put from a tombstone\")
enum RecordTag { PUT, TOMBSTONE };
// @aristo intent(\"payload is interpreted per the record tag\")
union Payload { long as_int; double as_float; };
";
        let ann = extract(src);
        assert_eq!(ann.len(), 2);
        assert_eq!(ann[0].site, "enum RecordTag");
        assert_eq!(ann[0].covered_region, CoveredRegion::Type);
        assert_eq!(ann[1].site, "union Payload");
        assert_eq!(ann[1].covered_region, CoveredRegion::Type);
    }

    #[test]
    fn extracts_directive_on_typedef_struct() {
        let src = "\
// @aristo intent(\"opaque store handle; single-writer\", id = \"db_handle\")
typedef struct {
    int fd;
    unsigned long next_seqno;
} Db;
";
        let ann = extract(src);
        assert_eq!(ann.len(), 1);
        assert_eq!(ann[0].site, "struct Db");
        assert_eq!(ann[0].covered_region, CoveredRegion::Type);
    }

    #[test]
    fn type_body_hash_changes_with_fields_but_not_directive_text() {
        let a = extract("// @aristo intent(\"v1\")\nstruct S { int a; };\n");
        let b = extract("// @aristo intent(\"v2\")\nstruct S { int a; };\n");
        let c = extract("// @aristo intent(\"v1\")\nstruct S { int a; int b; };\n");
        assert_ne!(a[0].text_hash, b[0].text_hash);
        assert_eq!(a[0].body_hash, b[0].body_hash, "field list unchanged");
        assert_ne!(a[0].body_hash, c[0].body_hash, "field added → hash changes");
    }

    #[test]
    fn directive_on_a_plain_variable_declaration_does_not_attach() {
        // `struct Foo x;` is a reference, not a definition — no body to cover.
        let src = "\
struct Foo { int a; };
// @aristo intent(\"not a definition\")
struct Foo x;
";
        assert!(extract_from_c_source(src)
            .unwrap_err()
            .to_string()
            .contains("line 2"));
    }

    // ─── explicit target selection (C-2): site = "..." ──────────────────
    // `site = "name"` must be the FIRST argument — it is peeled off before the
    // shared grammar (Option B; see DirectiveArgs).

    #[test]
    fn site_targets_a_function_not_adjacent() {
        // The directive sits above a variable declaration (which adjacency
        // cannot attach to), but `site` names the function below it.
        let src = "\
// @aristo intent(site = \"db_open\", \"open recovers the durable prefix\", verify = \"test\", id = \"recover\")
static int internal_state;

int db_open(const char *dir) { return 0; }
";
        let ann = extract(src);
        assert_eq!(ann.len(), 1);
        assert_eq!(ann[0].site, "fn db_open");
        assert_eq!(ann[0].id.as_deref(), Some("recover"));
        assert_eq!(ann[0].verify.as_deref(), Some("\"test\""));
    }

    #[test]
    fn site_reaches_past_an_intervening_comment() {
        // A kernel-doc / Doxygen block between the directive and the function
        // breaks adjacency; `site` reaches the target anyway.
        let src = "\
// @aristo intent(site = \"clamp\", \"clamps the value into the range\")
// an ordinary doc comment that would break plain adjacency
int clamp(int x) { return x; }
";
        let ann = extract(src);
        assert_eq!(ann.len(), 1);
        assert_eq!(ann[0].site, "fn clamp");
    }

    #[test]
    fn site_targets_a_type_by_name() {
        let src = "\
// @aristo intent(site = \"Entry\", \"a live key maps to its newest record\")
int unrelated(void) { return 0; }
typedef struct { unsigned long off; } Entry;
";
        let ann = extract(src);
        assert_eq!(ann.len(), 1);
        assert_eq!(ann[0].site, "struct Entry");
        assert_eq!(ann[0].covered_region, CoveredRegion::Type);
    }

    #[test]
    fn site_to_unknown_name_is_an_error() {
        // `site` present but no such item — adjacency is not a fallback.
        let src = "\
// @aristo intent(site = \"nope\", \"targets a nonexistent item\")
int real(void) { return 0; }
";
        assert!(extract_from_c_source(src)
            .unwrap_err()
            .to_string()
            .contains("line 1"));
    }

    #[test]
    fn site_overrides_adjacency() {
        let src = "\
// @aristo intent(\"attaches by adjacency\", id = \"adj\")
int alpha(void) { return 0; }
// @aristo intent(site = \"alpha\", \"overrides adjacency to target alpha\", id = \"exp\")
int beta(void) { return 0; }
";
        let ann = extract(src);
        assert_eq!(ann.len(), 2);
        assert_eq!(ann[0].id.as_deref(), Some("adj"));
        assert_eq!(ann[0].site, "fn alpha");
        // The second directive is adjacent to `beta` but `site` retargets it.
        assert_eq!(ann[1].id.as_deref(), Some("exp"));
        assert_eq!(ann[1].site, "fn alpha");
    }

    // ─── statement-form directives (C-2): the intent_stmt analog ─────────

    #[test]
    fn statements_are_not_expression_fragments() {
        for rest in [
            "return call(\n// @aristo intent(\"no\")\nx);",
            "return\n// @aristo intent(\"no\")\nx * 2;",
            "int y;\n// @aristo intent(\"no\")\nreturn +;",
        ] {
            let src = format!("int f(int x) {{ {rest} }}");
            assert!(
                extract_from_c_source(&src)
                    .unwrap_err()
                    .to_string()
                    .contains("line 2:"),
                "{src}"
            );
        }
    }

    #[test]
    fn local_declarations_and_conditional_statements_stay_with_their_owner() {
        let src = "int f(void) {\n#if FEATURE\n// @aristo intent(\"alias\")\ntypedef int Value;\n// @aristo intent(\"proto\")\nextern Value read(void);\n// @aristo intent(\"read\")\nreturn read();\n#else\nreturn 0;\n#endif\n}";
        let rows = extract(src);
        assert_eq!(rows.len(), 3);
        for (row, text) in rows.iter().zip([
            "typedef int Value;",
            "extern Value read(void);",
            "return read();",
        ]) {
            assert_eq!(row.covered_region, CoveredRegion::Statement);
            assert_eq!(row.site, "fn f");
            assert_eq!(row.body_hash, crate::hash::body_hash(text));
        }
    }

    #[test]
    fn extracts_stmt_directive_before_a_loop() {
        let src = "\
int checksum(const char *buf, int n) {
    int sum = 0;
    // @aristo intent(\"each byte contributes once; no index is read twice\", verify = \"test\")
    for (int i = 0; i < n; i++) {
        sum += buf[i];
    }
    return sum;
}
";
        let ann = extract(src);
        assert_eq!(ann.len(), 1);
        assert_eq!(ann[0].form, AnnotationForm::Statement);
        assert_eq!(ann[0].covered_region, CoveredRegion::Statement);
        assert_eq!(ann[0].site, "fn checksum", "site is the enclosing function");
    }

    #[test]
    fn extracts_stmt_directive_nested_in_a_loop_body() {
        let src = "\
int f(int n) {
    for (int i = 0; i < n; i++) {
        // @aristo intent(\"the accumulator never overflows for valid n\")
        long acc = i;
        (void) acc;
    }
    return 0;
}
";
        let ann = extract(src);
        assert_eq!(
            ann.len(),
            1,
            "a directive nested in a loop body must attach"
        );
        assert_eq!(ann[0].form, AnnotationForm::Statement);
        assert_eq!(ann[0].site, "fn f");
    }

    #[test]
    fn stmt_directive_body_hash_tracks_the_statement() {
        let a = extract("int f() {\n// @aristo intent(\"x\")\nint y = 1;\nreturn y;\n}\n");
        let b = extract("int f() {\n// @aristo intent(\"x\")\nint y = 2;\nreturn y;\n}\n");
        assert_eq!(a.len(), 1);
        assert_ne!(
            a[0].body_hash, b[0].body_hash,
            "the covered statement changed"
        );
    }

    #[test]
    fn function_and_statement_directives_come_out_in_source_order() {
        let src = "\
// @aristo intent(\"function-level\", id = \"fn_level\")
int g(int n) {
    // @aristo intent(\"statement-level\", id = \"stmt_level\")
    int t = n;
    return t;
}
";
        let ann = extract(src);
        assert_eq!(ann.len(), 2);
        assert_eq!(ann[0].id.as_deref(), Some("fn_level"));
        assert_eq!(ann[1].id.as_deref(), Some("stmt_level"));
        assert!(ann[0].line < ann[1].line);
    }

    #[test]
    fn block_claims_use_parser_boundaries_and_the_opening_row() {
        let src = r#"char s[] = "/* @aristo intent(\"ignored\") */";
/* prose @aristo intent("also ignored") */
/* @aristo intent("block",
                  verify="neural") */
// @aristo assume("ordinary")
int f(void) {
    /* @aristo intent("statement") */ return 3;
}"#;
        let rows = extract(src);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].line, 3);
        assert_eq!(rows[0].site, "fn f");
        assert_eq!(rows[0].body_hash, rows[1].body_hash);
        assert_eq!(rows[2].body_hash, crate::hash::body_hash("return 3;"));
        for invalid in [
            "/* @aristo intent(\"broken\")",
            "/* @aristo intent( */",
            "/* @aristo intent(\"broken\") */\n",
        ] {
            let err = extract_from_c_source(&format!("{invalid}\nint f(void) {{}}")).unwrap_err();
            assert!(err.to_string().contains("line 1"), "{err}");
        }
    }

    #[test]
    fn block_comments_in_macros_and_after_code_do_not_move_to_the_next_function() {
        for (line,src) in [
            (2, "#define X(x) \\\n    /* @aristo intent(\"no\") */ \\\n    (x)\nint f(void) { return X(1); }"),
            (1, "int a(void) {} /* @aristo intent(\"a\") */\nint b(void) {}"),
        ] {
            let err=extract_from_c_source(src).unwrap_err();
            assert!(err.to_string().contains(&format!("line {line}:")), "{err}");
        }
    }

    // ─── inspect directives (I-2): codegen input, separate from the index ──

    fn inspect(s: &str) -> Vec<CInspectDirective> {
        extract_c_inspect_directives(s).expect("test source must parse as C")
    }

    #[test]
    fn extracts_clone_inspect_on_typedef_struct() {
        let src = "\
// @aristo inspect(field = \"next_seqno\", ret = \"uint64_t\")
typedef struct {
    int fd;
    unsigned long next_seqno;
} Db;
";
        let d = inspect(src);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].type_name, "Db");
        assert_eq!(d[0].field, "next_seqno");
        assert_eq!(d[0].ret, "uint64_t");
        assert_eq!(d[0].with, None); // clone mode
        assert_eq!(d[0].accessor_name(), "aristo_inspect_Db_next_seqno");
    }

    #[test]
    fn extracts_projection_inspect_with_and_name() {
        let src = "\
// @aristo inspect(field = \"keydir\", ret = \"size_t\", with = \"keydir_live_count\", name = \"live_keys\")
struct Db { int keydir; };
";
        let d = inspect(src);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].with.as_deref(), Some("keydir_live_count"));
        assert_eq!(d[0].name.as_deref(), Some("live_keys"));
        // name overrides the suffix
        assert_eq!(d[0].accessor_name(), "aristo_inspect_Db_live_keys");
    }

    #[test]
    fn multiple_inspects_stack_and_keep_source_order() {
        let src = "\
// @aristo inspect(field = \"a\", ret = \"int\")
// @aristo inspect(field = \"b\", ret = \"long\")
struct S { int a; long b; };
";
        let d = inspect(src);
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].field, "a");
        assert_eq!(d[1].field, "b");
        assert!(d[0].line < d[1].line);
    }

    #[test]
    fn inspect_attaches_across_an_interleaved_intent() {
        // An intent directive between/around inspects must NOT break the block.
        let src = "\
// @aristo intent(\"the store handle; single-writer\", id = \"db_handle\")
// @aristo inspect(field = \"next_seqno\", ret = \"uint64_t\")
typedef struct { unsigned long next_seqno; } Db;
";
        let d = inspect(src);
        assert_eq!(d.len(), 1, "inspect after an intent still attaches");
        assert_eq!(d[0].accessor_name(), "aristo_inspect_Db_next_seqno");
        // And the intent still reaches the index via the other pass.
        let ann = extract(src);
        assert_eq!(ann.len(), 1);
        assert_eq!(ann[0].id.as_deref(), Some("db_handle"));
    }

    #[test]
    fn blank_line_detaches_inspect_from_the_struct() {
        let src = "\
// @aristo inspect(field = \"a\", ret = \"int\")

struct S { int a; };
";
        assert!(inspect(src).is_empty());
    }

    #[test]
    fn plain_comment_breaks_the_inspect_block() {
        let src = "\
// @aristo inspect(field = \"a\", ret = \"int\")
// an ordinary comment
struct S { int a; };
";
        assert!(inspect(src).is_empty());
    }

    #[test]
    fn inspect_missing_required_ret_is_a_hard_error() {
        // No `ret` — a recognized inspect directive with bad args is a loud
        // error (F1), never a silent drop: gen-c is the only validator.
        let src = "\
// @aristo inspect(field = \"a\")
struct S { int a; };
";
        let err = extract_c_inspect_directives(src).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("line 1"), "error must name the line: {msg}");
        assert!(
            msg.contains("ret"),
            "error must name the missing arg: {msg}"
        );
    }

    #[test]
    fn inspect_unknown_arg_is_a_hard_error() {
        let src = "\
// @aristo inspect(field = \"a\", ret = \"int\", bogus = \"x\")
struct S { int a; };
";
        assert!(extract_c_inspect_directives(src).is_err());
    }

    #[test]
    fn inspect_unknown_field_is_a_hard_error() {
        // F2: the struct doesn't declare `nope` — rejected, pointing at the
        // directive line and the type.
        let src = "\
// @aristo inspect(field = \"nope\", ret = \"int\")
struct S { int a; long b; };
";
        let err = extract_c_inspect_directives(src).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("nope") && msg.contains('S'), "got: {msg}");
    }

    #[test]
    fn inspect_valid_field_passes_field_check() {
        let src = "\
// @aristo inspect(field = \"b\", ret = \"long\")
struct S { int a; long b; };
";
        let d = inspect(src);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].field, "b");
    }

    #[test]
    fn inspect_field_check_is_conservative_on_pointer_fields() {
        // A pointer field must still be recognized as declared (no false reject).
        let src = "\
// @aristo inspect(field = \"buf\", ret = \"const char *\")
struct S { char *buf; unsigned long len; };
";
        let d = inspect(src);
        assert_eq!(d.len(), 1, "pointer field must be recognized as declared");
    }

    #[test]
    fn inspect_directives_do_not_leak_into_the_index() {
        // The index walk (intent/assume) must ignore inspect directives.
        let src = "\
// @aristo inspect(field = \"a\", ret = \"int\")
struct S { int a; };
";
        assert!(
            extract(src).is_empty(),
            "inspect is not an index annotation"
        );
    }

    #[test]
    fn inspectfoo_is_not_an_inspect_directive() {
        // Keyword-boundary guard: `inspectfoo(...)` is not `inspect`.
        assert!(parse_inspect_directive("// @aristo inspectfoo(x = \"1\")").is_none());
    }

    // ─── expose directives (I-4): TU-local function prototypes ────────────

    fn expose(s: &str) -> Vec<CExposeDirective> {
        extract_c_expose_directives(s).expect("test source must parse as C")
    }

    #[test]
    fn exposes_a_tu_local_function_verbatim_signature() {
        let src = "\
// @aristo expose
ARISTO_TU_LOCAL int recover_replay(Db *db) { return 0; }
";
        let d = expose(src);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].name, "recover_replay");
        // Verbatim signature keeps the macro prefix (expands to nothing on).
        assert_eq!(d[0].signature, "ARISTO_TU_LOCAL int recover_replay(Db *db)");
    }

    #[test]
    fn exposes_a_plain_static_function() {
        let src = "\
// @aristo expose
static long tally(const char *buf, int n) { return 0; }
";
        let d = expose(src);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].signature, "static long tally(const char *buf, int n)");
    }

    #[test]
    fn expose_forwarder_form_is_a_hard_error() {
        // The `as=` forwarder is documented-but-unbuilt: reject loudly.
        let src = "\
// @aristo expose(as = \"recover_for_test\")
ARISTO_TU_LOCAL int recover_replay(Db *db) { return 0; }
";
        let err = extract_c_expose_directives(src).unwrap_err();
        assert!(err.to_string().contains("forwarder"), "got: {err}");
    }

    #[test]
    fn expose_without_a_function_below_is_dropped() {
        let src = "\
// @aristo expose

int detached(void) { return 0; }
";
        assert!(expose(src).is_empty());
    }

    #[test]
    fn expose_ignores_inspect_and_index_directives() {
        // Only expose directives produce expose records.
        let src = "\
// @aristo intent(\"does a thing\", id = \"x\")
int f(void) { return 0; }
// @aristo inspect(field = \"a\", ret = \"int\")
struct S { int a; };
";
        assert!(expose(src).is_empty());
    }
}
