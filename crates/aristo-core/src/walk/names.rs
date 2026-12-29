use std::collections::HashMap;

pub(super) type Index<T> = HashMap<String, Binding<T>>;

pub(super) struct Binding<T> {
    local: bool,
    unique: Option<T>,
}

/// Even one unrepresentable candidate defeats an explicit selector.
pub(super) fn reject<T>(index: &mut Index<T>, name: String) {
    index.insert(
        name,
        Binding {
            local: false,
            unique: None,
        },
    );
}

pub(super) fn lookup<'a, T>(index: &'a Index<T>, name: &str, line: usize) -> Result<&'a T, String> {
    let binding = index
        .get(name)
        .ok_or_else(|| format!("line {line}: unknown @aristo site '{name}'"))?;
    binding
        .unique
        .as_ref()
        .ok_or_else(|| format!("line {line}: ambiguous @aristo site '{name}'"))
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

#[test]
fn selectors_prefer_nonlocal_bindings_but_refuse_competing_targets() {
    let mut names = Index::new();
    record(&mut names, "read".into(), true, 1);
    record(&mut names, "read".into(), false, 2);
    record(&mut names, "read".into(), false, 2);
    assert_eq!(lookup(&names, "read", 1), Ok(&2));
    record(&mut names, "read".into(), false, 3);
    assert_eq!(
        lookup(&names, "read", 7).unwrap_err(),
        "line 7: ambiguous @aristo site 'read'"
    );
}
