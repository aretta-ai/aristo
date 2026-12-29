//! Only parser-confirmed comments can start or continue a directive.
//! Parse the leading site selector separately from the Rust arguments.
//! Each front-end wraps diagnostics with the source language.

use proc_macro2::{TokenStream, TokenTree};
use tree_sitter::Node;

use crate::index::AnnotationKind;
use crate::walk::extract::{AnnotationArgs, ExtractedAnnotation};

pub(super) const DIRECTIVE_MARKER: &str = "@aristo";

fn error(line: usize, reason: impl std::fmt::Display) -> String {
    format!("line {line}: {reason}")
}

/// Open descent through statement and expression contexts without recursion
/// on the Rust stack. Even interpolation inside a template is out of scope.
pub(super) fn nodes(root: Node) -> impl Iterator<Item = Node> {
    let mut cursor = root.walk();
    let mut done = false;
    std::iter::from_fn(move || {
        if done {
            return None;
        }
        let node = cursor.node();
        if matches!(
            node.kind(),
            "template_string" | "string" | "regex" | "jsx_text"
        ) || !cursor.goto_first_child()
        {
            while !cursor.goto_next_sibling() {
                if !cursor.goto_parent() {
                    done = true;
                    break;
                }
            }
        }
        Some(node)
    })
}

#[aristo::intent(
    "A trailing comment outside the final token never affects the body \
     hash, even when the parser includes it in a block's byte range. \
     Comments between the body's tokens remain verbatim.",
    verify = "test",
    id = "ts_body_ends_at_last_code_token"
)]
pub(super) fn code_end(mut node: Node) -> Option<usize> {
    while let Some(last) = node.child_count().checked_sub(1) {
        node = node.child(last)?;
        while node.kind() == "comment" {
            node = node.prev_sibling()?;
        }
    }
    Some(node.end_byte())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Style {
    Slash,
    Hash,
    C,
}

pub(super) fn directives<'s, 't: 's>(
    root: Node<'t>,
    source: &'s str,
    style: Style,
) -> impl Iterator<Item = Result<Directive<Node<'t>>, String>> + 's {
    let mut consumed = 0;
    nodes(root).filter_map(move |n| {
        if n.kind() != "comment" || n.start_byte() < consumed {
            return None;
        }
        let result = parse(n, source, style).transpose()?;
        if let Ok(d) = &result {
            consumed = d.last.end_byte();
        }
        Some(result)
    })
}

pub(super) fn hidden(
    root: Node,
    source: &str,
    rows: &[ExtractedAnnotation],
    style: Style,
) -> Option<usize> {
    if !root.has_error() {
        return None;
    }
    // Rows are always in directive order.
    spelled(root, source, style).find(|line| rows.binary_search_by_key(line, |a| a.line).is_err())
}

pub(super) struct Directive<N> {
    pub kind: AnnotationKind,
    pub site: Option<String>,
    pub args: AnnotationArgs,
    pub line: usize,
    pub first: N,
    pub last: N,
}

// A trailing line comment may be inside the preceding statement. Climb
// only past nodes that end here; a closing brace is a sibling, not trivia.
fn following(node: Node) -> Option<Node> {
    std::iter::successors(Some(node), Node::parent).find_map(|n| n.next_sibling())
}

fn comment<'s>(node: Node, source: &'s str, style: Style) -> Option<&'s str> {
    (node.kind() == "comment").then_some(())?;
    Some(
        source
            .get(node.byte_range())?
            .strip_prefix(match style {
                Style::Slash | Style::C => "//",
                Style::Hash => "#",
            })?
            .trim_start(),
    )
}

/// Parse the optional explicit target before handing the claim to Rust.
#[aristo::intent(
    "Only a comment directive can select a target by name. The selector \
     must precede the claim text and is never part of the Rust macro grammar.",
    verify = "neural",
    id = "c_site_selector_stays_out_of_shared_grammar"
)]
struct DirectiveArgs {
    site: Option<String>,
    args: AnnotationArgs,
}

impl syn::parse::Parse for DirectiveArgs {
    fn parse(input: syn::parse::ParseStream) -> syn::Result<Self> {
        let mut site = None;
        // A leading `site = "..."` is the only ident-first form: the shared
        // grammar always starts with the positional text string literal, so an
        // identifier in first position can only be a directive key.
        if input.peek(syn::Ident) && input.peek2(syn::Token![=]) {
            let ident: syn::Ident = input.fork().parse()?;
            if ident == "site" {
                input.parse::<syn::Ident>()?;
                input.parse::<syn::Token![=]>()?;
                let lit: syn::LitStr = input.parse()?;
                site = Some(lit.value());
                input.parse::<syn::Token![,]>()?;
            }
        }
        let args: AnnotationArgs = input.parse()?;
        Ok(DirectiveArgs { site, args })
    }
}

/// Strip a directive keyword only at a real word boundary: `strip_keyword("inspect(…", "inspect")`
/// succeeds, but `strip_keyword("inspected…", "inspect")` returns `None` — an
/// `inspect`-prefixed longer identifier is not the `inspect` keyword.
pub(super) fn strip_keyword<'a>(s: &'a str, kw: &str) -> Option<&'a str> {
    let rest = s.strip_prefix(kw)?;
    match rest.chars().next() {
        Some(c) if c.is_alphanumeric() || c == '_' => None,
        _ => Some(rest),
    }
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

