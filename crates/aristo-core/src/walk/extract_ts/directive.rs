//! Only parser-confirmed line comments can start or continue a directive.
//! Keep C's argument parser, including the leading site selector, but
//! surface its errors: there is no TS macro expansion to diagnose them.

use proc_macro2::{TokenStream, TokenTree};
use tree_sitter::Node;

use super::{error, text, DIRECTIVE_MARKER};
use crate::index::AnnotationKind;
use crate::walk::extract::{AnnotationArgs, ExtractError};
use crate::walk::extract_c::{strip_keyword, CArgs};

pub(super) struct Directive<N> {
    pub kind: AnnotationKind,
    pub site: Option<String>,
    pub args: AnnotationArgs,
    pub line: usize,
    pub last: N,
}

// A trailing line comment may be inside the preceding statement. Climb
// only past nodes that end here; a closing brace is a sibling, not trivia.
fn following(node: Node) -> Option<Node> {
    std::iter::successors(Some(node), Node::parent).find_map(|n| n.next_sibling())
}

fn comment<'s>(node: Node, source: &'s str) -> Option<&'s str> {
    (node.kind() == "comment").then_some(())?;
    Some(text(node, source)?.strip_prefix("//")?.trim_start())
}

/// The annotation a comment's text opens, and the text after its keyword.
fn opening(text: &str) -> Option<(AnnotationKind, &'static str, &str)> {
    let rest = text.strip_prefix(DIRECTIVE_MARKER)?.trim_start();
    [
        (AnnotationKind::Intent, "intent"),
        (AnnotationKind::Assume, "assume"),
    ]
    .into_iter()
    .find_map(|(kind, keyword)| Some((kind, keyword, strip_keyword(rest, keyword)?)))
}

/// One-based lines where a `//` comment would open a directive, going by
/// the text alone. Only a parse can say which of them are comments, or
/// whether a slash before the `//` closes a block comment or a regex. So a
/// longer run of slashes counts too, unless it opens its line as `///` does.
pub(super) fn spelled(source: &str) -> impl Iterator<Item = usize> + '_ {
    source.lines().enumerate().filter_map(|(row, line)| {
        line.match_indices(DIRECTIVE_MARKER)
            .any(|(at, _)| {
                let before = line[..at].trim_end();
                let head = before.trim_end_matches('/');
                // ECMAScript reads a byte-order mark as whitespace.
                let opens_line = head.chars().all(|c| c.is_whitespace() || c == '\u{feff}');
                let slashes = before.len() - head.len();
                (slashes == 2 || (slashes > 2 && !opens_line)) && opening(&line[at..]).is_some()
            })
            .then_some(row + 1)
    })
}

pub(super) fn parse<'t>(
    first: Node<'t>,
    source: &str,
) -> Result<Option<Directive<Node<'t>>>, ExtractError> {
    let Some(text) = comment(first, source) else {
        return Ok(None);
    };
    let directive = parse_with(first, first.start_position().row + 1, text, |last| {
        let next =
            following(last).filter(|n| n.start_position().row == last.end_position().row + 1)?;
        Some((next, comment(next, source)?))
    })?;
    if let Some(d) = &directive {
        if d.site.is_none() && !crate::walk::starts_line(source, first.start_byte()) {
            return Err(error(
                d.line,
                "trailing @aristo directive needs an explicit site",
            ));
        }
    }
    Ok(directive)
}

