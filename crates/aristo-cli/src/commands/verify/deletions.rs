//! A source walk cannot distinguish lost evidence from a never-verified claim.

use std::collections::BTreeSet;
use std::io;
use std::process::Command;

use aristo_core::index::{AnnotationId, VerifyLevel};
use aristo_core::proof::{ProofFile, VerdictBody};

use crate::Workspace;

#[aristo::intent(
    "A tracked proof missing from disk is a regression only if its claim \
     still exists and could still use it. Removing a claim and its proof \
     together is informational, and so is removing a verified proof whose \
     claim no longer requests the proof's method. A counterexample or an \
     unreadable proof is never retired that way.",
    verify = "test",
    id = "proof_deletions_fail_only_for_live_claims"
)]
pub(super) fn deleted_proof_ids(
    ws: &Workspace,
    owners: &super::ProofOwners<'_>,
    require_evidence: bool,
    level_for: impl Fn(&AnnotationId) -> VerifyLevel,
) -> io::Result<BTreeSet<AnnotationId>> {
    // Outside Git there are no tracked proofs to lose. Only the opt-in
    // evidence policy requires history even in a standalone directory.
    if !ws.root.ancestors().any(|p| p.join(".git").exists()) {
        if require_evidence {
            return Err(io::Error::other("not a Git checkout"));
        }
        return Ok(BTreeSet::new());
    }

    // HEAD covers local edits. Compare the incoming change to the Actions
    // PR/push base, or to the first parent locally. A true root commit has
    // no predecessor; a shallow boundary is not a root commit.
    let mut revisions = vec!["HEAD".to_string()];
    if let Some(base) = actions_base(ws)? {
        revisions.push(base);
    } else {
        let parents = git(ws, &["rev-list", "--parents", "-n", "1", "HEAD"])?;
        if let Some(parent) = parents.split_whitespace().nth(1) {
            revisions.push(parent.to_owned());
        } else if git(ws, &["rev-parse", "--is-shallow-repository"])?.trim() == "true" {
            return Err(io::Error::other("shallow checkout"));
        }
    }

    // Each missing proof keeps every tracked version, read back as "rev:./path".
    let mut missing = std::collections::BTreeMap::new();
    for rev in revisions {
        let paths = git(
            ws,
            &[
                "ls-tree",
                "--name-only",
                "-z",
                &rev,
                "--",
                ".aristo/proofs/",
            ],
        )?;
        for tracked in paths.split_terminator('\0') {
            let path = ws.root.join(tracked);
            if path.extension().is_some_and(|ext| ext == "proof") && !path.is_file() {
                missing
                    .entry(path)
                    .or_insert_with(Vec::new)
                    .push(format!("{rev}:./{tracked}"));
            }
        }
    }
    let mut deleted = BTreeSet::new();
    for (path, versions) in missing {
        let Some(&id) = owners.get(&path) else {
            let stem = path.file_stem().unwrap_or_default().to_string_lossy();
            println!("  • proof removed with claim: {}", stem.replace("__", ":"));
            continue;
        };
        let level = level_for(id);
        let retired = versions.iter().all(|object| {
            git(ws, &["show", object])
                .ok()
                .and_then(|raw| ProofFile::parse(&raw).ok())
                .is_some_and(|proof| {
                    matches!(proof.body(), Ok(VerdictBody::Verified(_)))
                        && level != VerifyLevel::Method(proof.verdict.method)
                })
        });
        if retired {
            println!("  • proof retired: {id}");
        } else {
            deleted.insert(id.clone());
        }
    }
    Ok(deleted)
}

fn actions_base(ws: &Workspace) -> io::Result<Option<String>> {
    let (Some(root), Some(event)) = (
        std::env::var_os("GITHUB_WORKSPACE"),
        std::env::var_os("GITHUB_EVENT_PATH"),
    ) else {
        return Ok(None);
    };
    if !ws.root.starts_with(root) {
        return Ok(None);
    }
    let payload: serde_json::Value = serde_json::from_slice(&std::fs::read(event)?)?;
    let Some(sha) = payload
        .pointer("/pull_request/base/sha")
        .or_else(|| payload.get("before"))
        .and_then(|v| v.as_str())
    else {
        return Ok(None);
    };
    if sha.len() != 40 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(io::Error::other("invalid GitHub audit base"));
    }
    // An all-zero "before" denotes a newly created branch, not a commit.
    Ok(sha.bytes().any(|b| b != b'0').then(|| sha.to_owned()))
}

fn git(ws: &Workspace, args: &[&str]) -> io::Result<String> {
    let out = Command::new("git")
        .current_dir(&ws.root)
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .args(args)
        .output()?;
    if !out.status.success() {
        return Err(io::Error::other("Git audit base unavailable"));
    }
    // Read a proof exactly: lossy decoding would repair a corrupted one.
    match args.first() {
        Some(&"show") => {
            String::from_utf8(out.stdout).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
        }
        _ => Ok(String::from_utf8_lossy(&out.stdout).into_owned()),
    }
}