/// A recovery elsewhere in a file must not turn a literal's example
/// annotation into a missing claim. Inspect the token at this exact marker.
fn in_string(root: Node, row: usize, column: usize, style: Style) -> bool {
    let start = tree_sitter::Point::new(row, column);
    let end = tree_sitter::Point::new(row, column + DIRECTIVE_MARKER.len());
    let Some(token) = root.descendant_for_point_range(start, end) else {
        return false;
    };
    std::iter::successors(Some(token), Node::parent)
        .take_while(|n| !n.has_error() && n.kind() != "comment")
        .any(|n| {
            matches!(
                n.kind(),
                "raw_string_literal" | "string_literal" | "verbatim_string_literal"
            ) || (style == Style::Hash && n.kind() == "string")
                // C replacement lists are parsed separately for real comment
                // tokens, since the outer tree cannot see their literals.
                || (style == Style::C && n.kind() == "preproc_arg")
        })
}

/// One-based lines where a `//` comment would open a directive, going by
/// the text outside recognized literals. Only a parse can say which of them are comments, or
/// whether a slash before the `//` closes a block comment or a regex. So a
/// longer run of slashes counts too, unless it opens its line as `///` does.
fn spelled<'a>(root: Node<'a>, source: &'a str, style: Style) -> impl Iterator<Item = usize> + 'a {
    source.lines().enumerate().filter_map(move |(row, line)| {
        line.match_indices(DIRECTIVE_MARKER)
            .any(|(at, _)| {
                let before = line[..at].trim_end();
                if style == Style::Hash {
                    return before.ends_with('#')
                        && opening(&line[at..]).is_some()
                        && !in_string(root, row, at, style);
                }
                if style == Style::C && before.ends_with("/*") {
                    return opening(&line[at..]).is_some() && !in_string(root, row, at, style);
                }
                let head = before.trim_end_matches('/');
                // ECMAScript reads a byte-order mark as whitespace.
                let opens_line = head.chars().all(|c| c.is_whitespace() || c == '\u{feff}');
                let slashes = before.len() - head.len();
                (slashes == 2 || (slashes > 2 && !opens_line))
                    && opening(&line[at..]).is_some()
                    && !in_string(root, row, at, style)
            })
            .then_some(row + 1)
    })
}

pub(super) fn parse<'t>(
    first: Node<'t>,
    source: &str,
    style: Style,
) -> Result<Option<Directive<Node<'t>>>, String> {
    let block = (style == Style::C && first.kind() == "comment")
        .then(|| {
            source[first.byte_range()]
                .strip_prefix("/*")?
                .strip_suffix("*/")
        })
        .flatten();
    let Some(text) = block
        .map(str::trim)
        .or_else(|| comment(first, source, style))
    else {
        return Ok(None);
    };
    let directive = parse_with(first, first.start_position().row + 1, text, |last| {
        if block.is_some() {
            return None;
        }
        let next =
            following(last).filter(|n| n.start_position().row == last.end_position().row + 1)?;
        Some((next, comment(next, source, style)?))
    })?;
    if let Some(d) = &directive {
        // A block comment can be a child of the definition, outside
        // the opaque replacement token but still on its logical line.
        if style == Style::C
            && std::iter::successors(first.parent(), Node::parent)
                .any(|n| matches!(n.kind(), "preproc_def" | "preproc_function_def"))
        {
            return Err(error(d.line, "@aristo directive inside a macro definition"));
        }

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
) -> Result<Option<Directive<N>>, String> {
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

                let DirectiveArgs { site, args } =
                    syn::parse2(tokens).map_err(|e| error(line, e))?;
                return Ok(Some(Directive {
                    kind,
                    site,
                    args,
                    line,
                    first,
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
    pub fn adjacent(&self) -> Result<Node<'t>, String> {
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
                if !matches!(
                    child.kind(),
                    "comment"
                        | "decorator"
                        | "attribute_list"
                        | "attribute_declaration"
                        | "attribute_specifier"
                ) {
                    break;
                }
                prev = child;
            }
            return Ok(next);
        }
        Err(error(self.line, "no adjacent @aristo target"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn site_is_a_leading_comment_argument_not_a_rust_macro_field() {
        let selected = r#"site = "Queue.push", "pushes once""#;
        let parsed = parse_with(1, 1, &format!("@aristo intent({selected})"), |_| None)
            .unwrap()
            .unwrap();
        assert_eq!(parsed.site.as_deref(), Some("Queue.push"));
        assert!(syn::parse_str::<AnnotationArgs>(selected).is_err());
        assert!(parse_with(
            1,
            1,
            r#"@aristo intent("pushes once", site = "Queue.push")"#,
            |_| None
        )
        .is_err());
    }

    #[test]
    fn a_hash_comment_does_not_start_a_slash_directive() {
        let source = "# @aristo intent(\"hash\")\n// @aristo intent(\"slash\")";
        let mut parser = tree_sitter::Parser::new();
        parser
            .set_language(&tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())
            .unwrap();
        let tree = parser.parse(source, None).unwrap();
        let lines = |style| spelled(tree.root_node(), source, style).collect::<Vec<_>>();
        assert_eq!(lines(Style::Slash), [2]);
        assert_eq!(lines(Style::Hash), [1]);
    }

    #[test]
    fn comments_are_visited_once_in_order() {
        let source = "// @aristo intent(\"claim\",\n// id=\"foo\")\n// @aristo assume(\"check\")\nfunction f() {}";
        let mut parser = tree_sitter::Parser::new();
        parser
            .set_language(&tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())
            .unwrap();
        let tree = parser.parse(source, None).unwrap();
        let lines: Vec<_> = directives(tree.root_node(), source, Style::Slash)
            .map(|d| d.unwrap().line)
            .collect();
        assert_eq!(lines, [1, 3]);
    }

    #[test]
    fn malformed_directives_report_the_opening_line_before_language_context() {
        let error: String = parse_with(1, 7, "@aristo intent(\"claim\",", |_| None)
            .err()
            .unwrap();
        assert_eq!(error, "line 7: unclosed @aristo intent argument list");
    }
}