#[aristo::intent(
    "Parentheses inside claim text never close a directive. A continuation \
     changes the last line used for attachment, not the line recorded in \
     the index or reported on a parse error.",
    verify = "test",
    id = "ts_continuation_keeps_directive_line"
)]
pub(super) fn parse_with<'s, N: Copy>(
    first: N,
    line: usize,
    text: &str,
    next_line: impl Fn(N) -> Option<(N, &'s str)>,
) -> Result<Option<Directive<N>>, ExtractError> {
    let Some((kind, keyword, args)) = opening(text) else {
        return Ok(None); // foreign directive, not an annotation
    };
    let mut args = args.trim_start().to_owned();
    if !args.starts_with('(') {
        return Err(error(line, format!("expected @aristo {keyword}(...)")));
    }
    let mut last = first;
    loop {
        // Let the Rust lexer recognize a balanced argument list. Counting
        // parentheses by hand misreads quoted delimiters and raw strings.
        if args.trim_end().ends_with(')') {
            if let Ok(tokens) = args.parse::<TokenStream>() {
                let mut iter = tokens.into_iter();
                let Some(TokenTree::Group(group)) = iter.next() else {
                    return Err(error(line, "invalid directive arguments"));
                };
                if iter.next().is_some() {
                    return Err(error(line, "unexpected tokens after argument list"));
                }
                let mut tokens = group.stream();
                if too_complex(tokens.clone()) {
                    return Err(error(line, "annotation arguments too deeply nested"));
                }
                // A physical newline terminates a Rust // comment. Fold
                // continuations inside literals only after lexing comments.
                if args.contains('\n') {
                    tokens = tokens
                        .to_string()
                        .replace('\n', " ")
                        .parse()
                        .map_err(|_| error(line, "invalid continued arguments"))?;
                }

                let CArgs { site, args } = syn::parse2(tokens).map_err(|e| error(line, e))?;
                return Ok(Some(Directive {
                    kind,
                    site,
                    args,
                    line,
                    last,
                }));
            }
        }
        let Some((next, more)) = next_line(last) else {
            return Err(error(
                line,
                format!("unclosed @aristo {keyword} argument list"),
            ));
        };
        if opening(more).is_some() {
            return Err(error(
                line,
                format!("unclosed @aristo {keyword} argument list"),
            ));
        }
        args.push('\n');

        args.push_str(more);
        last = next;
    }
}

// The lexer is iterative, but syn recursively parses arbitrary expressions
// after 'verify ='. Bound recursion before entering it. Long text literals
// and flat parent lists do not consume the nesting budget.
fn too_complex(tokens: TokenStream) -> bool {
    let mut pending = vec![tokens];
    let mut budget = 64;
    while let Some(tokens) = pending.pop() {
        for token in tokens {
            match token {
                TokenTree::Group(group) => pending.push(group.stream()),
                TokenTree::Punct(p) if p.as_char() == ',' => continue,
                TokenTree::Literal(_) => continue,
                _ => {}
            }
            if budget == 0 {
                return true;
            }
            budget -= 1;
        }
    }
    false
}

impl<'t> Directive<Node<'t>> {
    #[aristo::intent(
        "Comments and decorators preserve adjacency, but a blank line \
         anywhere between a directive and the declaration detaches it, \
         including after a decorator.",
        verify = "test",
        id = "ts_blank_lines_detach_across_decorators"
    )]
    pub fn adjacent(&self) -> Result<Node<'t>, ExtractError> {
        let blank = || {
            let kind = match self.kind {
                AnnotationKind::Intent => "intent",
                AnnotationKind::Assume => "assume",
            };
            error(
                self.line,
                format!("detached @aristo {kind} directive (blank line before target)"),
            )
        };
        let mut prev = self.last;
        while let Some(next) = following(prev) {
            if next.start_position().row > prev.end_position().row + 1 {
                return Err(blank());
            }
            if matches!(next.kind(), "comment" | "decorator") {
                prev = next;
                continue;
            }
            if next.is_missing() || next.is_error() {
                // A recovered node can only be resolved by the validated fallback.
                return Ok(next);
            }
            if !next.is_named() {
                break;
            }
            // Decorators are siblings of methods, but *children* of class
            // declarations, decorated exports and public fields.
            let mut cursor = next.walk();
            for child in next.children(&mut cursor) {
                if child.start_position().row > prev.end_position().row + 1 {
                    return Err(blank());
                }
                if !matches!(child.kind(), "comment" | "decorator") {
                    break;
                }
                prev = child;
            }
            return Ok(next);
        }
        Err(error(self.line, "no adjacent @aristo target"))
    }
}
