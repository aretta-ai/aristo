//! `aristo verify` — orchestrate per-entry verification dispatch.
//!
//! Slice 22 ships the dispatcher skeleton plus the `verify = false`
//! no-op arm. The other arms (`"neural"` slice 23, `"test"` slice 24,
//! `"full"` slice 26) currently return [`CliError::NotImplemented`]
//! with their target slice pointer so the user sees a precise ETA
//! rather than a silent skip.
//!
//! Flags follow J2 (mockup 11): `--filter` reuses the unified J2
//! grammar from `aristo list` / `graph` / `review`; `--rerun` is the
//! orthogonal force-flag that re-processes entries already in a clean
//! verified state. In audit mode `--strict` checks freshness, while
//! `--require-evidence` also gates unverified neural claims and missing history.

use aristo_core::config::ConfigFile;
use aristo_core::index::{
    AnnotationId, IndexEntry, IndexFile, IntentEntry, Status, VerifyLevel, VerifyMethod,
};
use aristo_core::proof::{ProofFile, VerdictBody};

use crate::commands::index::workspace_or_error;
use crate::commands::show::load_index;
use crate::filter::Filter;
use crate::pipeline;
use crate::workspace::Workspace;
use crate::{CliError, CliResult};

pub(crate) mod apply;
pub(crate) mod canon_dispatch;
pub(crate) mod card;
mod deletions;
pub(crate) mod pending;
pub(crate) mod session_kind;
pub(crate) mod submit;
pub(crate) mod validator;
pub(crate) mod waiver;

