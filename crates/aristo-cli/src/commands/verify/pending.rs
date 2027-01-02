//! Verify pipeline's per-entry task production.
//!
//! `aristo verify` (without `--apply-verdicts` / `--submit-verdict` /
//! `--pop-next`) iterates the index, decides which entries need neural
//! verification, and writes one task file per id under
//! `.aristo/verify-queue/pending/<id>.toml` via [`pipeline::queue::enqueue`].
//!
//! Workers (subagents spawned by the `aristo-verify` skill's neural arm)
//! call `aristo verify --pop-next` to atomically claim one task at a time.
//! See [`crate::pipeline::queue`] for the directory layout + race-safety
//! guarantees.

use std::fs;

use aristo_core::index::{AnnotationId, IndexEntry, IndexFile, Sha256};
use aristo_core::proof::ProofFile;
use serde::{Deserialize, Serialize};

use crate::commands::verify::validator::MAX_REPAIR_ATTEMPTS;
use crate::pipeline::queue::{self, QueueDir};
use crate::{CliError, CliResult, Workspace};

/// The verify pipeline's name in `.aristo/<pipeline>-queue/`. Used by
/// every per-pipeline call site so a typo here doesn't fragment the queue
/// across siblings.
pub(crate) const PIPELINE_NAME: &str = "verify";

/// The shared queue uses atomic rename for competing pops. Also serialize
/// dispatch, pop and completion: otherwise a pop between a claim check and
/// enqueue can give two workers the same id (or even claim the temp file).
pub(super) struct QueueLock {
    _file: fs::File,
}

impl QueueLock {
    #[aristo::intent(
        "The verify queue lock is an OS file lock held as long as the \
         returned guard. The OS releases it when the process exits, even \
         after Ctrl-C or a crash, so an interrupted command never leaves the \
         queue locked. A command that finds the lock held waits for the \
         holder instead of giving up after a fixed time.",
        verify = "test",
        id = "verify_queue_lock_releases_on_exit"
    )]
    pub(super) fn acquire(qdir: &QueueDir) -> CliResult<Self> {
        fs::create_dir_all(qdir.root())?;
        let path = qdir.root().join("queue.lock");
        let file = fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)?;
        match fs4::FileExt::try_lock(&file) {
            Ok(()) => {}
            Err(fs4::TryLockError::WouldBlock) => {
                eprintln!("waiting for the verify queue lock at {}", path.display());
                fs4::FileExt::lock(&file)?;
            }
            Err(fs4::TryLockError::Error(e)) => return Err(e.into()),
        }
        Ok(Self { _file: file })
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct VerifyTask {
    pub id: String,
    pub text: String,
    pub file: String,
    pub site: String,
    pub text_hash: Sha256,
    pub body_hash: Sha256,
    /// Carried-over attempts count from a prior rejected `.proof` file
    /// for this id, if any. The skill orchestrator instructs subagents
    /// to emit `attempts = prior_attempts + 1`, so the validator's
    /// K-bounded repair budget actually accumulates across re-spawns
    /// rather than resetting to 1 every run.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub prior_attempts: u32,
}

fn is_zero_u32(n: &u32) -> bool {
    *n == 0
}

#[aristo::intent(
    "At most one pending or claimed verify task exists per id. A broad \
     rerun leaves live workers alone; only changed source or an explicit \
     single-id rerun supersedes a claim.",
    verify = "test",
    id = "verify_dispatch_preserves_one_task_per_id"
)]
pub(super) fn dispatch(
    ws: &Workspace,
    index: &IndexFile,
    ids: &[&AnnotationId],
    reclaim: bool,
) -> CliResult<usize> {
    if ids.is_empty() && !ws.aristo_dir().join("pending-neural.toml").is_file() {
        return Ok(0);
    }
    let qdir = QueueDir::for_pipeline(ws, PIPELINE_NAME);
    let _lock = QueueLock::acquire(&qdir)?;
    migrate_legacy_pending_if_present(ws, index)?;
    enqueue_pending(ws, index, ids, reclaim)
}

