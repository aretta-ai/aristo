//! Index syntax by the start of each attachable node, not by containment:
//! a comment before a closing delimiter must not bind outside the block.
use super::super::names;
use super::{error, slice, whitespace, ExtractError};
use crate::index::CoveredRegion::{self, Function};
use crate::walk::extract::AnnotationForm;
use oxc_ast::ast::Comment;
use oxc_span::Span;
use std::collections::HashMap;

#[derive(Clone, PartialEq)]
pub(super) struct Target {
    pub site: String,
    pub form: AnnotationForm,
    pub region: CoveredRegion,
    pub body: Span,
}

#[derive(Default)]
pub(super) struct Index<'s> {
    pub source: &'s str,
    pub comments: &'s [Comment],
    templates: Vec<Span>,
    decorators: HashMap<u32, u32>,
    adjacent: HashMap<u32, Target>,
    names: names::Index<Target>,
    owners: HashMap<u32, String>,
    owner: Option<String>,
    blocks: usize,
}

impl<'s> Index<'s> {
    pub fn new(source: &'s str, comments: &'s [Comment]) -> Self {
        Self {
            source,
            comments,
            ..Self::default()
        }
    }

    pub fn in_template(&self, span: Span) -> bool {
        let i = self.templates.partition_point(|t| t.end <= span.start);
        self.templates.get(i).is_some_and(|t| t.start <= span.start)
    }

    pub fn named(&self, name: &str, line: usize) -> Result<&Target, ExtractError> {
        names::lookup(&self.names, name, line)
    }

    #[aristo::intent(
        "An intervening blank line detaches a recovered directive even \
         between decorators. Only trivia can separate it from a target.",
        verify = "test",
        id = "ts_fallback_adjacency_checks_every_gap"
    )]
    pub fn adjacent(&self, mut pos: u32, line: usize) -> Result<&Target, ExtractError> {
        let mut decorated = None;
        loop {
            let rest = &self.source[pos as usize..];
            let ws = rest.len() - rest.trim_start_matches(whitespace).len();
            if rest[..ws].matches('\n').count() > 1 {
                return Err(error(
                    line,
                    "detached @aristo directive (blank line before target)",
                ));
            }
            pos += ws as u32;
            let i = self.comments.partition_point(|c| c.span.start < pos);
            if let Some(c) = self.comments.get(i).filter(|c| c.span.start == pos) {
                pos = c.span.end;
            } else if let Some(end) = self.decorators.get(&pos) {
                decorated = decorated.or_else(|| self.adjacent.get(&pos));
                pos = *end;
            } else {
                return decorated
                    .or_else(|| self.adjacent.get(&pos))
                    .ok_or_else(|| error(line, "no adjacent @aristo target"));
            }
        }
    }

    fn item(&mut self, start: u32, site: String, region: CoveredRegion, body: Span) {
        if region == Function {
            self.owners.insert(body.start, site.clone());
        }
        let target = Target {
            site,
            region,
            body,
            form: AnnotationForm::Attribute,
        };
        let local = self.owner.is_some() || self.blocks > 0;
        if let Some((_, name)) = target.site.split_once(' ') {
            names::record(&mut self.names, name.to_owned(), local, target.clone());
        }
        self.adjacent.insert(start, target);
    }
}

#[test]
fn trivia_preserves_the_target() {
    let mut index = Index::new("\n f()", &[]);
    let span = Span::new(2, 5);
    index.item(2, "fn f".into(), Function, span);
    assert_eq!(index.adjacent(0, 1).unwrap().body, span);
    assert_eq!(index.named("f", 1).unwrap().site, "fn f");
    assert!(!index.in_template(span));
    assert_eq!(slice(index.source, span), Some("f()"));
}