#[allow(
    clippy::too_many_arguments,
    reason = "flag-shaped dispatcher; collapsing into a struct adds indirection without simplifying the call site"
)]
pub(crate) fn run(
    filter_strings: &[String],
    rerun: bool,
    strict: bool,
    audit: bool,
    require_evidence: bool,
    apply_verdicts: bool,
    rewrite_hashes: bool,
    submit_verdict: bool,
    pop_next: bool,
    queue_status: bool,
    id: Option<String>,
    json: Option<String>,
    wait: bool,
    require_dispatch: bool,
    view: Option<String>,
    tags: &[String],
    accept: Option<String>,
    because: Option<String>,
    tracking: Option<String>,
) -> CliResult<()> {
    // E3: `--view <session_id>` attaches to an existing session.
    // Read-only — no session guard, no workspace mutation. Runs
    // before workspace resolution since the operation only needs
    // an HTTP client (auth + server URL).
    if let Some(session_id) = view {
        if !tags.is_empty() {
            return Err(CliError::Other {
                message: "--tags is not compatible with --view (the session was already \
                          dispatched with its tag set)"
                    .into(),
                exit_code: 2,
            });
        }
        return canon_dispatch::run_view_session(&session_id, wait);
    }

    let ws = workspace_or_error()?;

    // `--audit` is the CI freshness gate: regenerate from source + proofs and
    // report fresh / stale / refuted / orphan, exiting non-zero under --strict.
    // Read-only, no dispatch, no network. Replaces `aristo stamp --check`.
    if audit {
        return run_audit(&ws, strict || require_evidence, require_evidence);
    }

    // Queue-only operations need neither a source walk nor an active-session guard.
    if queue_status {
        return run_queue_status(&ws);
    }
    if pop_next {
        return run_pop_next(&ws);
    }

    aristo::intent_stmt!(
        "Proof writers take their source snapshot only after acquiring the \
         queue lock. A waiting submit or apply must see intervening edits.",
        verify = "test",
        id = "proof_writers_read_source_after_waiting"
    );
    if submit_verdict || apply_verdicts {
        let command = if submit_verdict {
            "aristo verify --submit-verdict"
        } else {
            "aristo verify --apply-verdicts"
        };
        crate::session::guard::ensure_no_active_session(&ws, command)?;
        let qdir = pipeline::queue::QueueDir::for_pipeline(&ws, pending::PIPELINE_NAME);
        let _lock = pending::QueueLock::acquire(&qdir)?;
        let index = load_index(&ws)?;
        if apply_verdicts {
            return apply::run_apply_verdicts(&ws, &index, rewrite_hashes);
        }
        let id_str = id.expect("--id is required with --submit-verdict (enforced by clap)");
        let json_str = json.expect("--json is required with --submit-verdict (enforced by clap)");
        return submit::run_submit_verdict(&ws, &index, &id_str, &json_str);
    }

    let index = load_index(&ws)?;

    // Phase 16 (c): `--accept <canon-id> --because <reason>` records a
    // user-side known-failure waiver in `.aristo/expectations.toml` and
    // returns. Write-only — no dispatch, and no session guard: an
    // accepted gap is an independent sidecar, not an index/proof
    // mutation, so it shouldn't block on an open critique session.
    if let Some(canon_id) = accept {
        let reason =
            because.expect("--because is required with --accept (enforced by clap `requires`)");
        return waiver::run_accept(&ws, &index, &canon_id, &reason, tracking.as_deref());
    }

    // The dispatch path (enqueuing new work for workers) is also a
    // mutation — it writes pending entries that downstream apply will
    // commit to the index.
    crate::session::guard::ensure_no_active_session(&ws, "aristo verify")?;

    let filters = parse_filters(filter_strings)?;
    let cfg = ws.load_config();

    let mut stats = Stats::default();
    let mut pending_neural: Vec<&AnnotationId> = Vec::new();
    let mut pending_test = Vec::new();
    let mut pending_full: Vec<&AnnotationId> = Vec::new();
    // Canon-bound `verify="full"` entries skipped as clean — the only
    // skips that can explain an empty canon-verify dispatch set (the
    // zero-dispatch warning must not fire off neural/test skips).
    let mut skipped_clean_canon_full: usize = 0;

    for (id, entry) in index.entries.iter() {
        if !matches_all(id, entry, &filters) {
            continue;
        }
        if !rerun && skip_because_proof_still_holds(id, entry, &ws, &index) {
            stats.skipped_clean += 1;
            if counts_toward_canon_dispatch(id, entry, &cfg) {
                skipped_clean_canon_full += 1;
            }
            continue;
        }
        match resolve_verify_level(entry, &cfg) {
            VerifyLevel::Bool(false) => {
                aristo::intent_stmt!(
                    "Invokes no skill, runs no test, writes no signed \
                     outcome. This is intentional, not incomplete — \
                     verify=false means documentation only. A \
                     contributor 'completing' this arm by adding a \
                     skill call defeats the opt-out semantic.",
                    verify = "neural",
                    id = "verify_false_arm_is_intentional_skip"
                );
                stats.skipped_doc_only += 1;
            }
            VerifyLevel::Bool(true) => {
                unreachable!("resolve_verify_level returns Method(..) for Bool(true)")
            }
            VerifyLevel::Method(VerifyMethod::Neural) => {
                pending_neural.push(id);
            }
            VerifyLevel::Method(VerifyMethod::Test) => pending_test.push(id),
            VerifyLevel::Method(VerifyMethod::Full) => pending_full.push(id),
        }
    }

    // Partition `verify="full"` entries into canon-bound (kanon: /
    // aristos:) vs. non-canon. Canon-bound entries dispatch through
    // §14 canon-verify; non-canon-bound entries hit the deferred
    // verify=full design path (see docs/deferred/verify-test-design.md).
    let (canon_full, other_full) = canon_dispatch::partition_full(&index, &pending_full);

    preflight_methods(&pending_test, &other_full)?;

    // Only a deliberate single-id rerun may reclaim a current worker's task.
    let reclaim = rerun && matches!(filters.as_slice(), [Filter::Id(ids)] if ids.len() == 1);
    let pending_count = pending::dispatch(&ws, &index, &pending_neural, reclaim)?;
    emit_summary(&stats, pending_count);

    // §14 canon-verify dispatch. Auth required (user-confirmed in
    // session): without an arta_* token, server-side authorization
    // would reject anyway, so we skip with an actionable hint rather
    // than POSTing a guaranteed-401.
    let tags_filter = if tags.is_empty() { None } else { Some(tags) };
    let dispatched = canon_dispatch::run_canon_dispatch(
        &ws.root,
        &ws.canon_matches_path(),
        &ws.expectations_path(),
        &canon_full,
        tags_filter,
        wait,
    )?;

    // CI guard against vacuous green (--require-dispatch): an empty
    // dispatch set means the server never saw this commit, so a 0 exit
    // would read as "verified" with nothing run.
    if require_dispatch && dispatched == 0 {
        return Err(CliError::Other {
            message: "--require-dispatch: the canon-verify dispatch set is empty — nothing \
                      was sent to the server.\n  \
                      Likely causes: no canon-bound `verify=\"full\"` entries matched; every \
                      matching entry was skipped as already verified and fresh (pass --rerun \
                      to force); or the canon-matches cache is missing/stale (run \
                      `aristo stamp --refresh-canon` and commit .aristo/canon-matches.toml)."
                .into(),
            exit_code: 1,
        });
    }

    // Even without the guard, a zero-dispatch run must not pass
    // silently: say why nothing reached the server and what to check.
    // Only canon-bound full skips count — neural/test skips can't
    // explain an empty canon dispatch set.
    if let Some(warning) = canon_dispatch::zero_dispatch_warning(
        dispatched,
        canon_full.len(),
        skipped_clean_canon_full,
    ) {
        eprintln!("{warning}");
    }

    Ok(())
}

