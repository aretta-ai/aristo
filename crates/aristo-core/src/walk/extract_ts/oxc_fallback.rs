//! Tree-sitter can reject valid modern syntax, including import types,
//! variance annotations and instantiation expressions. On a failed target
//! use a single independent parse, never a splice of two recovery trees.

mod sites;

use super::{error, ExtractError};
use oxc_span::Span;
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

// ECMAScript permits a byte-order mark between tokens, not just at byte 0.
fn whitespace(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

fn slice(source: &str, span: Span) -> Option<&str> {
    source.get(span.start as usize..span.end as usize)
}
