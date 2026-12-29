//! Directory-backed task queue with atomic-claim semantics.
//!
//! Layout per pipeline:
//!
//! ```text
//! .aristo/<pipeline>-queue/
//!   pending/       <- tasks waiting to be claimed
//!     <id>.toml
//!   claimed/       <- tasks claimed by a worker; in-flight
//!     <id>.toml
//! ```
//!
//! Claim semantics use POSIX rename atomicity. Two workers calling
//! `pop_next` concurrently against the same pending entry are race-safe:
//! `fs::rename(pending/<id>.toml → claimed/<id>.toml)` either succeeds
//! (the worker holds the claim) or fails with `ENOENT` (another worker
//! got there first). The loser retries with another entry.
//!
//! Successfully submitted tasks are removed from `claimed/`. A worker
//! that crashes mid-task leaves its entry in `claimed/`; the reaper
//! (`reap_stale_claims`) moves entries older than a threshold back to
//! `pending/` for re-dispatch.

use std::fmt::Write as _;
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use aristo_core::index::AnnotationId;

use crate::commands::index::atomic_write;
use crate::{CliError, CliResult, Workspace};

/// Per-pipeline queue paths. Constructed once per command invocation;
/// holds no mutable state itself.
pub(crate) struct QueueDir {
    root: PathBuf,
}

impl QueueDir {
    /// Locate the queue for `<pipeline>` under `.aristo/`. Does NOT create
    /// the directories — callers that may write must call
    /// [`ensure_dirs`] first.
    pub(crate) fn for_pipeline(ws: &Workspace, pipeline: &str) -> Self {
        Self {
            root: ws.aristo_dir().join(format!("{pipeline}-queue")),
        }
    }

    #[allow(dead_code, reason = "scheduled use in future status/reap commands")]
    pub(crate) fn root(&self) -> &PathBuf {
        &self.root
    }

    pub(crate) fn pending_dir(&self) -> PathBuf {
        self.root.join("pending")
    }

    pub(crate) fn claimed_dir(&self) -> PathBuf {
        self.root.join("claimed")
    }

    /// Create `pending/` and `claimed/` if missing. Idempotent. Call
    /// before any writes; reads can skip this — a missing directory
    /// is treated as an empty queue.
    pub(crate) fn ensure_dirs(&self) -> CliResult<()> {
        fs::create_dir_all(self.pending_dir())?;
        fs::create_dir_all(self.claimed_dir())?;
        Ok(())
    }

    #[aristo::intent(
        "Distinct ids get distinct task files, even where the file system \
         ignores case. Lowercase letters, digits and `_` are kept and every \
         other byte is written as `%XX` in uppercase hex; ids never contain \
         `%`, so the mapping is reversible. An id that would spell a Windows \
         device name such as `aux` has its first letter escaped.",
        verify = "test",
        id = "queue_task_files_are_one_per_id"
    )]
    fn task_filename(id: &AnnotationId) -> String {
        let mut stem = String::new();
        for b in id.as_str().bytes() {
            if b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' {
                stem.push(char::from(b));
            } else {
                let _ = write!(stem, "%{b:02X}");
            }
        }
        if is_windows_device_name(&stem) {
            let first = stem.remove(0);
            stem.insert_str(0, &format!("%{:02X}", u32::from(first)));
        }
        format!("{stem}.toml")
    }

    pub(crate) fn pending_path(&self, id: &AnnotationId) -> PathBuf {
        self.pending_dir().join(Self::task_filename(id))
    }

    pub(crate) fn claimed_path(&self, id: &AnnotationId) -> PathBuf {
        self.claimed_dir().join(Self::task_filename(id))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct QueueStatus {
    pub pending: usize,
    pub claimed: usize,
}

/// One claimed task: the path to the task file in `claimed/` and the
/// task content. Callers process the task and then call
/// [`submit_done`] (success) or [`requeue`] (retry).
#[derive(Debug)]
pub(crate) struct ClaimedTask {
    #[allow(
        dead_code,
        reason = "consumed by reaper / status commands in later slices"
    )]
    pub id: AnnotationId,
    #[allow(
        dead_code,
        reason = "consumed by reaper / status commands in later slices"
    )]
    pub path: PathBuf,
    pub content: String,
}