#[aristo::intent(
    "An unsupported verification method anywhere in the selected work \
     rejects the entire dispatch before queue migration, local enqueue \
     or server requests. An error must not leave a partial run behind.",
    verify = "test",
    id = "unsupported_verification_modes_prevent_partial_dispatch"
)]
fn preflight_methods(
    pending_test: &[&AnnotationId],
    other_full: &[&AnnotationId],
) -> CliResult<()> {
    if let Some(id) = pending_test.first() {
        eprintln!("  • {id}: select supported claims with `aristo verify --filter id=<id>`");
        return Err(CliError::NotImplemented {
            what: "aristo verify (verify=\"test\")",
            hint: "test-pipeline execution is planned post-MVP; the annotation \
                   stays recorded and will run once it ships",
        });
    }
    if let Some(id) = other_full.first() {
        eprintln!("  • {id}: select supported claims with `aristo verify --filter id=<id>`");
        return Err(CliError::NotImplemented {
            what: "aristo verify (verify=\"full\") for non-canon-bound entries",
            hint: "non-canon full verification is planned post-MVP. Canon-bound \
                   (`kanon:` / `aristos:`) entries already dispatch to the \
                   verification server today",
        });
    }
    Ok(())
}

type ProofOwners<'a> = std::collections::BTreeMap<std::path::PathBuf, &'a AnnotationId>;

fn proof_on_disk(ws: &Workspace, id: &AnnotationId) -> Option<ProofFile> {
    std::fs::read_to_string(pending::proof_path_for(ws, id))
        .ok()
        .and_then(|raw| ProofFile::parse(&raw).ok())
}

/// Whether the proof on disk is a counterexample for the claim and code as
/// they are now, produced by a method the claim no longer requests.
fn stands_as_counterexample(
    ws: &Workspace,
    id: &AnnotationId,
    entry: &IntentEntry,
    method: VerifyMethod,
) -> bool {
    proof_on_disk(ws, id).is_some_and(|pf| {
        pf.verdict.method != method
            && pf.verdict.produced_at_text_hash == entry.text_hash
            && pf.verdict.produced_at_body_hash == entry.body_hash
            && matches!(pf.body(), Ok(VerdictBody::Counterexample(_)))
    })
}

