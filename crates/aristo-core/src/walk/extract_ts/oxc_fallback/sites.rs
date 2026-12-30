//! Index syntax by the start of each attachable node, not by containment:
//! a comment before a closing delimiter must not bind outside the block.
use super::{error, slice, whitespace, ExtractError};
use crate::index::CoveredRegion::{self, Field, Function, ModuleInlineBody, Type};
use crate::walk::extract::AnnotationForm;
use crate::walk::names;
use oxc_ast::{ast::*, AstKind};
use oxc_ast_visit::{walk, Visit};
use oxc_span::{GetSpan, Span};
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
    classes: HashMap<u32, String>,
    owners: HashMap<u32, String>,
    owner: Option<String>,
    blocks: usize,
}

fn callable(expr: &Expression<'_>) -> Option<Span> {
    match expr {
        Expression::ArrowFunctionExpression(a) => Some(a.body.span),
        Expression::FunctionExpression(f) => Some(f.body.as_ref()?.span),
        _ => None,
    }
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
        names::lookup(&self.names, name, line).map_err(ExtractError::TsParse)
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

    // Use the original spelling, not the compiler's decoded identifier.
    fn label(&self, span: Span) -> &'s str {
        super::super::targets::unquote(slice(self.source, span).unwrap_or_default())
    }

    fn statement(&mut self, body: Span) {
        let site = self.owner.clone().unwrap_or_else(|| "stmt".to_owned());
        self.adjacent.insert(
            body.start,
            Target {
                site,
                body,
                region: CoveredRegion::Statement,
                form: AnnotationForm::Statement,
            },
        );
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

    fn declaration(
        &mut self,
        statement: &Statement<'_>,
        implementation: &mut Option<(String, Span)>,
    ) {
        let span = statement.span();
        let start = span.start;
        let decl = match statement {
            Statement::ExportNamedDeclaration(e) => e.declaration.as_ref(),
            _ => statement.as_declaration(),
        };
        let default = match statement {
            Statement::ExportDefaultDeclaration(e) => Some(&e.declaration),
            _ => None,
        };
        use Declaration as D;
        use ExportDefaultDeclarationKind as E;
        let next = implementation.take();
        match (decl, default) {
            (Some(D::FunctionDeclaration(f)), _) | (_, Some(E::FunctionDeclaration(f))) => {
                let site = format!(
                    "fn {}",
                    f.id.as_ref().map_or("default", |id| self.label(id.span))
                );
                let body = f
                    .body
                    .as_ref()
                    .map(|b| b.span)
                    .or_else(|| next.filter(|(s, _)| s == &site).map(|(_, b)| b));
                *implementation = body.map(|b| (site.clone(), b));
                self.item(start, site, Function, body.unwrap_or(span));
            }
            (_, Some(E::ArrowFunctionExpression(a))) => {
                self.item(start, "fn default".into(), Function, a.body.span);
            }
            (Some(D::ClassDeclaration(c)), _) | (_, Some(E::ClassDeclaration(c))) => {
                let name = c.id.as_ref().map_or("default", |id| self.label(id.span));
                self.item(start, format!("class {name}"), Type, c.body.span);
            }
            (Some(D::TSInterfaceDeclaration(i)), _) | (_, Some(E::TSInterfaceDeclaration(i))) => {
                self.item(
                    start,
                    format!("interface {}", self.label(i.id.span)),
                    Type,
                    i.body.span,
                )
            }
            (Some(D::TSTypeAliasDeclaration(t)), _) => self.item(
                start,
                format!("type {}", self.label(t.id.span)),
                Type,
                t.type_annotation.span(),
            ),
            (Some(D::TSEnumDeclaration(e)), _) => {
                let name = self.label(e.id.span);
                self.item(start, format!("enum {name}"), Type, e.body.span);
                for m in &e.body.members {
                    let computed = matches!(
                        m.id,
                        TSEnumMemberName::ComputedString(_)
                            | TSEnumMemberName::ComputedTemplateString(_)
                    );
                    let key = self.key(&m.id, computed);
                    self.item(m.span.start, format!("field {name}.{key}"), Field, m.span);
                }
            }
            (Some(D::TSModuleDeclaration(m)), _) if m.kind != TSModuleDeclarationKind::Global => {
                let mut site = format!("mod {}", self.label(m.id.span()));
                let mut body = m.body.as_ref();
                while let Some(TSModuleDeclarationBody::TSModuleDeclaration(inner)) = body {
                    site.push('.');
                    site.push_str(self.label(inner.id.span()));
                    body = inner.body.as_ref();
                }
                if let Some(TSModuleDeclarationBody::TSModuleBlock(b)) = body {
                    self.item(start, site, ModuleInlineBody, b.span);
                }
            }
            (Some(D::VariableDeclaration(v)), _) => {
                for (i, d) in v.declarations.iter().enumerate() {
                    let Some(id) = d.id.get_binding_identifier() else {
                        continue;
                    };
                    // Oxc extends a binding identifier's span over its
                    // type annotation and definite assignment assertion.
                    let name = self
                        .label(id.span)
                        .split([':', '!', '?', '/'])
                        .next()
                        .unwrap_or(&id.name)
                        .trim_end_matches(whitespace);
                    let anchor = if i == 0 { start } else { d.span.start };
                    if let Some(body) = d.init.as_ref().and_then(callable) {
                        self.item(anchor, format!("fn {name}"), Function, body);
                    } else {
                        self.item(
                            anchor,
                            format!("const {name}"),
                            CoveredRegion::Statement,
                            span,
                        );
                    }
                    // Later declarations in a comma group have selectors
                    // but are not independent adjacent statements.
                    if i != 0 {
                        self.adjacent.remove(&anchor);
                    }
                    match &d.init {
                        Some(Expression::ClassExpression(c)) => {
                            self.classes.insert(c.span.start, name.to_string());
                        }
                        Some(Expression::ObjectExpression(o))
                            if v.kind == VariableDeclarationKind::Const =>
                        {
                            self.object(o, name);
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        if self.owner.is_some() || !self.adjacent.contains_key(&start) {
            self.statement(span);
        }
    }

    fn object(&mut self, o: &ObjectExpression<'_>, name: &str) {
        for prop in &o.properties {
            let ObjectPropertyKind::ObjectProperty(p) = prop else {
                continue;
            };
            if p.kind != PropertyKind::Init
                || !(p.method || matches!(p.value, Expression::ArrowFunctionExpression(_)))
            {
                continue;
            }
            if let Some(body) = callable(&p.value) {
                let key = self.key(&p.key, p.computed);
                self.item(p.span.start, format!("fn {name}.{key}"), Function, body);
            }
        }
    }

    fn code_end(&self, mut end: u32) -> u32 {
        loop {
            end = self.source[..end as usize]
                .trim_end_matches(whitespace)
                .len() as u32;
            let i = self.comments.partition_point(|c| c.span.end < end);
            let Some(c) = self.comments.get(i).filter(|c| c.span.end == end) else {
                return end;
            };
            end = c.span.start;
        }
    }

    #[aristo::intent(
        "A computed key's site includes both brackets and all interior trivia. \
         A bare string key loses its quotes, but a computed string does not.",
        verify = "test",
        id = "ts_oxc_computed_key_keeps_brackets"
    )]
    fn key(&self, key: &impl GetSpan, computed: bool) -> String {
        let mut span = key.span();
        if computed {
            // Oxc locates only the expression between the square brackets.
            span.start = self.code_end(span.start).saturating_sub(1);
            loop {
                let rest = &self.source[span.end as usize..];
                span.end += (rest.len() - rest.trim_start_matches(whitespace).len()) as u32;
                let i = self.comments.partition_point(|c| c.span.start < span.end);
                let Some(c) = self.comments.get(i).filter(|c| c.span.start == span.end) else {
                    break;
                };
                span.end = c.span.end;
            }
            span.end += 1;
        }
        self.label(span).to_owned()
    }

    fn member_span(&self, mut span: Span) -> Span {
        if slice(self.source, span).is_some_and(|s| s.ends_with(';')) {
            span.end = self.code_end(span.end - 1);
        }
        span
    }

    fn property(&mut self, span: Span, name: &str, key: String, value: Option<&Expression<'_>>) {
        if let Some(body) = value.and_then(callable) {
            self.item(span.start, format!("fn {name}.{key}"), Function, body);
        } else {
            self.item(
                span.start,
                format!("field {name}.{key}"),
                Field,
                self.member_span(span),
            );
        }
    }

    fn class(&mut self, c: &Class<'_>, name: &str) {
        let mut implementation = None;
        for m in c.body.body.iter().rev() {
            let span = m.span();
            let next = implementation.take();
            match m {
                ClassElement::MethodDefinition(m) => {
                    let site = format!("fn {name}.{}", self.key(&m.key, m.computed));
                    let body = m
                        .value
                        .body
                        .as_ref()
                        .map(|b| b.span)
                        .or_else(|| next.filter(|(s, _)| s == &site).map(|(_, b)| b));
                    implementation = body.map(|b| (site.clone(), b));
                    self.item(
                        span.start,
                        site,
                        Function,
                        body.unwrap_or_else(|| self.member_span(span)),
                    );
                }
                ClassElement::PropertyDefinition(p) => {
                    self.property(span, name, self.key(&p.key, p.computed), p.value.as_ref())
                }
                ClassElement::AccessorProperty(p) => {
                    self.property(span, name, self.key(&p.key, p.computed), p.value.as_ref())
                }
                _ => {}
            }
        }
    }
}

impl<'a> Visit<'a> for Index<'_> {
    #[aristo::intent(
        "Resolve each statement list in reverse so only consecutive \
         overloads see the same implementation. Do not borrow a body \
         from another scope or across an unrelated item.",
        verify = "test",
        id = "ts_fallback_overloads_stay_in_group"
    )]
    fn visit_statements(&mut self, statements: &oxc_allocator::Vec<'a, Statement<'a>>) {
        let mut implementation = None;
        for statement in statements.iter().rev() {
            self.declaration(statement, &mut implementation);
        }
        walk::walk_statements(self, statements);
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        walk::walk_arrow_function_expression(self, arrow);
        if arrow.expression {
            // Oxc wraps an expression body in a synthetic statement.
            // Only real statements in block bodies can take a directive.
            self.adjacent.remove(&arrow.body.span.start);
        }
    }

    fn visit_block_statement(&mut self, block: &BlockStatement<'a>) {
        self.blocks += 1;
        walk::walk_block_statement(self, block);
        self.blocks -= 1;
    }

    fn visit_statement(&mut self, statement: &Statement<'a>) {
        // Unbraced control-flow bodies aren't in a statements vector.
        let span = statement.span();
        if !self.adjacent.contains_key(&span.start) {
            self.statement(span);
        }
        walk::walk_statement(self, statement);
    }

    fn visit_directive(&mut self, d: &Directive<'a>) {
        self.statement(d.span);
    }

    fn enter_node(&mut self, node: AstKind<'a>) {
        match node {
            AstKind::Class(c) => {
                if let Some(name) = self
                    .classes
                    .remove(&c.span.start)
                    .or_else(|| c.id.as_ref().map(|id| self.label(id.span).to_owned()))
                    .or_else(|| c.is_declaration().then(|| "default".to_owned()))
                {
                    self.class(c, &name);
                }
            }
            AstKind::Function(f) => {
                if let (Some(id), Some(body)) = (&f.id, &f.body) {
                    let name = self.label(id.span);
                    self.owners
                        .entry(body.span.start)
                        .or_insert_with(|| format!("fn {name}"));
                }
            }
            AstKind::Decorator(d) => {
                self.decorators.insert(d.span.start, d.span.end);
            }
            _ => {}
        }
    }

    fn visit_template_literal(&mut self, t: &TemplateLiteral<'a>) {
        self.templates.push(t.span);
    }

    fn visit_function_body(&mut self, b: &FunctionBody<'a>) {
        let site = self
            .owners
            .remove(&b.span.start)
            .unwrap_or_else(|| "fn anonymous".to_owned());
        let prev = self.owner.replace(site);
        walk::walk_function_body(self, b);
        self.owner = prev;
    }
}