#[aristo::intent(
    "Each pipeline's queue lives at `.aristo/<pipeline>-queue/` — a sibling \
     directory per pipeline name. Verify and critique get distinct \
     subdirectories; a worker for one pipeline cannot accidentally claim \
     a task from the other. A refactor that consolidated to a single \
     shared queue would lose this isolation; per-pipeline workers would \
     need additional tagging at every pop site, and a mis-tag would \
     dispatch the wrong validator at submit time.",
    verify = "test",
    id = "queue_dir_is_per_pipeline_namespace"
)]
pub(crate) fn enqueue(qdir: &QueueDir, id: &AnnotationId, task_toml: &str) -> CliResult<()> {
    qdir.ensure_dirs()?;
    let path = qdir.pending_path(id);
    atomic_write(&path, task_toml)
}

#[aristo::intent(
    "`pop_next` atomically claims one pending entry by renaming \
     `pending/<id>.toml` → `claimed/<id>.toml`. Two workers racing on the \
     same entry cannot both succeed: POSIX rename guarantees the source \
     path disappears after the first call returns, so the loser sees \
     ENOENT and tries the next entry from a freshly-listed pending/. The \
     function returns Ok(None) ONLY when a fresh listing of pending/ \
     turns up empty (queue genuinely drained); a non-empty listing where \
     every entry was claimed by others triggers a re-list, not a None \
     return. A refactor that short-circuits to None on first ENOENT \
     would falsely report 'queue drained' under concurrent load.",
    verify = "neural",
    id = "pop_next_uses_atomic_rename_for_race_safety"
)]
#[aristo::assume(
    "POSIX rename(2) is atomic on a single local filesystem (APFS, ext4, \
     NTFS via Windows). On networked filesystems (NFS) atomicity is not \
     guaranteed by POSIX, and our race-safety claim does not hold there. \
     Aristo runs on a developer's local workspace; NFS-mounted .aristo/ \
     is out of scope.",
    id = "posix_rename_is_atomic_on_local_filesystem"
)]
#[aristo::assume(
    "The pending/ and claimed/ subdirectories share the same parent (the \
     queue root under `.aristo/<pipeline>-queue/`), so cross-filesystem \
     rename (EXDEV) is structurally impossible. A refactor that moved \
     claimed/ to a different filesystem (e.g., tmpfs) would break the \
     atomic claim by silently changing rename(2) semantics to copy+delete.",
    id = "pending_and_claimed_share_parent_filesystem"
)]
pub(crate) fn pop_next(qdir: &QueueDir) -> CliResult<Option<ClaimedTask>> {
    let pending = qdir.pending_dir();
    let claimed = qdir.claimed_dir();
    if !pending.is_dir() {
        return Ok(None);
    }
    qdir.ensure_dirs()?;
    loop {
        let read = match fs::read_dir(&pending) {
            Ok(r) => r,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let mut saw_any = false;
        for entry in read {
            let entry = match entry {
                Ok(e) => e,
                Err(_) => continue,
            };
            let src = entry.path();
            if !src.is_file() || !is_task_file(&entry.file_name()) {
                continue;
            }
            saw_any = true;
            let Some(fname) = src.file_name() else {
                continue;
            };
            let dst = claimed.join(fname);
            match fs::rename(&src, &dst) {
                Ok(()) => {
                    let content = fs::read_to_string(&dst)?;
                    let fname = fname.to_string_lossy();
                    let (id, path) = match id_queued_under_old_name(&content, &fname) {
                        Some(id) => {
                            let path = qdir.claimed_path(&id);
                            if qdir.pending_path(&id).exists() || path.exists() {
                                // A task under the id's current name, pending or
                                // claimed, supersedes this old-named copy.
                                fs::remove_file(&dst)?;
                                continue;
                            }
                            fs::rename(&dst, &path)?;
                            (id, path)
                        }
                        None => (parse_id_from_filename(&fname)?, dst),
                    };
                    return Ok(Some(ClaimedTask { id, path, content }));
                }
                Err(e) if e.kind() == ErrorKind::NotFound => continue, // lost the race; try next
                Err(e) => return Err(e.into()),
            }
        }
        if !saw_any {
            return Ok(None);
        }
        // Every entry we saw was claimed by another worker mid-iteration.
        // Re-list — the queue may now be genuinely empty or may have grown
        // since the iterator snapshot.
    }
}

#[aristo::intent(
    "Once a task's artifact has been validated and written, `submit_done` \
     removes the entry from `claimed/`. A double-call is safe (idempotent: \
     NotFound is treated as success — the task is already done). A refactor \
     that errored on missing claimed file would make repeat submits visible \
     as failures when in fact the work landed cleanly.",
    verify = "test",
    id = "submit_done_is_idempotent_on_missing_claimed"
)]
pub(crate) fn submit_done(qdir: &QueueDir, id: &AnnotationId) -> CliResult<()> {
    let path = qdir.claimed_path(id);
    // A worker can finish the current task before the next pop sees its
    // old copy, and a result can arrive without a pop. Check the body:
    // the old name can also be a local id.
    let old_name = old_task_filename(id);
    if old_name != QueueDir::task_filename(id) {
        let old = qdir.pending_dir().join(&old_name);
        match fs::read_to_string(&old) {
            Ok(content) => {
                if id_queued_under_old_name(&content, &old_name).as_ref() == Some(id) {
                    remove_if_present(old)?;
                }
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    remove_if_present(path)
}

fn remove_if_present(path: PathBuf) -> CliResult<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

#[aristo::intent(
    "`requeue` moves a claimed entry back to `pending/` so it can be \
     re-popped by the next available worker. Used by the stale-claim \
     reaper and by the submit path when a worker explicitly cancels. \
     Overwrites any existing `pending/<id>.toml` (which shouldn't exist \
     in normal flow but may if the reaper ran while another worker was \
     also re-enqueuing) — last-write-wins is acceptable because the \
     payload is the same task description, not per-attempt state.",
    verify = "test",
    id = "requeue_moves_claimed_back_to_pending"
)]
#[allow(
    dead_code,
    reason = "consumed by reap_stale_claims / submit cancel paths"
)]
pub(crate) fn requeue(qdir: &QueueDir, id: &AnnotationId) -> CliResult<()> {
    let src = qdir.claimed_path(id);
    if !src.is_file() {
        return Ok(());
    }
    qdir.ensure_dirs()?;
    let dst = qdir.pending_path(id);
    // fs::rename overwrites the destination on POSIX; that's what we want.
    fs::rename(&src, &dst).map_err(Into::into)
}

