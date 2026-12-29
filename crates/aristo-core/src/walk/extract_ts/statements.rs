use tree_sitter::Node;

use super::targets::{self, Target};
use crate::index::CoveredRegion;
use crate::walk::extract::AnnotationForm;

fn statement(node: Node) -> bool {
    node.kind().ends_with("_statement")
        || node.kind().ends_with("_declaration")
        || matches!(
            node.kind(),
            "statement_block" | "function_signature" | "module" | "internal_module"
        )
}

#[aristo::intent(
    "Inside a function block even a local declaration is a statement. \
     Its claim covers the complete statement at the innermost function's \
     site, regardless of intervening control flow.",
    verify = "test",
    id = "ts_statement_site_is_innermost_function"
)]
pub(super) fn adjacent<'t>(node: Node<'t>, src: &str) -> Option<Target<'t>> {
    if !statement(node) {
        return targets::declaration(node, src);
    }
    let mut parent = node.parent()?;
    let site = loop {
        match parent.kind() {
            "program" | "internal_module" | "module" => {
                if let Some(item) = targets::declaration(node, src) {
                    return Some(item);
                }
                break "stmt".to_owned();
            }
            "function_declaration"
            | "generator_function_declaration"
            | "method_definition"
            | "arrow_function"
            | "function_expression"
            | "generator_function" => {
                let name =
                    targets::function_name(parent, src).unwrap_or_else(|| "anonymous".into());
                break format!("fn {name}");
            }
            _ => parent = parent.parent()?,
        }
    };
    Some(Target {
        site,
        form: AnnotationForm::Statement,
        region: CoveredRegion::Statement,
        declaration: node,
        body: node,
    })
}