#[aristo::intent(
    "Strict audit fails on stale, refuted or orphan proofs and tracked \
     proof loss on live claims, not on never-verified claims. Requiring \
     evidence also rejects unknown neural claims and missing history, \
     but not claims awaiting a test runner.",
    verify = "test",
    id = "strict_audit_distinguishes_lost_evidence_from_unverified_claims"
)]
fn run_audit(ws: &Workspace, strict: bool, require_evidence: bool) -> CliResult<()> {
    let index = crate::commands::stamp::regenerate_index(ws)?;
    let cfg = ws.load_config();

    let mut fresh = 0usize;
    let mut unknown = 0usize;
    let mut missing_neural = Vec::new();
    let mut awaiting_test = 0usize;
    let mut inconclusive = 0;
    let mut stale = Vec::new();
    let mut refuted: Vec<String> = Vec::new();
    for (id, entry) in &index.entries {
        let IndexEntry::Intent(e) = entry else {
            continue; // assumes are documentation-only; not a verification target
        };
        let VerifyLevel::Method(method) = resolve_verify_level(entry, &cfg) else {
            continue; // documentation only
        };
        match e.status {
            // A counterexample about the current claim and code stands even
            // when the claim now asks for another method.
            Status::Stale if stands_as_counterexample(ws, id, e, method) => {
                refuted.push(id.as_str().to_string());
            }
            Status::Stale => stale.push((id, e, method)),
            Status::Counterexample => refuted.push(id.as_str().to_string()),
            s if s.is_terminal_clean() => fresh += 1,
            Status::Inconclusive => inconclusive += 1,
            _ => {
                unknown += 1;
                match method {
                    VerifyMethod::Neural if require_evidence => missing_neural.push(id),
                    VerifyMethod::Test => awaiting_test += 1,
                    _ => {}
                }
            }
        }
    }
    // Map ids to paths in the forward direction: a local id may itself
    // contain "__", so decoding every "__" as a namespace separator is lossy.
    let owners: ProofOwners = index
        .entries
        .keys()
        .map(|id| (pending::proof_path_for(ws, id), id))
        .collect();
    let orphans = orphan_proof_ids(ws, &owners)?;

    println!(
        "→ Audited {} annotation(s) from source + .aristo/proofs/",
        index.entries.len()
    );
    println!(
        "  fresh: {fresh}, unknown (unverified): {}, stale: {}, refuted: {}, orphan proofs: {}",
        unknown,
        stale.len(),
        refuted.len(),
        orphans.len()
    );
    if inconclusive > 0 {
        println!("  inconclusive: {inconclusive}");
    }
    if awaiting_test > 0 {
        println!("  {awaiting_test} awaiting a test runner");
    }
    let mut history_error = None;
    let mut deleted = std::collections::BTreeSet::new();
    if strict {
        let level_for = |id: &AnnotationId| resolve_verify_level(&index.entries[id], &cfg);
        match deletions::deleted_proof_ids(ws, &owners, require_evidence, level_for) {
            Ok(ids) => deleted = ids,
            Err(err) => {
                let why = format!(
                    "proof deletion check skipped ({err}); use a Git checkout with full history (in CI, fetch-depth: 0)"
                );
                if require_evidence {
                    history_error = Some(why);
                } else {
                    eprintln!("warning: {why}");
                }
            }
        }
    }
    // A deleted neural proof is one regression, not also a new obligation.
    missing_neural.retain(|id| !deleted.contains(*id));
    for id in &missing_neural {
        eprintln!(
            "  • unverified: {id} — restore the proof or run `aristo verify --filter id={id}`"
        );
    }
    for (id, entry, method) in &stale {
        let reason = match proof_on_disk(ws, id) {
            // Re-verifying cannot help: the claim asks for another method.
            // Only a verified proof retires, so only that one is removable.
            Some(pf)
                if pf.verdict.method != *method
                    && matches!(pf.body(), Ok(VerdictBody::Verified(_))) =>
            {
                eprintln!(
                    "  • stale: {id} — claim no longer requests {} verification; remove the obsolete proof",
                    method_name(pf.verdict.method)
                );
                continue;
            }
            Some(pf) if pf.verdict.produced_at_text_hash != entry.text_hash => {
                "claim text drifted since verification"
            }
            Some(pf) if pf.verdict.produced_at_body_hash != entry.body_hash => {
                "code drifted since verification"
            }
            _ => "proof no longer validates",
        };
        eprintln!("  • stale: {id} — {reason}; re-verify");
    }
    for id in &refuted {
        eprintln!("  • refuted: {id} — counterexample on record; fix the code or the claim");
    }
    for id in &orphans {
        eprintln!("  • orphan proof: {id} — .proof on disk has no source annotation");
    }

    for id in &deleted {
        eprintln!("  • deleted proof: {id} — restore its .proof file and re-verify it");
    }

    if let Some(message) = history_error {
        return Err(CliError::Other {
            message,
            exit_code: 1,
        });
    }
    let categories = [
        (stale.len(), "stale", "Re-verify the drifted entries."),
        (refuted.len(), "refuted", "Fix the code or the claim."),
        (
            orphans.len(),
            "orphan proof(s)",
            "Remove the orphaned proofs.",
        ),
        (
            missing_neural.len(),
            "unverified neural",
            "Verify claims without neural proofs.",
        ),
        (
            deleted.len(),
            "deleted proof(s)",
            "Restore the deleted proofs.",
        ),
    ];
    let problems: usize = categories.iter().map(|(count, _, _)| count).sum();
    if strict && problems > 0 {
        let mut counts = Vec::new();
        let mut advice = Vec::new();
        for (count, label, remedy) in categories {
            if count > 0 {
                counts.push(format!("{count} {label}"));
                advice.push(remedy);
            }
        }
        return Err(CliError::Other {
            message: format!(
                "{problems} freshness problem(s): {}. {}",
                counts.join(", "),
                advice.join(" ")
            ),
            exit_code: 1,
        });
    }
    if problems == 0 {
        if unknown == 0 && inconclusive == 0 && fresh > 0 {
            println!();
            println!("ok: all verification-bearing annotations are fresh.");
        } else {
            println!("0 stale, {} unverified.", unknown + inconclusive);
        }
    }
    Ok(())
}