#[aristo::intent(
    "Each pending verify task is a request from the SDK to the in-agent \
     skill, not a result the SDK reads back. The SDK writes it to the \
     verify queue and consumes verdicts only through the submit path, \
     after the validator gates them. A refactor that has the SDK process \
     its own queue directly would erase the CLI/agent split the queue \
     exists to enforce.",
    verify = "neural",
    id = "pending_neural_file_is_sdk_to_agent_request_not_a_result"
)]
fn enqueue_pending(
    ws: &Workspace,
    index: &IndexFile,
    ids: &[&AnnotationId],
    reclaim: bool,
) -> CliResult<usize> {
    let qdir = QueueDir::for_pipeline(ws, PIPELINE_NAME);
    qdir.ensure_dirs()?;
    let mut budget_exhausted: Vec<&AnnotationId> = Vec::new();
    let mut pending_count = 0usize;
    for id in ids {
        let Some(entry) = index.entries.get(*id) else {
            continue;
        };
        let prior_attempts = read_prior_attempts(ws, id);
        if prior_attempts >= MAX_REPAIR_ATTEMPTS {
            budget_exhausted.push(id);
            continue;
        }
        let task = VerifyTask {
            id: id.as_str().to_string(),
            text: entry_text(entry).to_string(),
            file: entry_file(entry).to_string(),
            site: entry_site(entry).to_string(),
            text_hash: entry_text_hash(entry).clone(),
            body_hash: entry_body_hash(entry).clone(),
            prior_attempts,
        };
        let task_toml = toml::to_string_pretty(&task).map_err(|e| CliError::Other {
            message: format!("serializing verify-queue task {}: {e}", id.as_str()),
            exit_code: 1,
        })?;
        let claimed = qdir.claimed_path(id);
        if claimed.is_file() {
            if !reclaim && claim_matches(&qdir, id, &task.text_hash, &task.body_hash)? {
                eprintln!("  • {id}: already claimed; {}", reclaim_hint(id));
                continue;
            }
            queue::submit_done(&qdir, id)?;
            eprintln!("  • {id}: reclaimed; use `aristo verify --pop-next` for the new task");
        }
        let pending = qdir.pending_path(id);
        // Report pending work, not writes. An identical task already counts.
        if !pending.is_file() || fs::read_to_string(pending)? != task_toml {
            queue::enqueue(&qdir, id, &task_toml)?;
        }
        pending_count += 1;
        if prior_attempts > 0 {
            eprintln!("  • {id}: {}", attempt_hint(ws, id, prior_attempts + 1));
        }
    }
    if !budget_exhausted.is_empty() {
        warn_budget_exhausted(ws, &budget_exhausted);
    }
    Ok(pending_count)
}

pub(super) fn claim_matches(
    qdir: &QueueDir,
    id: &AnnotationId,
    text_hash: &Sha256,
    body_hash: &Sha256,
) -> CliResult<bool> {
    let raw = fs::read_to_string(qdir.claimed_path(id))?;
    Ok(toml::from_str::<VerifyTask>(&raw).is_ok_and(|task| {
        task.id == id.as_str() && &task.text_hash == text_hash && &task.body_hash == body_hash
    }))
}

pub(super) fn reclaim_hint(id: &AnnotationId) -> String {
    format!("only after the worker stops, reclaim with `aristo verify --rerun --filter id={id}`")
}

#[aristo::intent(
    "If a legacy `.aristo/pending-neural.toml` (single-file format from \
     v0.0.6) is present, expand each entry into per-id queue files under \
     `.aristo/verify-queue/pending/` and delete the legacy file. Runs at \
     the start of every `aristo verify` invocation. Idempotent: a second \
     run with no legacy file is a no-op. Single-pass migration — there \
     is no compat shim that re-reads the legacy format on subsequent \
     runs.",
    verify = "test",
    id = "verify_migrates_legacy_pending_neural_toml_to_queue"
)]
fn migrate_legacy_pending_if_present(ws: &Workspace, index: &IndexFile) -> CliResult<()> {
    let legacy_path = ws.aristo_dir().join("pending-neural.toml");
    if !legacy_path.is_file() {
        return Ok(());
    }
    let raw = fs::read_to_string(&legacy_path)?;
    #[derive(Deserialize)]
    struct LegacyFile {
        #[allow(dead_code)]
        schema_version: u32,
        pending: Vec<VerifyTask>,
    }
    let parsed: LegacyFile = match toml::from_str(&raw) {
        Ok(p) => p,
        Err(e) => {
            eprintln!(
                "warning: legacy {} failed to parse ({e}); deleting it. \
                 Run `aristo verify` again to re-populate the new queue.",
                legacy_path.display()
            );
            let _ = fs::remove_file(&legacy_path);
            return Ok(());
        }
    };
    let ids: Vec<_> = parsed
        .pending
        .iter()
        .filter_map(|task| AnnotationId::parse(&task.id).ok())
        .collect();
    enqueue_pending(ws, index, &ids.iter().collect::<Vec<_>>(), false)?;
    let _ = fs::remove_file(&legacy_path);
    eprintln!(
        "note: migrated legacy `.aristo/pending-neural.toml` to \
         `.aristo/verify-queue/pending/` (one task per file)."
    );
    Ok(())
}

