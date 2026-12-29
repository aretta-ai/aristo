//! Tree-sitter can reject valid modern syntax, including import types,
//! variance annotations and instantiation expressions. On a failed target
//! use a single independent parse, never a splice of two recovery trees.

mod sites;

use super::{directive, error, Annotations, ExtractError, TsDialect};
use oxc_allocator::Allocator;
use oxc_ast::ast::{Comment, Program};
use oxc_ast_visit::Visit;
use oxc_parser::Parser;
use oxc_span::{GetSpan, SourceType, Span};
use tree_sitter::Node;

// Both Oxc's parser and its visitor recurse. Fail closed before sending a
// pathological tree to them. Do not skip template interpolations here.
#[aristo::intent(
    "The recursive fallback refuses excessive nesting even when error \
     recovery flattens unmatched opening delimiters into siblings.",
    verify = "test",
    id = "ts_fallback_bounds_recovered_nesting"
)]
pub(super) fn bounded(root: Node) -> bool {
    const MAX_DEPTH: u32 = 128;
    let mut cursor = root.walk();
    let mut depth = 0_u32;
    loop {
        let node = cursor.node();
        // An unterminated generic (A<A<...) or unary chain can also
        // collapse to a flat sequence of tokens under a single ERROR.
        if node.is_error()
            && node.child_count() > MAX_DEPTH as usize
            && node
                .children(&mut node.walk())
                .filter(|child| child.child_count() == 0)
                .nth(MAX_DEPTH as usize)
                .is_some()
        {
            return false;
        }
        match node.kind() {
            "(" | "[" | "{" | "${" => depth += 1,
            ")" | "]" | "}" => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth > MAX_DEPTH || cursor.depth() > MAX_DEPTH {
            return false;
        }
        if !cursor.goto_first_child() {
            while !cursor.goto_next_sibling() {
                if !cursor.goto_parent() {
                    return true;
                }
            }
        }
    }
}

#[aristo::intent(
    "A retry must be triggered by an error in or enclosing the target. \
     Its clean result cannot discard the directive that triggered it.",
    verify = "test",
    id = "ts_fallback_retains_trigger"
)]
pub(super) fn extract(
    root: Node,
    failed: Node,
    source: &str,
    dialect: TsDialect,
    line: usize,
) -> Option<Result<Annotations, ExtractError>> {
    if !failed.has_error()
        && !std::iter::successors(Some(failed), Node::parent).any(|n| n.is_error())
    {
        return None;
    }
    let result = resolve(root, source, dialect)?;
    // A recovered tree can even have the wrong comment stream. Never
    // report success by silently losing the claim that triggered the retry.
    if matches!(&result, Ok(found) if !found.rows.iter().any(|a| a.line == line)) {
        return None;
    }
    Some(result)
}

pub(super) fn resolve(
    root: Node,
    source: &str,
    dialect: TsDialect,
) -> Option<Result<Annotations, ExtractError>> {
    if !bounded(root) {
        return None;
    }
    // Oxc parses and walks recursively; callers can have much smaller
    // stacks than the CLI. A refused spawn or a parser panic fails closed.
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(16 * 1024 * 1024)
            .spawn_scoped(scope, || parse(source, dialect))
            .ok()?
            .join()
            .ok()?
    })
}

#[aristo::intent(
    "Only a diagnostic-free parse of the original file can replace a rejected \
     target. Comments and body ranges must then come from that same parse.",
    verify = "test",
    id = "ts_fallback_requires_clean_parse"
)]
fn parse(source: &str, dialect: TsDialect) -> Option<Result<Annotations, ExtractError>> {
    let source_type = match dialect {
        TsDialect::TypeScript => SourceType::ts(),
        TsDialect::Tsx => SourceType::tsx(),
    };
    let arena = Allocator::default();
    let parsed = Parser::new(&arena, source, source_type).parse();
    if parsed.panicked || !parsed.errors.is_empty() || !read_to_end(&parsed.program) {
        return None;
    }
    let mut index = sites::Index::new(source, &parsed.program.comments);
    index.visit_program(&parsed.program);
    Some(annotations(index))
}

// Oxc 0.96 gives Program the entire input span even if parsing stopped
// without a diagnostic (e.g. `let v: typeof ?;`). Work back from EOF
// over only the comments it recorded and the whitespace between them.
fn read_to_end(program: &Program<'_>) -> bool {
    let last = program
        .body
        .last()
        .map(GetSpan::span)
        .or_else(|| program.directives.last().map(|d| d.span))
        .or_else(|| program.hashbang.as_ref().map(|h| h.span))
        .map_or(0, |span| span.end as usize);
    // Oxc also skips a zero-width space, which Rust does not call whitespace.
    let only_space = |start: usize, end: usize| {
        program
            .source_text
            .get(start..end)
            .is_some_and(|s| s.chars().all(|c| whitespace(c) || c == '\u{200b}'))
    };
    let mut end = program.source_text.len();
    for comment in program.comments.iter().rev() {
        let start = comment.span.start as usize;
        if start < last {
            break;
        }
        if !only_space(comment.span.end as usize, end) {
            return false;
        }
        end = start;
    }
    only_space(last, end)
}

