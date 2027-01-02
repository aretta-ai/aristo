//! The warning for claims in a language this build has no front-end for.

use std::collections::BTreeSet;

use aristo_core::walk::unread::unread_claims_with;

use crate::commands::index::walk_options_from_workspace;
use crate::Workspace;

/// Name the source files whose claims this build can't read, in one line
/// on stderr. Without it they look like files that have no claims. It only
/// advises: what stops the scan is for the command itself to report.
pub(crate) fn warn_on_unread_claims(ws: &Workspace) {
    let Some(unread) = walk_options_from_workspace(ws)
        .ok()
        .and_then(|opts| unread_claims_with(&ws.root, &opts).ok())
        .filter(|unread| !unread.is_empty())
    else {
        return;
    };
    let claims: usize = unread.iter().map(|u| u.claims).sum();
    let extensions: BTreeSet<String> = unread.iter().map(|u| format!(".{}", u.extension)).collect();
    let files: Vec<String> = unread
        .iter()
        .map(|u| u.file.display().to_string())
        .collect();
    eprintln!(
        "warning: {claims} {} in {} {} read, because aristo {} has no support for {} files: {}",
        if claims == 1 { "claim" } else { "claims" },
        files.len(),
        match (claims, files.len()) {
            (1, _) => "file isn't",
            (_, 1) => "file aren't",
            _ => "files aren't",
        },
        env!("ARISTO_BUILD_VERSION"),
        join_or(extensions.into_iter().collect()),
        files.join(", "),
    );
}

/// `.a`, `.a or .b`, `.a, .b or .c`.
fn join_or(mut items: Vec<String>) -> String {
    let last = items.pop().unwrap_or_default();
    if items.is_empty() {
        last
    } else {
        format!("{} or {last}", items.join(", "))
    }
}