#[aristo::intent(
    "Prior attempts for an id come from the existing `.aristo/proofs/\
     <id>.proof` file (if any), parsed once to extract verdict.attempts. \
     Carrying this across re-spawns activates the K-bounded repair \
     budget that a per-spawn reset would otherwise never exercise: each \
     fresh subagent invocation writing attempts=1 means a hard-to-verify \
     intent can re-spawn indefinitely without ever hitting the cap. Reading from \
     the rejected proof on disk is the only persistence channel \
     available — the SDK doesn't track per-entry attempt history \
     elsewhere.",
    verify = "test",
    id = "pending_carries_prior_attempts_from_existing_proof"
)]
fn read_prior_attempts(ws: &Workspace, id: &AnnotationId) -> u32 {
    let path = proof_path_for(ws, id);
    if !path.is_file() {
        return 0;
    }
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return 0;
    };
    let Ok(pf) = ProofFile::parse(&raw) else {
        return 0;
    };
    pf.verdict.attempts
}

pub(crate) fn proof_path_for(ws: &Workspace, id: &AnnotationId) -> std::path::PathBuf {
    let filename = format!("{}.proof", id.as_str().replace(':', "__"));
    ws.aristo_dir().join("proofs").join(filename)
}

pub(crate) fn proof_bak_path_for(ws: &Workspace, id: &AnnotationId) -> std::path::PathBuf {
    let filename = format!("{}.proof.bak", id.as_str().replace(':', "__"));
    ws.aristo_dir().join("proofs").join(filename)
}

#[aristo::intent(
    "The previous proof remains the active evidence throughout a rerun, \
     even if the worker fails. Only a validated replacement may supersede \
     it; making the single-deep backup never removes the active proof.",
    verify = "test",
    id = "pending_backs_up_existing_proof_on_rerun"
)]
pub(super) fn backup_existing_proof(ws: &Workspace, id: &AnnotationId) {
    let src = proof_path_for(ws, id);
    if !src.is_file() {
        return;
    }
    let bak = proof_bak_path_for(ws, id);
    // Best-effort: failures here shouldn't abort the verify pipeline.
    let _ = std::fs::copy(&src, &bak);
}

/// `--rerun` re-checks an entry, and its attempts still add up. So whoever
/// dispatches one again reads which attempt it is and what starts over.
fn attempt_hint(ws: &Workspace, id: &AnnotationId, attempt: u32) -> String {
    let last = if attempt == MAX_REPAIR_ATTEMPTS {
        ", the last one"
    } else {
        ""
    };
    format!(
        "attempt {attempt} of {MAX_REPAIR_ATTEMPTS}{last}. `--rerun` doesn't reset the count; \
         to start over, delete {} first",
        proof_name(ws, id)
    )
}

/// True when another dispatch of this entry would be refused.
pub(crate) fn budget_is_exhausted(ws: &Workspace, id: &AnnotationId) -> bool {
    read_prior_attempts(ws, id) >= MAX_REPAIR_ATTEMPTS
}

/// The two steps that start a spent budget over.
pub(crate) fn start_over_hint(ws: &Workspace, id: &AnnotationId) -> String {
    format!(
        "delete {}, then run `aristo verify --filter id={id}`",
        proof_name(ws, id)
    )
}

/// The proof's path from the workspace root, as a person would type it.
fn proof_name(ws: &Workspace, id: &AnnotationId) -> String {
    let path = proof_path_for(ws, id);
    path.strip_prefix(&ws.root)
        .unwrap_or(&path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn warn_budget_exhausted(ws: &Workspace, ids: &[&AnnotationId]) {
    eprintln!();
    eprintln!(
        "⚠  {} annotation(s) have exhausted the repair budget ({} attempts) and \
         will not be dispatched again, also not with `--rerun`:",
        ids.len(),
        MAX_REPAIR_ATTEMPTS
    );
    for id in ids {
        eprintln!("    {id}");
        eprintln!("      to start over, {}", start_over_hint(ws, id));
    }
    eprintln!();
    eprintln!(
        "    The proof file records why the last attempt failed. Read it and fix \
         that first, because deleting it starts the count at 0."
    );
}

fn entry_text(e: &IndexEntry) -> &str {
    match e {
        IndexEntry::Intent(x) => &x.text,
        IndexEntry::Assume(x) => &x.text,
    }
}
fn entry_file(e: &IndexEntry) -> &str {
    match e {
        IndexEntry::Intent(x) => &x.file,
        IndexEntry::Assume(x) => &x.file,
    }
}
fn entry_site(e: &IndexEntry) -> &str {
    match e {
        IndexEntry::Intent(x) => &x.site,
        IndexEntry::Assume(x) => &x.site,
    }
}
fn entry_text_hash(e: &IndexEntry) -> &Sha256 {
    match e {
        IndexEntry::Intent(x) => &x.text_hash,
        IndexEntry::Assume(x) => &x.text_hash,
    }
}
fn entry_body_hash(e: &IndexEntry) -> &Sha256 {
    match e {
        IndexEntry::Intent(x) => &x.body_hash,
        IndexEntry::Assume(x) => &x.body_hash,
    }
}