// ECMAScript permits a byte-order mark between tokens, not just at byte 0.
fn whitespace(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

fn slice(source: &str, span: Span) -> Option<&str> {
    source.get(span.start as usize..span.end as usize)
}

fn annotations(index: sites::Index<'_>) -> Result<Annotations, ExtractError> {
    let source = index.source;
    let comments = index.comments;
    let mut found = Annotations::default();
    let mut consumed = 0;
    let mut line = 1;
    let mut cursor = 0;
    let text = |c: &Comment| Some(slice(source, c.span)?.strip_prefix("//")?.trim_start());
    for (i, comment) in comments.iter().enumerate() {
        let start = comment.span.start as usize;
        if i < consumed || !comment.is_line() || index.in_template(comment.span) {
            continue;
        }
        let Some(first) = text(comment).filter(|s| s.starts_with("@aristo")) else {
            continue;
        };
        let gap = source
            .get(cursor..start)
            .ok_or_else(|| error(line, "invalid comment range"))?;
        line += gap.matches('\n').count();
        cursor = start;
        let Some(d) = directive::parse_with(i, line, first, |last| {
            let next = comments.get(last + 1)?;
            let gap = source.get(comments[last].span.end as usize..next.span.start as usize)?;
            (gap.trim_matches(whitespace).is_empty() && gap.matches('\n').count() == 1)
                .then_some(())?;
            Some((last + 1, text(next)?))
        })
        .map_err(ExtractError::TsParse)?
        else {
            continue;
        };
        if d.site.is_none() && !crate::walk::starts_line(source, start) {
            return Err(error(
                line,
                "trailing @aristo directive needs an explicit site",
            ));
        }
        consumed = d.last + 1;
        let target = match &d.site {
            Some(name) => index.named(name, line)?,
            None => index.adjacent(comments[d.last].span.end, line)?,
        };
        let body = slice(source, target.body)
            .ok_or_else(|| error(line, "invalid @aristo target range"))?;
        found.push(d, target.form, &target.site, target.region, body);
    }
    Ok(found)
}

#[test]
fn fallback_rejects_unread_tokens() {
    // Even a single unread semicolon is not trivia. Nor may we skip a
    // comment absent from Oxc's comment stream: it could be a directive.
    for tail in [";", "\n// @aristo intent(\"kept\")\nfunction kept() {}"] {
        let source = format!("let v: typeof ?{tail}");
        assert!(
            parse(&source, TsDialect::TypeScript).is_none(),
            "{source:?}"
        );
    }
}

#[test]
fn fallback_accepts_trailing_trivia() {
    for (ext, src) in [
        (
            "ts",
            "\u{feff}// @aristo intent(\"kept\")\nfunction kept() {}",
        ),
        (
            "js",
            "#!/usr/bin/env node\n// @aristo intent(\"kept\")\nfunction kept() {}",
        ),
        (
            "tsx",
            "// @aristo intent(\"kept\")\nconst View = () => <b/>;",
        ),
    ] {
        let dialect = TsDialect::for_extension(ext).unwrap();
        for tail in [
            "// last  ",
            " /* one */\r\n// two\n\n",
            "\n\n",
            "\u{feff}",
            "\u{200b}",
        ] {
            let source = format!("{src}{tail}");
            let found = parse(&source, dialect).unwrap().unwrap();
            assert_eq!(found.rows.len(), 1, "{source:?}");
        }
    }
    for src in [
        "",
        "/* only */\n",
        "'use strict'; // end",
        "#!/usr/bin/env node",
        "#!/usr/bin/env node\n// header\n",
    ] {
        assert!(
            matches!(parse(src, TsDialect::TypeScript), Some(Ok(_))),
            "{src:?}"
        );
    }
}

#[test]
fn recoverable_diagnostic_does_not_replace_the_primary_tree() {
    // A top-level return is recoverable in Oxc, but not diagnostic-free.
    let src = "return 1;\n// @aristo intent(\"kept\")\nfunction kept() {}";
    let dialect = TsDialect::TypeScript;
    assert!(parse(src, dialect).is_none());
    let found = super::extract_from_ts_source(src, dialect).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].site, "fn kept");
}

// Bypass the scoped thread's panic-to-failure conversion in this test.
// Even a truncated multibyte token must not make Oxc offsets unsafe.
#[test]
fn forced_parser_handles_truncation_at_every_byte() {
    let src = concat!(
        "// @aristo intent(\"类型\")\r\n",
        "type T = import('🦀').Y<string>;\r\n",
        "class Ω {\r\n",
        "  // @aristo intent(\"field\")\r\n",
        "  [ /*雪*/ '🔑' /* 🧊 */ ] = 'λ' /* end */ ;\r\n",
        "}",
    );
    for end in 0..src.len() {
        let prefix = String::from_utf8_lossy(&src.as_bytes()[..end]);
        let _ = parse(&prefix, TsDialect::TypeScript);
    }
    let forced = parse(src, TsDialect::TypeScript).unwrap().unwrap();
    assert_eq!(
        forced.bodies,
        ["import('🦀').Y<string>", "[ /*雪*/ '🔑' /* 🧊 */ ] = 'λ'"]
    );
    assert_eq!(
        super::parity::compare(src, TsDialect::TypeScript).unwrap(),
        forced.rows
    );
}