fn method_name(method: VerifyMethod) -> &'static str {
    match method {
        VerifyMethod::Neural => "neural",
        VerifyMethod::Test => "test",
        VerifyMethod::Full => "full",
    }
}

/// Evidence left behind by a removed or renamed annotation.
fn orphan_proof_ids(ws: &Workspace, owners: &ProofOwners<'_>) -> CliResult<Vec<String>> {
    let dir = ws.aristo_dir().join("proofs");
    if !dir.try_exists()? {
        return Ok(Vec::new());
    }
    let mut orphans = Vec::new();
    for path in apply::collect_proof_files(&dir)? {
        if !owners.contains_key(&path) {
            let stem = path.file_stem().unwrap_or_default().to_string_lossy();
            orphans.push(stem.replace("__", ":"));
        }
    }
    orphans.sort();
    Ok(orphans)
}

#[aristo::intent(
    "`aristo verify --pop-next` is the worker-facing API: it atomically \
     claims one pending task from `.aristo/verify-queue/pending/`, prints \
     the task body (TOML) to stdout, and exits 0. When the queue is \
     genuinely drained, it prints nothing and still exits 0 — the caller \
     distinguishes 'drained' from 'task body' by checking whether stdout \
     is empty. A refactor that printed a sentinel string (e.g., 'empty') \
     on a drained queue would collide with any task content; a refactor \
     that exited non-zero would force every worker to special-case the \
     happy path. Print-or-empty is the contract.",
    verify = "neural",
    id = "verify_pop_next_prints_task_or_empty_exit_zero"
)]
fn run_pop_next(ws: &Workspace) -> CliResult<()> {
    let qdir = pipeline::queue::QueueDir::for_pipeline(ws, pending::PIPELINE_NAME);
    if !qdir.pending_dir().is_dir() {
        return Ok(());
    }
    let _lock = pending::QueueLock::acquire(&qdir)?;
    match pipeline::queue::pop_next(&qdir)? {
        Some(task) => {
            // stdout: the task body verbatim. Workers parse this as TOML
            // (matching the VerifyTask schema).
            print!("{}", task.content);
            Ok(())
        }
        None => Ok(()),
    }
}

