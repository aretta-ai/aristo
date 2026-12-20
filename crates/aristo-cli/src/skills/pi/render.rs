//! Compose Pi interaction instructions with the SDK's authoritative sections.
//! The interpolations in *.md are half-open ranges of heading prefixes.
//! They only touch bundled, compile-time text, never local skill files.
use crate::skills::{self, Skill};

const DECISIONS: &str = include_str!("decisions.md");
const WORKERS: &str = include_str!("workers.md");

fn boundary(source: &str, heading: &str) -> usize {
    if heading.is_empty() {
        return source.len();
    }
    let prefix = format!("\n{heading}");
    let mut found = source.match_indices(&prefix);
    let pos = found
        .next()
        .unwrap_or_else(|| panic!("missing Pi section: {heading}"))
        .0;
    assert!(found.next().is_none(), "ambiguous Pi section: {heading}");
    pos + 1
}

#[aristo::intent(
    "Each retained SDK section occurs once and in source order. A moved or \
     ambiguous boundary must fail the bundle tests rather than silently \
     dropping worker validation rules from the installed instructions.",
    verify = "test",
    id = "pi_sections_are_unique_and_ordered"
)]
fn compose(source: &str, adapter: &str) -> String {
    let mut body = String::new();
    let mut last = 0;
    for line in adapter.lines() {
        if let Some(range) = line.strip_prefix("{{").and_then(|s| s.strip_suffix("}}")) {
            let (from, until) = range.split_once('|').expect("Pi section range");
            let start = boundary(source, from);
            let end = boundary(source, until);
            assert!(
                last <= start && start < end,
                "reordered Pi section: {range}"
            );
            last = end;
            body.push_str(source[start..end].trim_end());
        } else {
            body.push_str(line);
        }
        body.push('\n');
    }
    body
}

// Only backticked skill names and invocations. A slash in a path, route
// or shell argument is not a Pi command.
fn links(mut text: String) -> String {
    for skill in skills::bundled() {
        let slug = skill.name;
        let pi = format!("`/skill:{slug}`");
        text = text
            .replace(&format!("`/{slug}`"), &pi)
            .replace(&format!("`{slug}`"), &pi);
    }
    text.replace("`/aristo-*`", "`/skill:aristo-*`")
}

pub(super) fn render(skill: &Skill) -> String {
    let resolved = skill.resolved_content().replace("\r\n", "\n");
    let (meta, source) = resolved.split_once("\n---\n").expect("bundled frontmatter");
    let description = meta
        .lines()
        .find_map(|l| l.strip_prefix("description: "))
        .expect("skill description");
    let (adapter, instructions) = match skill.name {
        "aristo-help" => (include_str!("help.md"), ""),
        "aristo-authoring" => (include_str!("authoring.md"), DECISIONS),
        "aristo-authored-review" => (include_str!("authored-review.md"), DECISIONS),
        "aristo-intent-suggestions" => (include_str!("intent-suggestions.md"), DECISIONS),
        "aristo-verify" => (include_str!("verify.md"), DECISIONS),
        "aristo-critique" => (include_str!("critique.md"), DECISIONS),
        "aristo-status" => ("", "Flag possibly cached status. Suggest a separate strict audit before claiming freshness; never stamp implicitly."),
        "aristo-catalogue" => ("", "Only fetch when requested. Never provision an account, bind a match or upload data in the background."),
        _ => ("", ""),
    };
    let desc = match skill.name {
        "aristo-authored-review" => "Review newly authored intents or backlog one claim at a time. Choose critique first, review now or defer.".into(),
        "aristo-intent-suggestions" => "Review canon matches and related invariants. Confirm rewrites, bindings and new placements individually.".into(),
        "aristo-verify" => "Verify claims locally with one-shot neural workers, or request full server verification. Review proofs, refutations and inconclusive results.".into(),
        _ => serde_json::from_str::<String>(description).expect("quoted SDK description"),
    };
    let name = skill.name;
    let version = env!("CARGO_PKG_VERSION");
    let quoted = serde_json::to_string(&links(desc)).expect("JSON string");
    let body = if adapter.is_empty() {
        source.to_owned()
    } else {
        compose(source, adapter)
    };
    let (title, rest) = body
        .trim_start()
        .split_once('\n')
        .expect("bundled skill heading");
    let mut out =
        format!("name: {name}\ndescription: {quoted}\nsdk_version: {version}\n---\n\n{title}\n\n");
    out.push_str(
        "Use the project cwd and available Pi `read`, `bash`, `edit`, `write` tools \
         (via codemode if exposed there). Read linked skills by discovered path, \
         not as shell commands. Stay within owner-authorized scope.\n\n",
    );
    if !instructions.is_empty() {
        out.push_str(instructions);
        out.push_str("\n\n");
    }
    if matches!(name, "aristo-verify" | "aristo-critique") {
        out.push_str(WORKERS);
        out.push('\n');
    }
    for line in links(rest.trim_start().to_owned()).lines() {
        if name == "aristo-authoring" && line.starts_with("Cases: ") {
            continue; // Relative links to SDK-only feedback files, not installed assets.
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[should_panic(expected = "missing Pi section")]
    fn renamed_section_breaks_the_adapter() {
        compose("\n## Changed\n", "{{## Original|}}");
    }

    #[test]
    #[should_panic(expected = "ambiguous Pi section")]
    fn duplicate_section_breaks_the_adapter() {
        compose("\n## A\n## A\n", "{{## A|}}");
    }

    #[test]
    #[should_panic(expected = "reordered Pi section")]
    fn reordered_sections_break_the_adapter() {
        compose("\n## B\n## A\n", "{{## A|## B}}");
    }

    #[test]
    fn translate_invocations_not_paths() {
        assert_eq!(
            links("`/aristo-verify` `path/aristo-verify` `/aristo-verify/api`".into()),
            "`/skill:aristo-verify` `path/aristo-verify` `/aristo-verify/api`"
        );
    }
}