#[aristo::intent(
    "Stale-claim reaper: scan `claimed/` for entries whose mtime is older \
     than `max_age` and `requeue` them. Returns the list of ids that were \
     moved so the caller can log. A crashed worker leaves its claim \
     behind; without the reaper, that entry would block forever until a \
     human noticed and intervened. The threshold is a budget: too short \
     and slow but valid work gets stolen mid-execution; too long and \
     dead claims sit unprocessed. Callers (typically the verify/critique \
     skill at startup) pick the threshold per-pipeline based on expected \
     per-task latency.",
    verify = "test",
    id = "reap_stale_claims_recovers_crashed_workers"
)]
#[allow(
    dead_code,
    reason = "scheduled use at skill startup once worker-crash recovery lands"
)]
pub(crate) fn reap_stale_claims(
    qdir: &QueueDir,
    max_age: Duration,
) -> CliResult<Vec<AnnotationId>> {
    let claimed = qdir.claimed_dir();
    if !claimed.is_dir() {
        return Ok(Vec::new());
    }
    let now = SystemTime::now();
    let mut reaped = Vec::new();
    for entry in fs::read_dir(&claimed)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() || !is_task_file(&entry.file_name()) {
            continue;
        }
        let mtime = entry.metadata()?.modified()?;
        let age = now.duration_since(mtime).unwrap_or(Duration::ZERO);
        if age < max_age {
            continue;
        }
        let Some(fname) = path.file_name() else {
            continue;
        };
        let id = parse_id_from_filename(fname.to_string_lossy().as_ref())?;
        requeue(qdir, &id)?;
        reaped.push(id);
    }
    Ok(reaped)
}