#[aristo::intent(
    "`aristo verify --queue-status` is a non-destructive peek: it prints \
     `pending: N` and `claimed: M` to stdout and exits 0. Unlike \
     `--pop-next`, it does not claim any entry.",
    verify = "neural",
    id = "verify_queue_status_is_non_destructive_peek"
)]
fn run_queue_status(ws: &Workspace) -> CliResult<()> {
    let qdir = pipeline::queue::QueueDir::for_pipeline(ws, pending::PIPELINE_NAME);
    let status = pipeline::queue::queue_status(&qdir)?;
    println!("pending: {}", status.pending);
    println!("claimed: {}", status.claimed);
    Ok(())
}

#[derive(Default, Debug)]
struct Stats {
    /// Annotations with `verify = false`: documentation only, skipped
    /// without invoking any skill or updating status.
    skipped_doc_only: usize,
    /// Annotations already in a clean verified state, skipped because
    /// `--rerun` was not passed (default policy; --rerun overrides).
    skipped_clean: usize,
}

fn emit_summary(stats: &Stats, pending_neural: usize) {
    let total_skipped = stats.skipped_doc_only + stats.skipped_clean;
    let reason: String = match (stats.skipped_doc_only, stats.skipped_clean) {
        (_, 0) => "documentation-only".to_string(),
        (0, _) => "already in a clean verified state".to_string(),
        (d, c) => format!("{d} documentation-only, {c} already clean"),
    };
    println!("ok: 0 annotations verified, {total_skipped} skipped ({reason}).");
    if pending_neural > 0 {
        let word = if pending_neural == 1 {
            "entry"
        } else {
            "entries"
        };
        println!(
            "→ {pending_neural} {word} pending neural verification — enqueued under .aristo/verify-queue/pending/."
        );
        println!(
            "  In Claude Code (or another agent with the aristo-verify skill installed), run:"
        );
        println!("    /aristo-verify");
        println!(
            "  to produce verdicts for each pending entry. The skill writes .aristo/proofs/<id>.proof"
        );
        println!(
            "  files; run `aristo verify --apply-verdicts` to validate and apply them to the index."
        );
    }
}

fn parse_filters(filter_strings: &[String]) -> CliResult<Vec<Filter>> {
    let mut out = Vec::with_capacity(filter_strings.len());
    for raw in filter_strings {
        let f: Filter = raw.parse().map_err(|e| CliError::Other {
            message: format!("{e}"),
            exit_code: 2,
        })?;
        out.push(f);
    }
    Ok(out)
}

fn matches_all(id: &AnnotationId, entry: &IndexEntry, filters: &[Filter]) -> bool {
    filters.iter().all(|f| matches_filter(id, entry, f))
}

fn matches_filter(id: &AnnotationId, entry: &IndexEntry, f: &Filter) -> bool {
    match f {
        Filter::Id(wants) => wants.iter().any(|w| id.as_str() == w),
        // verify ignores the optional line_range (introduced by slice
        // 27.7 for critique scope; verify's "verify everything in this
        // file" semantic is unchanged).
        Filter::File { path, .. } => file_of(entry) == path,
        Filter::Parent(wants) => match parent_ids(entry) {
            Some(ids) => wants.iter().any(|w| ids.any_match(w)),
            None => false,
        },
        Filter::Status(wants) => {
            let label = crate::commands::show::status_label(status_of(entry));
            wants.iter().any(|w| label == w)
        }
    }
}

fn file_of(entry: &IndexEntry) -> &str {
    match entry {
        IndexEntry::Intent(e) => &e.file,
        IndexEntry::Assume(e) => &e.file,
    }
}

fn status_of(entry: &IndexEntry) -> Status {
    match entry {
        IndexEntry::Intent(e) => e.status,
        IndexEntry::Assume(e) => e.status,
    }
}

trait ParentMatch {
    fn any_match(&self, want: &str) -> bool;
}

impl ParentMatch for aristo_core::index::ParentLink {
    fn any_match(&self, want: &str) -> bool {
        self.iter().any(|p| p.as_str() == want)
    }
}

fn parent_ids(entry: &IndexEntry) -> Option<&aristo_core::index::ParentLink> {
    match entry {
        IndexEntry::Intent(e) => e.parent.as_ref(),
        IndexEntry::Assume(e) => e.parent.as_ref(),
    }
}

