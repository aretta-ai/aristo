//! Explicit selectors see all declarations, including each identifier in
//! a multi-binding statement. Adjacency uses only the first binding.

use super::{
    nodes,
    targets::{self, Target},
};
use std::collections::HashMap;
use tree_sitter::Node;

pub(super) type Index<T> = HashMap<String, Binding<T>>;

pub(super) struct Binding<T> {
    local: bool,
    unique: Option<T>,
}

pub(super) fn lookup<'a, T>(
    index: &'a Index<T>,
    name: &str,
    line: usize,
) -> Result<&'a T, super::ExtractError> {
    let binding = index
        .get(name)
        .ok_or_else(|| super::error(line, format!("unknown @aristo site '{name}'")))?;
    binding
        .unique
        .as_ref()
        .ok_or_else(|| super::error(line, format!("ambiguous @aristo site '{name}'")))
}

#[aristo::intent(
    "A local binding cannot hijack a file or namespace declaration's \
     explicit selector. Distinct targets at the same priority are \
     ambiguous; overloads sharing one implementation are not.",
    verify = "test",
    id = "ts_explicit_sites_prefer_nonlocal_bindings"
)]
pub(super) fn record<T: PartialEq>(index: &mut Index<T>, name: String, local: bool, target: T) {
    use std::collections::hash_map::Entry;
    match index.entry(name) {
        Entry::Vacant(slot) => {
            slot.insert(Binding {
                local,
                unique: Some(target),
            });
        }
        Entry::Occupied(mut slot) => {
            let binding = slot.get_mut();
            if binding.local && !local {
                *binding = Binding {
                    local,
                    unique: Some(target),
                };
            } else if binding.local == local && binding.unique.as_ref() != Some(&target) {
                binding.unique = None;
            }
        }
    }
}

fn local(scope: Node) -> bool {
    // A member inherits the scope of its owning class, enum or object.
    std::iter::successors(Some(scope), Node::parent)
        .find(|n| n.kind() == "statement_block")
        .is_some_and(|block| {
            !matches!(
                block.parent().map(|n| n.kind()),
                Some("module" | "internal_module" | "ambient_declaration")
            )
        })
}

pub(super) fn index<'t>(root: Node<'t>, source: &str) -> Index<Target<'t>> {
    let mut by_name = HashMap::new();
    for scope in nodes(root) {
        if !matches!(
            scope.kind(),
            "program" | "class_body" | "enum_body" | "object" | "statement_block"
        ) {
            continue;
        }
        let local = local(scope);
        for node in scope
            .named_children(&mut scope.walk())
            .filter(|n| !n.is_extra())
        {
            let mut insert = |target: Target<'t>| {
                if let Some((_, name)) = target.site.split_once(' ') {
                    record(&mut by_name, name.to_owned(), local, target);
                }
            };
            let item = targets::unwrap_declaration(node);
            if matches!(item.kind(), "lexical_declaration" | "variable_declaration") {
                for binding in item.named_children(&mut item.walk()) {
                    let target = if let Some(function) = targets::recovered_function(binding) {
                        targets::declaration(function, source)
                    } else {
                        targets::variable(binding, node, source)
                    };
                    if let Some(target) = target {
                        insert(target);
                    }
                }
            } else if let Some(target) = targets::declaration(node, source) {
                insert(target);
            }
        }
    }
    by_name
}