pub(crate) fn queue_status(qdir: &QueueDir) -> CliResult<QueueStatus> {
    Ok(QueueStatus {
        pending: count_files(&qdir.pending_dir())?,
        claimed: count_files(&qdir.claimed_dir())?,
    })
}

#[aristo::intent(
    "Only `<name>.toml` files whose name doesn't start with `.` are tasks. \
     Atomic-write staging files and other stray files in a queue directory \
     are never claimed, reaped or counted, so a pop cannot move a writer's \
     staging file.",
    verify = "test",
    id = "queue_ignores_non_task_files"
)]
fn is_task_file(name: &std::ffi::OsStr) -> bool {
    let name = name.to_string_lossy();
    name.ends_with(".toml") && !name.starts_with('.')
}

fn count_files(dir: &PathBuf) -> CliResult<usize> {
    if !dir.is_dir() {
        return Ok(0);
    }
    let mut n = 0;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.path().is_file() && is_task_file(&entry.file_name()) {
            n += 1;
        }
    }
    Ok(n)
}

fn parse_id_from_filename(fname: &str) -> CliResult<AnnotationId> {
    let stem = fname.strip_suffix(".toml").unwrap_or(fname);
    let id_str = decode_task_stem(stem);
    let invalid = |reason: String| CliError::Other {
        message: format!("queue file {fname:?} is not a valid annotation id: {reason}"),
        exit_code: 1,
    };
    let id_str = id_str.ok_or_else(|| invalid("bad escape".into()))?;
    AnnotationId::parse(&id_str).map_err(|e| invalid(e.to_string()))
}

fn old_task_filename(id: &AnnotationId) -> String {
    format!("{}.toml", id.as_str().replace(':', "__"))
}

#[aristo::intent(
    "A task file named by an earlier release, the id with `:` written as \
     `__`, is claimed for the id its body names, and the claim is filed \
     under that id's current name, so submitting it clears the claim. By \
     name alone, a `kanon:zero` task queued before an update pops as the \
     local id `kanon__zero`: critique drops it as removed from source, and \
     verify never clears its claim.",
    verify = "test",
    id = "queue_claims_tasks_queued_under_old_names"
)]
fn id_queued_under_old_name(content: &str, fname: &str) -> Option<AnnotationId> {
    #[derive(serde::Deserialize)]
    struct Head {
        id: String,
    }
    let id = AnnotationId::parse(&toml::from_str::<Head>(content).ok()?.id).ok()?;
    let old_name = old_task_filename(&id);
    (old_name == fname && QueueDir::task_filename(&id) != fname).then_some(id)
}

fn is_windows_device_name(stem: &str) -> bool {
    let b = stem.as_bytes();
    matches!(stem, "con" | "prn" | "aux" | "nul")
        || (b.len() == 4
            && (stem.starts_with("com") || stem.starts_with("lpt"))
            && b[3].is_ascii_digit())
}