#[aristo::intent(
    "`assume` entries have no `verify` field by design — they describe \
     external trust (OS guarantees, library invariants, environment \
     contracts), not properties of THIS code, so there is no internal \
     method that could verify them. They take the same \
     skip-without-verification path the dispatcher uses for opt-out \
     intents, so neither needs a verification skill. A refactor that \
     tries to verify assumes would either invent a verification \
     semantic the design rejects or fail trying.",
    verify = "neural",
    id = "verify_assumes_are_documentation_only_by_design"
)]
#[aristo::intent(
    "Bool(true) resolves through the project's [verify].default_method \
     and falls back to the default (\"test\") when absent. \
     A refactor that hard-codes either side would silently change \
     verification depth for every annotation that opted into the \
     project default — those are precisely the entries where the \
     author deferred to project policy, so a silent override defeats \
     the deferral.",
    verify = "neural",
    id = "verify_bool_true_resolves_through_project_default"
)]
fn resolve_verify_level(entry: &IndexEntry, cfg: &ConfigFile) -> VerifyLevel {
    let raw = match entry {
        IndexEntry::Intent(e) => e.verify,
        IndexEntry::Assume(_) => return VerifyLevel::Bool(false),
    };
    match raw {
        VerifyLevel::Bool(true) => match cfg.verify.default_method {
            Some(m) => VerifyLevel::Method(m),
            None => VerifyLevel::Method(VerifyMethod::Test), // the default
        },
        other => other,
    }
}

/// Would this entry reach the canon-verify dispatcher if it weren't
/// being skipped? True only for canon-bound (`aristos:` / `kanon:`)
/// entries resolving to `verify="full"` — the same predicate pair the
/// dispatcher itself applies (`partition_full` + the Full arm). Used
/// to scope the zero-dispatch warning: neural/test/doc-only skips can
/// never explain an empty canon dispatch set, so counting them would
/// fire the warning in workspaces that legitimately dispatch nothing.
fn counts_toward_canon_dispatch(id: &AnnotationId, entry: &IndexEntry, cfg: &ConfigFile) -> bool {
    id.is_canon_bound()
        && matches!(
            resolve_verify_level(entry, cfg),
            VerifyLevel::Method(VerifyMethod::Full)
        )
}

#[aristo::intent(
    "An entry is skipped iff (1) its status is in the terminal set \
     {Verified, Tested, Neural, Counterexample, Inconclusive} AND \
     (2) its on-disk .proof file still passes the mechanical \
     validator against the current index + source. The validator \
     is the source of truth for 'still applicable'; the status flag \
     is a cache. Reading only the flag would miss ground drift in \
     existing proofs (cited code rewritten, cited intent's text \
     changed) — invisible until the next --apply-verdicts cycle. \
     Re-running the validator at list time is bounded by the count \
     of terminal entries, which is the workload we are trying to skip.",
    verify = "test",
    id = "verify_skip_consults_validator_not_just_status"
)]
fn skip_because_proof_still_holds(
    id: &AnnotationId,
    entry: &IndexEntry,
    ws: &Workspace,
    index: &IndexFile,
) -> bool {
    if !is_terminal_status(status_of(entry)) {
        return false;
    }
    let path = pending::proof_path_for(ws, id);
    if !path.is_file() {
        // Terminal status but no proof file → inconsistency. Force re-verify.
        return false;
    }
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return false;
    };
    let Ok(pf) = ProofFile::parse(&raw) else {
        return false;
    };
    validator::validate(id, &pf, index, &ws.root).is_empty()
}

fn is_terminal_status(s: Status) -> bool {
    matches!(
        s,
        Status::Verified
            | Status::Tested
            | Status::Neural
            | Status::Counterexample
            | Status::Inconclusive
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use aristo_core::index::{IntentEntry, Sha256};

    fn intent(id: &str, verify: VerifyLevel, status: Status) -> (AnnotationId, IndexEntry) {
        let zero = Sha256::from_bytes(b"");
        (
            AnnotationId::parse(id).unwrap(),
            IndexEntry::Intent(IntentEntry {
                text: "x".to_string(),
                verify,
                status,
                text_hash: zero.clone(),
                body_hash: zero,
                file: "src/x.rs".to_string(),
                site: "fn x (line 1)".to_string(),
                covered_region: aristo_core::index::CoveredRegion::Function,
                binding: aristo_core::index::BindingState::Local,
                parent: None,
                last_critiqued_at_text_hash: None,
                last_critique_finding_count: None,
            }),
        )
    }

    #[test]
    fn counts_toward_canon_dispatch_only_for_canon_bound_full() {
        let cfg = ConfigFile::default();
        // Neural — never counts, even canon-bound.
        let (id, entry) = intent(
            "aristos:foo",
            VerifyLevel::Method(VerifyMethod::Neural),
            Status::Neural,
        );
        assert!(!counts_toward_canon_dispatch(&id, &entry, &cfg));
        // Full but local (non-canon) id — the dispatcher would route it
        // to the deferred non-canon path, not canon-verify.
        let (id, entry) = intent(
            "local_full",
            VerifyLevel::Method(VerifyMethod::Full),
            Status::Unknown,
        );
        assert!(!counts_toward_canon_dispatch(&id, &entry, &cfg));
        // Canon-bound + full — counts.
        let (id, entry) = intent(
            "aristos:foo",
            VerifyLevel::Method(VerifyMethod::Full),
            Status::Unknown,
        );
        assert!(counts_toward_canon_dispatch(&id, &entry, &cfg));
    }

    #[test]
    fn counts_toward_canon_dispatch_resolves_bool_true_through_project_default() {
        // verify=true defers to the project default — a default of
        // "full" makes a canon-bound entry count; the "test"
        // fallback does not.
        let (id, entry) = intent("kanon:bar", VerifyLevel::Bool(true), Status::Unknown);
        let mut cfg = ConfigFile::default();
        cfg.verify.default_method = Some(VerifyMethod::Full);
        assert!(counts_toward_canon_dispatch(&id, &entry, &cfg));
        let cfg = ConfigFile::default();
        assert!(!counts_toward_canon_dispatch(&id, &entry, &cfg));
    }

    #[test]
    fn bool_true_resolves_to_project_default_method_when_set() {
        let (_, entry) = intent("foo", VerifyLevel::Bool(true), Status::Unknown);
        let mut cfg = ConfigFile::default();
        cfg.verify.default_method = Some(VerifyMethod::Full);
        assert_eq!(
            resolve_verify_level(&entry, &cfg),
            VerifyLevel::Method(VerifyMethod::Full)
        );
    }

    #[test]
    fn bool_true_falls_back_to_test_when_no_project_default() {
        let (_, entry) = intent("foo", VerifyLevel::Bool(true), Status::Unknown);
        let cfg = ConfigFile::default();
        assert_eq!(
            resolve_verify_level(&entry, &cfg),
            VerifyLevel::Method(VerifyMethod::Test)
        );
    }

    #[test]
    fn bool_false_resolves_to_bool_false() {
        let (_, entry) = intent("foo", VerifyLevel::Bool(false), Status::Unknown);
        let cfg = ConfigFile::default();
        assert_eq!(resolve_verify_level(&entry, &cfg), VerifyLevel::Bool(false));
    }

    #[test]
    fn terminal_statuses_include_counterexample_and_inconclusive() {
        // Both terminal verdict statuses must be in the terminal set —
        // otherwise the skip logic re-runs them every verify cycle
        // (GAPs 2 and 3 of the proof-lifecycle audit).
        for s in [
            Status::Verified,
            Status::Tested,
            Status::Neural,
            Status::Counterexample,
            Status::Inconclusive,
        ] {
            assert!(
                is_terminal_status(s),
                "{s:?} must be considered terminal-clean"
            );
        }
    }

    #[test]
    fn non_terminal_statuses_force_reverify() {
        for s in [
            Status::Unknown,
            Status::Stale,
            Status::Orphan,
            Status::Forged,
            Status::PendingDeepen,
        ] {
            assert!(
                !is_terminal_status(s),
                "{s:?} must NOT be terminal-clean — needs (re-)verify"
            );
        }
    }
}