fn decode_task_stem(encoded: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(encoded.len());
    let mut rest = encoded.as_bytes();
    while let Some((&b, tail)) = rest.split_first() {
        if b == b'%' {
            let hex = std::str::from_utf8(tail.get(..2)?).ok()?;
            bytes.push(u8::from_str_radix(hex, 16).ok()?);
            rest = &tail[2..];
        } else {
            bytes.push(b);
            rest = tail;
        }
    }
    String::from_utf8(bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::thread;

    fn fresh_qdir() -> (tempfile::TempDir, QueueDir) {
        let tmp = tempfile::tempdir().unwrap();
        let ws = Workspace {
            root: tmp.path().to_path_buf(),
        };
        let qdir = QueueDir::for_pipeline(&ws, "verify");
        qdir.ensure_dirs().unwrap();
        (tmp, qdir)
    }

    fn id(s: &str) -> AnnotationId {
        AnnotationId::parse(s).unwrap()
    }

    #[test]
    fn enqueue_writes_to_pending() {
        let (_tmp, qdir) = fresh_qdir();
        enqueue(&qdir, &id("foo"), "x = 1").unwrap();
        assert!(qdir.pending_path(&id("foo")).is_file());
        assert_eq!(queue_status(&qdir).unwrap().pending, 1);
    }

    #[test]
    fn pop_next_returns_none_on_empty_queue() {
        let (_tmp, qdir) = fresh_qdir();
        assert!(pop_next(&qdir).unwrap().is_none());
    }

    #[test]
    fn pop_next_claims_one_then_drains() {
        let (_tmp, qdir) = fresh_qdir();
        enqueue(&qdir, &id("a"), "task = 'a'").unwrap();
        enqueue(&qdir, &id("b"), "task = 'b'").unwrap();

        let task = pop_next(&qdir).unwrap().unwrap();
        assert!(["a", "b"].contains(&task.id.as_str()));
        // Source file moved out of pending/, into claimed/
        assert!(!qdir.pending_path(&task.id).is_file());
        assert!(qdir.claimed_path(&task.id).is_file());

        let task2 = pop_next(&qdir).unwrap().unwrap();
        assert_ne!(task.id.as_str(), task2.id.as_str());

        // Queue now empty
        assert!(pop_next(&qdir).unwrap().is_none());
    }

    #[test]
    fn submit_done_removes_claimed_entry() {
        let (_tmp, qdir) = fresh_qdir();
        enqueue(&qdir, &id("foo"), "x").unwrap();
        let task = pop_next(&qdir).unwrap().unwrap();
        submit_done(&qdir, &task.id).unwrap();
        assert!(!qdir.claimed_path(&task.id).is_file());
        assert_eq!(queue_status(&qdir).unwrap().claimed, 0);
    }

    #[test]
    fn namespaced_and_local_ids_get_distinct_task_files() {
        let (_tmp, qdir) = fresh_qdir();
        let (kanon, local) = (id("kanon:zero"), id("kanon__zero"));
        assert_ne!(qdir.pending_path(&kanon), qdir.pending_path(&local));
        enqueue(&qdir, &kanon, "x").unwrap();
        let task = pop_next(&qdir).unwrap().unwrap();
        assert_eq!(task.id, kanon);
        submit_done(&qdir, &local).unwrap();
        assert!(qdir.claimed_path(&kanon).is_file());
    }

    #[test]
    fn task_queued_under_an_old_name_is_claimed_for_the_id_in_its_body() {
        let (_tmp, qdir) = fresh_qdir();
        let (kanon, local, mixed) = (id("kanon:zero"), id("kanon__zero"), id("aret_AbCd"));
        // Earlier releases named the file after the id with `:` written as `__`.
        let old_name = qdir.pending_dir().join("kanon__zero.toml");
        fs::write(&old_name, "id = \"kanon:zero\"\n").unwrap();
        let task = pop_next(&qdir).unwrap().unwrap();
        assert_eq!(task.id, kanon);
        assert_eq!(task.path, qdir.claimed_path(&kanon));
        submit_done(&qdir, &kanon).unwrap();
        assert_eq!(queue_status(&qdir).unwrap().claimed, 0);

        // The same name holding the local id's own task still belongs to that id.
        fs::write(&old_name, "id = \"kanon__zero\"\n").unwrap();
        assert_eq!(pop_next(&qdir).unwrap().unwrap().id, local);

        // So does a name the current scheme would escape.
        let old_name = qdir.pending_dir().join("aret_AbCd.toml");
        fs::write(&old_name, "id = \"aret_AbCd\"\n").unwrap();
        let task = pop_next(&qdir).unwrap().unwrap();
        assert_eq!(task.path, qdir.claimed_path(&mixed));
        assert_eq!(task.id, mixed);
    }

    #[test]
    fn task_under_the_current_name_supersedes_its_old_named_copy() {
        let (_tmp, qdir) = fresh_qdir();
        let kanon = id("kanon:zero");
        let fresh = "id = \"kanon:zero\"\n";
        let stale = "id = \"kanon:zero\"\nstale = true\n";
        // Earlier releases named the file after the id with `:` written as `__`.
        let old_name = qdir.pending_dir().join("kanon__zero.toml");
        fs::write(&old_name, stale).unwrap();
        enqueue(&qdir, &kanon, fresh).unwrap();
        let task = pop_next(&qdir).unwrap().unwrap();
        assert_eq!((&task.id, task.content.as_str()), (&kanon, fresh));
        assert!(pop_next(&qdir).unwrap().is_none());
        let status = queue_status(&qdir).unwrap();
        assert_eq!((status.pending, status.claimed), (0, 1));

        // An old-named copy never replaces a claim a worker already holds.
        fs::write(&old_name, stale).unwrap();
        assert!(pop_next(&qdir).unwrap().is_none());
        assert_eq!(
            fs::read_to_string(qdir.claimed_path(&kanon)).unwrap(),
            fresh
        );
        let status = queue_status(&qdir).unwrap();
        assert_eq!((status.pending, status.claimed), (0, 1));
    }

    #[test]
    fn submitting_before_the_next_pop_does_not_revive_an_old_copy() {
        let (_tmp, qdir) = fresh_qdir();
        let kanon = id("kanon:two");
        let old_name = qdir.pending_dir().join("kanon__two.toml");

        // Directory order can put the current name first. A worker may
        // finish it while the old name is still waiting in pending/.
        for owner in ["kanon:two", "kanon__two"] {
            enqueue(&qdir, &kanon, "id = \"kanon:two\"\n").unwrap();
            let task = pop_next(&qdir).unwrap().unwrap();
            fs::write(&old_name, format!("id = \"{owner}\"\n")).unwrap();
            submit_done(&qdir, &task.id).unwrap();

            // The local id uses the very same filename, but is independent.
            let next = pop_next(&qdir).unwrap().map(|task| task.id);
            assert_eq!(next, (owner == "kanon__two").then(|| id(owner)));
        }
    }

    #[test]
    fn submitting_without_a_pop_drops_the_old_copy() {
        let (_tmp, qdir) = fresh_qdir();
        let old_name = qdir.pending_dir().join("kanon__two.toml");

        // Queued by an earlier release; the result arrives without a pop.
        for owner in ["kanon:two", "kanon__two"] {
            fs::write(&old_name, format!("id = \"{owner}\"\n")).unwrap();
            submit_done(&qdir, &id("kanon:two")).unwrap();

            let next = pop_next(&qdir).unwrap().map(|task| task.id);
            assert_eq!(next, (owner == "kanon__two").then(|| id(owner)));
        }
    }

    #[test]
    fn task_files_differ_beyond_ascii_case_and_round_trip() {
        let ids = [
            "aret_AbCd",
            "aret_abcd",
            "kanon:zero",
            "kanon__zero",
            "aux",
            "com1",
            "foo",
        ];
        let names: Vec<String> = ids
            .iter()
            .map(|s| QueueDir::task_filename(&id(s)))
            .collect();
        for (i, a) in names.iter().enumerate() {
            for b in &names[i + 1..] {
                assert!(!a.eq_ignore_ascii_case(b), "{a} aliases {b}");
            }
            assert_eq!(parse_id_from_filename(a).unwrap(), id(ids[i]));
        }
        assert_eq!(names[2], "kanon%3Azero.toml");
        assert_eq!(names[4], "%61ux.toml");
        assert_eq!(names[6], "foo.toml");
        assert!(parse_id_from_filename("%4.toml").is_err());
    }

    #[test]
    fn submit_done_is_idempotent() {
        let (_tmp, qdir) = fresh_qdir();
        submit_done(&qdir, &id("never_existed")).unwrap();
        submit_done(&qdir, &id("never_existed")).unwrap();
    }

    #[test]
    fn requeue_moves_claimed_back_to_pending() {
        let (_tmp, qdir) = fresh_qdir();
        enqueue(&qdir, &id("foo"), "x").unwrap();
        let task = pop_next(&qdir).unwrap().unwrap();
        requeue(&qdir, &task.id).unwrap();
        assert!(qdir.pending_path(&task.id).is_file());
        assert!(!qdir.claimed_path(&task.id).is_file());
    }

    #[test]
    fn race_safe_two_threads_claim_disjoint_entries() {
        // Spawn N OS threads against a queue of M entries; assert exactly
        // M distinct entries get claimed across all threads (no duplicates,
        // no losses). The race condition flagged in the design discussion.
        let (_tmp, qdir) = fresh_qdir();
        const M: usize = 50;
        const N: usize = 8;
        for i in 0..M {
            enqueue(&qdir, &id(&format!("e{i:03}")), "x").unwrap();
        }
        let qdir = Arc::new(qdir);
        let handles: Vec<_> = (0..N)
            .map(|_| {
                let qdir = qdir.clone();
                thread::spawn(move || {
                    let mut claimed = Vec::new();
                    while let Some(t) = pop_next(&qdir).unwrap() {
                        claimed.push(t.id.as_str().to_string());
                    }
                    claimed
                })
            })
            .collect();
        let mut all = Vec::new();
        for h in handles {
            all.extend(h.join().unwrap());
        }
        assert_eq!(all.len(), M, "expected {M} total claims, got {}", all.len());
        let mut dedup = all.clone();
        dedup.sort();
        dedup.dedup();
        assert_eq!(
            dedup.len(),
            M,
            "duplicate claim detected — race-safety broken"
        );
    }

    #[test]
    fn reap_returns_empty_when_no_stale_claims() {
        let (_tmp, qdir) = fresh_qdir();
        enqueue(&qdir, &id("foo"), "x").unwrap();
        let _task = pop_next(&qdir).unwrap().unwrap();
        // Just claimed; not stale
        let reaped = reap_stale_claims(&qdir, Duration::from_secs(3600)).unwrap();
        assert!(reaped.is_empty());
    }

    #[test]
    fn reap_moves_old_claimed_back_to_pending() {
        let (_tmp, qdir) = fresh_qdir();
        enqueue(&qdir, &id("foo"), "x").unwrap();
        let _task = pop_next(&qdir).unwrap().unwrap();
        // Any positive age qualifies if we pass zero
        let reaped = reap_stale_claims(&qdir, Duration::ZERO).unwrap();
        assert_eq!(reaped.len(), 1);
        assert_eq!(reaped[0].as_str(), "foo");
        assert!(qdir.pending_path(&id("foo")).is_file());
        assert!(!qdir.claimed_path(&id("foo")).is_file());
    }

    #[test]
    fn pop_reap_and_status_ignore_staging_files() {
        let (_tmp, qdir) = fresh_qdir();
        enqueue(&qdir, &id("foo"), "x").unwrap();
        let staging = qdir.pending_dir().join(".aristo-1-0.toml.tmp");
        fs::write(&staging, "").unwrap();
        fs::write(qdir.claimed_dir().join(".aristo-2-0.toml.tmp"), "").unwrap();
        assert_eq!(
            queue_status(&qdir).unwrap(),
            QueueStatus {
                pending: 1,
                claimed: 0
            }
        );
        assert_eq!(pop_next(&qdir).unwrap().unwrap().id, id("foo"));
        assert!(pop_next(&qdir).unwrap().is_none());
        assert!(staging.is_file());
        assert!(reap_stale_claims(&qdir, Duration::ZERO).unwrap() == vec![id("foo")]);
    }
}
