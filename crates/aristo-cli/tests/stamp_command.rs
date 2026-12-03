//! `aristo stamp` — imperative integration tests for the proofs-sourced status
//! model, orphan-proof archival, deterministic-id stability, and `--check`.

use assert_cmd::Command;
use predicates::boolean::PredicateBooleanExt;
use predicates::str::contains;
use std::fs;
use std::path::Path;

fn aristo_in(dir: &Path) -> Command {
    let mut cmd = Command::cargo_bin("aristo").unwrap();
    cmd.current_dir(dir);
    cmd
}

fn read_index(root: &Path) -> aristo_core::index::IndexFile {
    let text = fs::read_to_string(root.join(".aristo/index.toml")).unwrap();
    toml::from_str(&text).expect("index round-trips")
}

fn write_lib(root: &Path, content: &str) {
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(root.join("src/lib.rs"), content).unwrap();
}

fn lookup<'a>(
    idx: &'a aristo_core::index::IndexFile,
    id: &str,
) -> &'a aristo_core::index::IndexEntry {
    let parsed = aristo_core::index::AnnotationId::parse(id).unwrap();
    idx.entries
        .get(&parsed)
        .unwrap_or_else(|| panic!("no entry `{id}`"))
}

/// Write a VALID `.proof` for `id` whose anchors match the entry's current
/// hashes, so the proofs-join derives the verdict's status. Status is sourced
/// from `.aristo/proofs/` now (Option B), not poked into the index directly.
fn write_valid_proof(root: &Path, id: &str, kind: aristo_core::proof::VerdictType) {
    use aristo_core::index::{IndexEntry, VerifyLevel};
    let method = match lookup(&read_index(root), id) {
        IndexEntry::Intent(e) => match e.verify {
            VerifyLevel::Method(m) => m,
            _ => panic!("entry `{id}` must declare a verify method"),
        },
        _ => panic!("expected Intent for `{id}`"),
    };
    write_valid_proof_by(root, id, kind, method);
}

/// [`write_valid_proof`] for an entry that names no method itself
/// (`verify = true`, or no `verify` at all): the caller says which method
/// produced the proof.
fn write_valid_proof_by(
    root: &Path,
    id: &str,
    kind: aristo_core::proof::VerdictType,
    method: aristo_core::index::VerifyMethod,
) {
    use aristo_core::index::{AnnotationKind, IndexEntry};
    use aristo_core::proof::{
        CounterexampleBody, Gap, Ground, InconclusiveBody, Proof, ProofFile, ProofStep,
        PropertyKind, RelationKind, SuggestedAnnotation, VerdictMeta, VerdictType, VerifiedBody,
        Violation,
    };
    let idx = read_index(root);
    let (text_h, body_h) = match lookup(&idx, id) {
        IndexEntry::Intent(e) => (e.text_hash.clone(), e.body_hash.clone()),
        _ => panic!("expected Intent for `{id}`"),
    };
    let step = || ProofStep {
        path: "0".into(),
        claim: "by construction".into(),
        relation_to_parent: RelationKind::Decomposes,
        grounds: vec![Ground::Composition {
            reason: "trivial".into(),
        }],
        subgoal_paths: vec![],
        proposed_promotion: false,
    };
    let (verified, counterexample, inconclusive) = match kind {
        VerdictType::Verified => (
            Some(VerifiedBody {
                proof: Proof {
                    conclusion: "holds".into(),
                    steps: vec![step()],
                },
            }),
            None,
            None,
        ),
        VerdictType::Counterexample => (
            None,
            Some(CounterexampleBody {
                violation: Violation {
                    description: "refuted".into(),
                    violated_step_path: "0".into(),
                    trigger_steps: vec![step()],
                    refuted_grounds: vec![],
                },
            }),
            None,
        ),
        VerdictType::Inconclusive => (
            None,
            None,
            Some(InconclusiveBody {
                partial_proof: None,
                gap: Gap {
                    description: "a subgoal could not be discharged".into(),
                    unfilled_path: "0".into(),
                    suggested_annotations: vec![SuggestedAnnotation {
                        kind: AnnotationKind::Assume,
                        suggested_text: "a fresh unrelated invariant to close the gap".into(),
                        at_site: "fn x (line 1)".into(),
                        rationale: "needed".into(),
                        would_close_path: None,
                    }],
                },
            }),
        ),
    };
    let pf = ProofFile {
        verdict: VerdictMeta {
            r#type: kind,
            method,
            produced_at_text_hash: text_h,
            produced_at_body_hash: body_h,
            produced_by: "test".into(),
            verifier_model: None,
            attempts: 1,
            property_kind: PropertyKind::Invariant,
        },
        verified,
        counterexample,
        inconclusive,
    };
    let p = root
        .join(".aristo/proofs")
        .join(format!("{}.proof", id.replace(':', "__")));
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, pf.to_toml().unwrap()).unwrap();
}

#[test]
fn stamp_on_fresh_workspace_writes_initial_index() {
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();
    write_lib(
        tmp.path(),
        r#"#[aristo::intent("hello", verify = "test", id = "greeting")] fn x() {}"#,
    );

    aristo_in(tmp.path())
        .arg("stamp")
        .assert()
        .success()
        .stdout(contains("ok: stamped 1 annotation"))
        .stdout(contains("unverified: 1"));

    let idx = read_index(tmp.path());
    assert_eq!(idx.entries.len(), 1);
}

#[test]
fn stamp_sources_status_from_a_matching_proof() {
    // Status comes from .aristo/proofs/ now: a valid proof with matching
    // anchors yields its verdict, and a no-op re-stamp keeps it.
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();
    write_lib(
        tmp.path(),
        r#"#[aristo::intent("a", verify = "test", id = "a")] fn x() -> i32 { 42 }"#,
    );
    aristo_in(tmp.path()).arg("stamp").assert().success();
    write_valid_proof(
        tmp.path(),
        "a",
        aristo_core::proof::VerdictType::Inconclusive,
    );

    aristo_in(tmp.path()).arg("stamp").assert().success();
    if let aristo_core::index::IndexEntry::Intent(e) = lookup(&read_index(tmp.path()), "a") {
        assert_eq!(e.status, aristo_core::index::Status::Inconclusive);
    }
    // No-op re-stamp keeps the derived status.
    aristo_in(tmp.path()).arg("stamp").assert().success();
    if let aristo_core::index::IndexEntry::Intent(e) = lookup(&read_index(tmp.path()), "a") {
        assert_eq!(e.status, aristo_core::index::Status::Inconclusive);
    }
}

#[test]
fn stamp_marks_stale_when_body_drifts_from_proof() {
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();
    write_lib(
        tmp.path(),
        r#"#[aristo::intent("a", verify = "test", id = "a")] fn x() -> i32 { 1 }"#,
    );
    aristo_in(tmp.path()).arg("stamp").assert().success();
    write_valid_proof(
        tmp.path(),
        "a",
        aristo_core::proof::VerdictType::Inconclusive,
    );
    aristo_in(tmp.path()).arg("stamp").assert().success();

    // Edit body — the proof's body_hash anchor no longer matches → Stale.
    write_lib(
        tmp.path(),
        r#"#[aristo::intent("a", verify = "test", id = "a")] fn x() -> i32 { 99 }"#,
    );
    aristo_in(tmp.path()).arg("stamp").assert().success();
    if let aristo_core::index::IndexEntry::Intent(e) = lookup(&read_index(tmp.path()), "a") {
        assert_eq!(e.status, aristo_core::index::Status::Stale);
    }
}

#[test]
fn stamp_warns_loudly_on_counterexample_proof() {
    // Counterexamples are loud, never silenceable. A counterexample .proof
    // makes the entry Counterexample, and every stamp re-surfaces it on stderr.
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();
    write_lib(
        tmp.path(),
        r#"#[aristo::intent("a refuted claim", verify = "neural", id = "refuted_one")] fn x() {}"#,
    );
    aristo_in(tmp.path()).arg("stamp").assert().success();
    write_valid_proof(
        tmp.path(),
        "refuted_one",
        aristo_core::proof::VerdictType::Counterexample,
    );

    aristo_in(tmp.path())
        .arg("stamp")
        .assert()
        .success()
        .stderr(contains("refuted by counterexample"))
        .stderr(contains("refuted_one"));
}

#[test]
fn stamp_check_mode_also_surfaces_counterexamples() {
    // The warning fires even when --check makes no writes; CI gates use
    // --check and must still see refutations.
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();
    write_lib(
        tmp.path(),
        r#"#[aristo::intent("a refuted claim", verify = "neural", id = "refuted_two")] fn x() {}"#,
    );
    aristo_in(tmp.path()).arg("stamp").assert().success();
    write_valid_proof(
        tmp.path(),
        "refuted_two",
        aristo_core::proof::VerdictType::Counterexample,
    );
    // Sync the committed cache to the proof first, so --check sees no drift.
    aristo_in(tmp.path()).arg("stamp").assert().success();

    aristo_in(tmp.path())
        .args(["stamp", "--check"])
        .assert()
        .success()
        .stderr(contains("refuted by counterexample"));
}

#[test]
fn stamp_archives_orphan_proof_when_annotation_removed() {
    // ID-D5: when an annotation is removed from source, stamp MOVES its
    // orphan .aristo/proofs/<id>.proof into .aristo/archive/proofs/ instead
    // of hard-deleting it. The proof leaves the active set (so re-introducing
    // the id can't re-attach a stale verdict) but stays recoverable — which
    // is what makes a legitimate id change (reword/rename) non-destructive.
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();
    write_lib(
        tmp.path(),
        r#"#[aristo::intent("doomed", verify = "neural", id = "doomed")] fn d() {}"#,
    );
    aristo_in(tmp.path()).arg("stamp").assert().success();

    // Plant an orphan-bait proof file at the id-mapped path.
    let proofs_dir = tmp.path().join(".aristo/proofs");
    fs::create_dir_all(&proofs_dir).unwrap();
    fs::write(proofs_dir.join("doomed.proof"), "[verdict]\nfake = true\n").unwrap();
    assert!(proofs_dir.join("doomed.proof").exists());

    // Remove the annotation from source entirely.
    write_lib(tmp.path(), "// no annotations\n");
    aristo_in(tmp.path())
        .arg("stamp")
        .assert()
        .success()
        .stderr(contains("archived orphan proof"))
        .stderr(contains("doomed.proof"));

    let archived = tmp.path().join(".aristo/archive/proofs/doomed.proof");
    assert!(
        !proofs_dir.join("doomed.proof").exists(),
        "orphan proof must leave the active proofs/ dir"
    );
    assert!(
        archived.exists(),
        "orphan proof must be archived (recoverable), not deleted"
    );
    assert_eq!(
        fs::read_to_string(&archived).unwrap(),
        "[verdict]\nfake = true\n",
        "archived proof must be the original file, byte-for-byte"
    );
}

#[test]
fn stamp_check_does_not_archive_orphan_proofs() {
    // --check is CI mode; must not mutate the workspace, even to archive
    // legitimate orphans. The summary still reports them.
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();
    write_lib(
        tmp.path(),
        r#"#[aristo::intent("doomed", verify = "neural", id = "doomed")] fn d() {}"#,
    );
    aristo_in(tmp.path()).arg("stamp").assert().success();
    let proofs_dir = tmp.path().join(".aristo/proofs");
    fs::create_dir_all(&proofs_dir).unwrap();
    fs::write(proofs_dir.join("doomed.proof"), "[verdict]\nfake = true\n").unwrap();

    write_lib(tmp.path(), "// no annotations\n");
    aristo_in(tmp.path())
        .args(["stamp", "--check"])
        .assert()
        .failure(); // --check exits non-zero because the index would change

    assert!(
        proofs_dir.join("doomed.proof").exists(),
        "--check must NOT touch proof files (CI safety)"
    );
    assert!(
        !tmp.path()
            .join(".aristo/archive/proofs/doomed.proof")
            .exists(),
        "--check must NOT archive either"
    );
}

#[test]
fn stamp_gc_purges_archived_orphan_proofs() {
    // `aristo stamp --gc` is the only hard-delete path: it empties the
    // archive. Without --gc the archive accumulates (recoverable).
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();
    write_lib(
        tmp.path(),
        r#"#[aristo::intent("doomed", verify = "neural", id = "doomed")] fn d() {}"#,
    );
    aristo_in(tmp.path()).arg("stamp").assert().success();
    let proofs_dir = tmp.path().join(".aristo/proofs");
    fs::create_dir_all(&proofs_dir).unwrap();
    fs::write(proofs_dir.join("doomed.proof"), "[verdict]\nfake = true\n").unwrap();

    // Remove → archives the proof.
    write_lib(tmp.path(), "// no annotations\n");
    aristo_in(tmp.path()).arg("stamp").assert().success();
    let archived = tmp.path().join(".aristo/archive/proofs/doomed.proof");
    assert!(archived.exists(), "precondition: proof archived");

    // gc purges the archive.
    aristo_in(tmp.path())
        .args(["stamp", "--gc"])
        .assert()
        .success()
        .stdout(contains("gc: removed 1 archived proof"));
    assert!(!archived.exists(), "--gc must purge archived proofs");
}

#[test]
fn stamp_reword_archives_old_proof_keeping_it_recoverable() {
    // The headline ID-D5 property: when an idless annotation is reworded its
    // deterministic id changes, so the OLD id's proof is orphaned. It must be
    // ARCHIVED (recoverable), never hard-deleted — a reword should not
    // silently destroy verification work.
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();
    write_lib(
        tmp.path(),
        r#"#[aristo::intent("returns one", verify = "neural")] fn k() -> i32 { 1 }"#,
    );
    aristo_in(tmp.path()).arg("stamp").assert().success();
    let id1 = only_id(&read_index(tmp.path()));
    let proofs_dir = tmp.path().join(".aristo/proofs");
    fs::create_dir_all(&proofs_dir).unwrap();
    fs::write(
        proofs_dir.join(format!("{id1}.proof")),
        "[verdict]\nok = true\n",
    )
    .unwrap();

    // Reword → id changes (old id removed, new id new).
    write_lib(
        tmp.path(),
        r#"#[aristo::intent("returns the value one", verify = "neural")] fn k() -> i32 { 1 }"#,
    );
    aristo_in(tmp.path()).arg("stamp").assert().success();

    let id2 = only_id(&read_index(tmp.path()));
    assert_ne!(id2, id1);
    assert!(
        !proofs_dir.join(format!("{id1}.proof")).exists(),
        "old id's proof leaves the active set"
    );
    assert!(
        tmp.path()
            .join(format!(".aristo/archive/proofs/{id1}.proof"))
            .exists(),
        "old id's proof is archived, not destroyed by the reword"
    );
}

#[test]
fn stamp_marks_stale_when_text_drifts_from_proof() {
    // GAP-8 strict: text drift on a verdict-bearing entry transitions to
    // Stale, same as body drift — the proof's text_hash anchor no longer
    // matches. The system can't tell "fixed a typo" from "narrowed the claim".
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();
    write_lib(
        tmp.path(),
        r#"#[aristo::intent("v1", verify = "test", id = "a")] fn x() -> i32 { 42 }"#,
    );
    aristo_in(tmp.path()).arg("stamp").assert().success();
    write_valid_proof(
        tmp.path(),
        "a",
        aristo_core::proof::VerdictType::Inconclusive,
    );
    aristo_in(tmp.path()).arg("stamp").assert().success();

    // Edit ONLY the intent text (re-word the prose); body unchanged.
    write_lib(
        tmp.path(),
        r#"#[aristo::intent("v2", verify = "test", id = "a")] fn x() -> i32 { 42 }"#,
    );
    aristo_in(tmp.path()).arg("stamp").assert().success();
    if let aristo_core::index::IndexEntry::Intent(e) = lookup(&read_index(tmp.path()), "a") {
        assert_eq!(
            e.status,
            aristo_core::index::Status::Stale,
            "text drift transitions to Stale (GAP-8 strict)"
        );
        assert_eq!(e.text, "v2");
    }
}

#[test]
fn stamp_drops_removed_annotations_from_index() {
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();
    write_lib(
        tmp.path(),
        r#"
            #[aristo::intent("keep", verify = "test", id = "kept")] fn k() {}
            #[aristo::intent("drop", verify = "test", id = "dropped")] fn d() {}
        "#,
    );
    aristo_in(tmp.path()).arg("stamp").assert().success();

    // Remove the second annotation by editing source.
    write_lib(
        tmp.path(),
        r#"#[aristo::intent("keep", verify = "test", id = "kept")] fn k() {}"#,
    );
    aristo_in(tmp.path()).arg("stamp").assert().success();

    let idx = read_index(tmp.path());
    assert_eq!(idx.entries.len(), 1);
    assert!(idx
        .entries
        .contains_key(&aristo_core::index::AnnotationId::parse("kept").unwrap()));
}

#[test]
fn check_mode_does_not_write_when_index_matches() {
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();
    write_lib(
        tmp.path(),
        r#"#[aristo::intent("x", verify = "test", id = "a")] fn x() {}"#,
    );
    aristo_in(tmp.path()).arg("stamp").assert().success();

    let mtime_before = fs::metadata(tmp.path().join(".aristo/index.toml"))
        .unwrap()
        .modified()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(50));

    aristo_in(tmp.path())
        .args(["stamp", "--check"])
        .assert()
        .success()
        .stdout(contains("up to date"));

    let mtime_after = fs::metadata(tmp.path().join(".aristo/index.toml"))
        .unwrap()
        .modified()
        .unwrap();
    assert_eq!(mtime_before, mtime_after, "--check must not write");
}

#[test]
fn check_mode_exits_nonzero_when_index_is_stale() {
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();
    write_lib(
        tmp.path(),
        r#"#[aristo::intent("a", verify = "test", id = "a")] fn x() {}"#,
    );
    aristo_in(tmp.path()).arg("stamp").assert().success();

    // Now ADD a new annotation in source — index is stale relative to source.
    write_lib(
        tmp.path(),
        r#"
            #[aristo::intent("a", verify = "test", id = "a")] fn x() {}
            #[aristo::intent("b", verify = "test", id = "b")] fn y() {}
        "#,
    );

    aristo_in(tmp.path())
        .args(["stamp", "--check"])
        .assert()
        .failure()
        .code(2)
        .stderr(contains("out of sync"));
}

#[test]
fn check_mode_does_not_corrupt_existing_index_on_diff() {
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();
    write_lib(
        tmp.path(),
        r#"#[aristo::intent("a", verify = "test", id = "a")] fn x() {}"#,
    );
    aristo_in(tmp.path()).arg("stamp").assert().success();
    let before = fs::read_to_string(tmp.path().join(".aristo/index.toml")).unwrap();

    write_lib(
        tmp.path(),
        r#"
            #[aristo::intent("a", verify = "test", id = "a")] fn x() {}
            #[aristo::intent("b", verify = "test", id = "b")] fn y() {}
        "#,
    );
    let _ = aristo_in(tmp.path()).args(["stamp", "--check"]).output();

    let after = fs::read_to_string(tmp.path().join(".aristo/index.toml")).unwrap();
    assert_eq!(
        before, after,
        "--check must leave the index file byte-identical"
    );
}

// ─── deterministic ids (Phase 18 #13) ──────────────────────────────────────

fn only_id(idx: &aristo_core::index::IndexFile) -> String {
    assert_eq!(idx.entries.len(), 1, "expected exactly one entry");
    idx.entries.keys().next().unwrap().as_str().to_owned()
}

#[test]
fn stamp_idless_annotation_id_and_status_survive_restamp() {
    // REGRESSION (Task #13): idless annotations used to get a fresh RANDOM id
    // on every stamp, so the id-keyed index could never re-associate them —
    // each re-stamp read the entry as removed+new, silently resetting its
    // verification status to Unknown and cascade-deleting its `.proof`.
    // Deterministic ids fix it: the SAME annotation mints the SAME id, so
    // status AND proof survive a no-op re-stamp.
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();
    write_lib(
        tmp.path(),
        r#"#[aristo::intent("the function returns a constant", verify = "neural")] fn k() -> i32 { 7 }"#,
    );
    aristo_in(tmp.path()).arg("stamp").assert().success();

    let id1 = only_id(&read_index(tmp.path()));
    assert!(id1.starts_with("aret_"), "idless → opaque id, got {id1}");

    // A valid proof for the deterministic id derives Inconclusive.
    write_valid_proof(
        tmp.path(),
        &id1,
        aristo_core::proof::VerdictType::Inconclusive,
    );
    aristo_in(tmp.path()).arg("stamp").assert().success();
    let proof_path = tmp
        .path()
        .join(".aristo/proofs")
        .join(format!("{id1}.proof"));

    // Re-stamp with NO source change: id stable, proof-derived status + proof survive.
    aristo_in(tmp.path()).arg("stamp").assert().success();
    let idx2 = read_index(tmp.path());
    assert_eq!(
        only_id(&idx2),
        id1,
        "deterministic id must be stable across stamps"
    );
    if let aristo_core::index::IndexEntry::Intent(e) = lookup(&idx2, &id1) {
        assert_eq!(
            e.status,
            aristo_core::index::Status::Inconclusive,
            "proof-derived status must survive a no-op re-stamp"
        );
    } else {
        panic!("expected Intent");
    }
    assert!(
        proof_path.exists(),
        "proof must survive a no-op re-stamp (the bug cascade-deleted it)"
    );
}

#[test]
fn stamp_idless_body_edit_keeps_id_and_marks_stale() {
    // Editing the covered CODE (not the text) must NOT change a deterministic
    // id — body drift is tracked separately via body_hash. Id stable; status
    // flips to Stale so the user re-verifies against the new code.
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();
    write_lib(
        tmp.path(),
        r#"#[aristo::intent("returns a constant", verify = "neural")] fn k() -> i32 { 1 }"#,
    );
    aristo_in(tmp.path()).arg("stamp").assert().success();
    let id1 = only_id(&read_index(tmp.path()));
    // A valid proof for the id; a body edit must KEEP the proof (id is stable,
    // so the entry is never orphaned → never archived) but flip status to Stale.
    write_valid_proof(
        tmp.path(),
        &id1,
        aristo_core::proof::VerdictType::Inconclusive,
    );
    aristo_in(tmp.path()).arg("stamp").assert().success();
    let proof_path = tmp
        .path()
        .join(".aristo/proofs")
        .join(format!("{id1}.proof"));

    // Edit ONLY the body — same intent text, same fn name (site).
    write_lib(
        tmp.path(),
        r#"#[aristo::intent("returns a constant", verify = "neural")] fn k() -> i32 { 2 }"#,
    );
    aristo_in(tmp.path()).arg("stamp").assert().success();

    let idx2 = read_index(tmp.path());
    assert_eq!(only_id(&idx2), id1, "body edit must not change the id");
    if let aristo_core::index::IndexEntry::Intent(e) = lookup(&idx2, &id1) {
        assert_eq!(e.status, aristo_core::index::Status::Stale);
    } else {
        panic!("expected Intent");
    }
    assert!(
        proof_path.exists(),
        "body edit keeps the proof in the active set (id unchanged → not orphaned)"
    );
    assert!(
        !tmp.path()
            .join(format!(".aristo/archive/proofs/{id1}.proof"))
            .exists(),
        "body edit must NOT archive the proof"
    );
}

#[test]
fn stamp_idless_reword_changes_id() {
    // Rewording the claim IS an identity change → the deterministic id
    // changes (old id removed, new id new).
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();
    write_lib(
        tmp.path(),
        r#"#[aristo::intent("returns one", verify = "neural")] fn k() -> i32 { 1 }"#,
    );
    aristo_in(tmp.path()).arg("stamp").assert().success();
    let id1 = only_id(&read_index(tmp.path()));

    write_lib(
        tmp.path(),
        r#"#[aristo::intent("returns the value one", verify = "neural")] fn k() -> i32 { 1 }"#,
    );
    aristo_in(tmp.path()).arg("stamp").assert().success();
    let id2 = only_id(&read_index(tmp.path()));
    assert_ne!(id2, id1, "rewording the claim must change the id");
}

#[test]
fn stamp_reports_each_of_two_identical_idless_claims_and_indexes_neither() {
    // Position cannot safely identify identical claims after a deletion, so
    // neither gets an id; each is reported, and the rest of the file is indexed.
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();
    write_lib(
        tmp.path(),
        r#"
            fn f() {
                aristo::intent_stmt!("loop body is independent");
                let _a = 1;
                aristo::intent_stmt!("loop body is independent");
                let _b = 2;
                aristo::intent_stmt!("the sum fits", id = "sum_fits");
                let _c = _a + _b;
            }
        "#,
    );
    aristo_in(tmp.path())
        .args(["stamp", "--skip-canon"])
        .assert()
        .success()
        .stderr(contains(
            "warning: skipping src/lib.rs:3: identical to the claim at src/lib.rs:5",
        ))
        .stderr(contains(
            "warning: skipping src/lib.rs:5: identical to the claim at src/lib.rs:3",
        ))
        .stderr(contains("give each its own explicit `id`"));
    assert_eq!(only_id(&read_index(tmp.path())), "sum_fits");
}

#[test]
fn stamp_explicit_id_untouched_while_idless_reword_changes() {
    // explicit-ids-untouched: a user-written id= passes through verbatim and
    // is NEVER re-hashed into an aret_ id — it stays byte-identical even
    // across a reword (the exact edit that DOES re-anchor an idless id).
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();
    write_lib(
        tmp.path(),
        r#"
            #[aristo::intent("explicit one", verify = "test", id = "explicit_kept")] fn a() {}
            #[aristo::intent("idless one", verify = "test")] fn b() {}
        "#,
    );
    aristo_in(tmp.path()).arg("stamp").assert().success();
    let idx1 = read_index(tmp.path());
    let explicit = aristo_core::index::AnnotationId::parse("explicit_kept").unwrap();
    assert!(
        idx1.entries.contains_key(&explicit),
        "explicit id used verbatim"
    );
    let idless1 = idx1
        .entries
        .keys()
        .find(|k| k.as_str().starts_with("aret_"))
        .expect("idless sibling got an aret_ id")
        .as_str()
        .to_owned();

    // Reword BOTH texts.
    write_lib(
        tmp.path(),
        r#"
            #[aristo::intent("explicit one reworded", verify = "test", id = "explicit_kept")] fn a() {}
            #[aristo::intent("idless one reworded", verify = "test")] fn b() {}
        "#,
    );
    aristo_in(tmp.path()).arg("stamp").assert().success();
    let idx2 = read_index(tmp.path());
    assert!(
        idx2.entries.contains_key(&explicit),
        "explicit id is untouched by a reword (still aliases the user string)"
    );
    let idless2 = idx2
        .entries
        .keys()
        .find(|k| k.as_str().starts_with("aret_"))
        .expect("idless sibling still has an aret_ id")
        .as_str()
        .to_owned();
    assert_ne!(idless1, idless2, "the idless id re-anchors on a reword");
}

#[test]
fn stamp_double_orphan_does_not_clobber_earlier_archived_proof() {
    // ID-D5 invariant: archiving never LOSES a verdict. If the same id is
    // orphaned twice (removed, re-added with a different proof, removed
    // again), the second archive must not overwrite the first.
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();
    let src = r#"#[aristo::intent("doomed", verify = "neural", id = "doomed")] fn d() {}"#;
    let proofs_dir = tmp.path().join(".aristo/proofs");
    let archive_dir = tmp.path().join(".aristo/archive/proofs");

    // Round 1: stamp, plant proof v1, remove → archives doomed.proof (v1).
    write_lib(tmp.path(), src);
    aristo_in(tmp.path()).arg("stamp").assert().success();
    fs::create_dir_all(&proofs_dir).unwrap();
    fs::write(proofs_dir.join("doomed.proof"), "v1\n").unwrap();
    write_lib(tmp.path(), "// nothing\n");
    aristo_in(tmp.path()).arg("stamp").assert().success();

    // Round 2: re-add same id, plant proof v2, remove again → must archive
    // v2 WITHOUT clobbering the archived v1.
    write_lib(tmp.path(), src);
    aristo_in(tmp.path()).arg("stamp").assert().success();
    fs::write(proofs_dir.join("doomed.proof"), "v2\n").unwrap();
    write_lib(tmp.path(), "// nothing\n");
    aristo_in(tmp.path()).arg("stamp").assert().success();

    let archived: Vec<String> = fs::read_dir(&archive_dir)
        .unwrap()
        .map(|e| fs::read_to_string(e.unwrap().path()).unwrap())
        .collect();
    assert_eq!(archived.len(), 2, "both archived verdicts must be retained");
    assert!(archived.contains(&"v1\n".to_string()), "v1 must survive");
    assert!(archived.contains(&"v2\n".to_string()), "v2 must survive");
}

#[test]
fn cycle_in_source_aborts_stamp_with_diagnostic() {
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();
    write_lib(
        tmp.path(),
        r#"
            #[aristo::intent("a", verify = "test", id = "a", parent = "b")] fn a() {}
            #[aristo::intent("b", verify = "test", id = "b", parent = "a")] fn b() {}
        "#,
    );

    aristo_in(tmp.path())
        .arg("stamp")
        .assert()
        .failure()
        .code(2)
        .stderr(contains("cycle"))
        .stderr(contains("No files modified"));
}

#[test]
fn stamp_renders_the_doc_artifacts_the_ci_gate_checks() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    aristo_in(root).arg("init").assert().success();
    write_lib(
        root,
        r#"
#[aristo::intent("Adds two numbers.", verify = "neural", id = "adds")]
pub fn add(a: u32, b: u32) -> u32 { a + b }
"#,
    );

    aristo_in(root)
        .arg("stamp")
        .arg("--skip-canon")
        .assert()
        .success()
        .stdout(contains(
            "Rendered doc artifacts to .aristo/doc/ (1 written, 0 unchanged)",
        ));
    assert!(
        root.join(".aristo/doc/adds.md").is_file(),
        "stamp writes the per-annotation artifact"
    );
    aristo_in(root)
        .args(["doc", "--check"])
        .assert()
        .success()
        .stdout(contains("doc artifacts are in sync with the index"));

    // A second stamp leaves the artifact alone.
    aristo_in(root)
        .arg("stamp")
        .arg("--skip-canon")
        .assert()
        .success()
        .stdout(contains("(0 written, 1 unchanged)"));
}

#[test]
fn stamp_skips_doc_artifacts_when_the_workspace_does_not_commit_them() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    aristo_in(root).arg("init").assert().success();
    let cfg = fs::read_to_string(root.join("aristo.toml")).unwrap();
    fs::write(
        root.join("aristo.toml"),
        cfg.replace("commit_artifacts = true", "commit_artifacts = false"),
    )
    .unwrap();
    write_lib(
        root,
        r#"
#[aristo::intent("Adds two numbers.", verify = "neural", id = "adds")]
pub fn add(a: u32, b: u32) -> u32 { a + b }
"#,
    );

    aristo_in(root)
        .arg("stamp")
        .arg("--skip-canon")
        .assert()
        .success()
        .stdout(contains("Rendered doc artifacts").not());
    assert!(
        !root.join(".aristo/doc/adds.md").exists(),
        "no artifacts when the workspace does not commit them"
    );
}

#[test]
fn stamp_marks_old_newline_normalized_evidence_stale() {
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();
    let source = "#[aristo::intent(\"returns one\", verify = \"neural\", id = \"newline_claim\")]\nfn value() -> i32 {\n    1\n}\n";
    fs::write(tmp.path().join("lib.rs"), source).unwrap();
    aristo_in(tmp.path())
        .args(["stamp", "--skip-canon"])
        .assert()
        .success();
    write_valid_proof(
        tmp.path(),
        "newline_claim",
        aristo_core::proof::VerdictType::Inconclusive,
    );
    aristo_in(tmp.path())
        .args(["stamp", "--skip-canon"])
        .assert()
        .success();
    let id = aristo_core::index::AnnotationId::parse("newline_claim").unwrap();
    assert_eq!(
        match &read_index(tmp.path()).entries[&id] {
            aristo_core::index::IndexEntry::Intent(e) => e.status,
            _ => panic!("expected intent"),
        },
        aristo_core::index::Status::Inconclusive
    );
    fs::write(tmp.path().join("lib.rs"), source.replace('\n', "\r\n")).unwrap();
    aristo_in(tmp.path())
        .args(["stamp", "--skip-canon"])
        .assert()
        .success();
    assert_eq!(
        match &read_index(tmp.path()).entries[&id] {
            aristo_core::index::IndexEntry::Intent(e) => e.status,
            _ => panic!("expected intent"),
        },
        aristo_core::index::Status::Stale
    );
}

#[test]
fn stamp_marks_marker_only_evidence_stale() {
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();
    let source = "fn value() { aristo::intent_stmt!(\"returns one\", verify = \"neural\", id = \"marker_claim\"); let value = 1; }";
    fs::write(tmp.path().join("lib.rs"), source).unwrap();
    aristo_in(tmp.path())
        .args(["stamp", "--skip-canon"])
        .assert()
        .success();
    write_valid_proof(
        tmp.path(),
        "marker_claim",
        aristo_core::proof::VerdictType::Inconclusive,
    );
    aristo_in(tmp.path())
        .args(["stamp", "--skip-canon"])
        .assert()
        .success();
    let id = aristo_core::index::AnnotationId::parse("marker_claim").unwrap();
    assert_eq!(
        match &read_index(tmp.path()).entries[&id] {
            aristo_core::index::IndexEntry::Intent(e) => e.status,
            _ => panic!("expected intent"),
        },
        aristo_core::index::Status::Inconclusive
    );
    let proof_path = tmp.path().join(".aristo/proofs/marker_claim.proof");
    let original = fs::read_to_string(&proof_path).unwrap();
    let mut proof: aristo_core::proof::ProofFile = toml::from_str(&original).unwrap();
    proof.verdict.produced_at_body_hash = aristo_core::hash::body_hash(
        "aristo::intent_stmt!(\"returns one\", verify = \"neural\", id = \"marker_claim\");",
    );
    fs::write(&proof_path, proof.to_toml().unwrap()).unwrap();
    aristo_in(tmp.path())
        .args(["stamp", "--skip-canon"])
        .assert()
        .success();
    assert_eq!(
        match &read_index(tmp.path()).entries[&id] {
            aristo_core::index::IndexEntry::Intent(e) => e.status,
            _ => panic!("expected intent"),
        },
        aristo_core::index::Status::Stale
    );
}

#[test]
fn stamp_reports_a_marker_with_no_following_statement_and_indexes_the_rest() {
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();
    fs::write(
        tmp.path().join("lib.rs"),
        "fn first() { aristo::intent_stmt!(\"dangling\", id = \"dangling_claim\"); }\n\
         fn second() { aristo::intent_stmt!(\"anchored\", id = \"anchored_claim\"); let value = 1; }\n",
    )
    .unwrap();
    aristo_in(tmp.path())
        .args(["stamp", "--skip-canon"])
        .assert()
        .success()
        .stderr(contains(
            "warning: skipping lib.rs:1: statement marker has no following statement",
        ));
    let index = read_index(tmp.path());
    let has = |id: &str| {
        index
            .entries
            .contains_key(&aristo_core::index::AnnotationId::parse(id).unwrap())
    };
    assert!(has("anchored_claim"));
    assert!(!has("dangling_claim"));
}

#[test]
fn deleting_another_file_cannot_transfer_a_verified_proof() {
    use aristo_core::{
        index::{IndexEntry, Status},
        proof::VerdictType,
    };
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();
    let source = "#[aristo::intent(\"returns one\", verify = \"neural\")] fn value() -> i32 { 1 }";
    for file in ["a.rs", "b.rs"] {
        fs::write(tmp.path().join(file), source).unwrap();
    }
    aristo_in(tmp.path())
        .args(["stamp", "--skip-canon"])
        .assert()
        .success();
    let before = read_index(tmp.path());
    let id_for = |file: &str| {
        before
            .entries
            .iter()
            .find_map(|(id, entry)| match entry {
                IndexEntry::Intent(e) if e.file == file => Some(id.as_str().to_owned()),
                _ => None,
            })
            .unwrap()
    };
    let removed_id = id_for("a.rs");
    let surviving_id = id_for("b.rs");
    write_valid_proof(tmp.path(), &removed_id, VerdictType::Verified);
    aristo_in(tmp.path())
        .args(["stamp", "--skip-canon"])
        .assert()
        .success();
    assert!(
        matches!(lookup(&read_index(tmp.path()), &removed_id), IndexEntry::Intent(e) if e.status == Status::Neural)
    );
    fs::remove_file(tmp.path().join("a.rs")).unwrap();
    aristo_in(tmp.path())
        .args(["stamp", "--skip-canon"])
        .assert()
        .success();
    let after = read_index(tmp.path());
    let entry = after.entries.values().next().unwrap();
    assert!(
        matches!(entry, IndexEntry::Intent(e) if e.status == Status::Unknown),
        "different file inherited proof status: {entry:?}"
    );
    assert_eq!(only_id(&after), surviving_id);
    assert!(tmp
        .path()
        .join(format!(".aristo/archive/proofs/{removed_id}.proof"))
        .exists());
}

#[test]
fn legacy_id_migration_archives_proofs_without_rebinding_them() {
    use aristo_core::{
        id::deterministic_id,
        index::{AnnotationKind, IndexEntry, Status},
        proof::VerdictType,
    };
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();
    write_lib(
        tmp.path(),
        "#[aristo::intent(\"returns one\", verify = \"neural\")] fn value() -> i32 { 1 }",
    );
    aristo_in(tmp.path())
        .args(["stamp", "--skip-canon"])
        .assert()
        .success();
    let mut legacy = read_index(tmp.path());
    let new_id = legacy.entries.keys().next().unwrap().clone();
    let old_id = deterministic_id(AnnotationKind::Intent, "returns one", "fn value", 0);
    let mut entry = legacy.entries.remove(&new_id).unwrap();
    if let IndexEntry::Intent(ref mut intent) = entry {
        intent.status = Status::Neural;
    }
    legacy.entries.insert(old_id.clone(), entry);
    let index_path = tmp.path().join(".aristo/index.toml");
    fs::write(&index_path, toml::to_string(&legacy).unwrap()).unwrap();
    write_valid_proof(tmp.path(), old_id.as_str(), VerdictType::Verified);
    let proof_path = tmp.path().join(format!(".aristo/proofs/{old_id}.proof"));
    let proof_bytes = fs::read(&proof_path).unwrap();
    aristo_in(tmp.path())
        .args(["stamp", "--skip-canon", "--check"])
        .assert()
        .failure();
    assert_eq!(fs::read(&proof_path).unwrap(), proof_bytes);
    // Upgrade reads must disregard a legacy cache; fresh clones must agree.
    for cached in [true, false] {
        if !cached {
            fs::remove_file(&index_path).unwrap();
        }
        let output = aristo_in(tmp.path())
            .args(["list", "--json"])
            .output()
            .unwrap();
        assert!(output.status.success());
        let rows: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(rows[0]["status"], "unknown");
        let json = String::from_utf8(output.stdout).unwrap();
        assert!(json.contains(new_id.as_str()), "cached={cached}: {json}");
        assert!(!json.contains(old_id.as_str()), "cached={cached}: {json}");
    }
    aristo_in(tmp.path())
        .args(["stamp", "--skip-canon"])
        .assert()
        .success();
    let current = read_index(tmp.path());
    assert_eq!(only_id(&current), new_id.as_str());
    assert!(
        matches!(current.entries[&new_id], IndexEntry::Intent(ref e) if e.status == Status::Unknown)
    );
    assert!(!proof_path.exists());
    assert_eq!(
        fs::read(
            tmp.path()
                .join(format!(".aristo/archive/proofs/{old_id}.proof"))
        )
        .unwrap(),
        proof_bytes
    );
}

#[test]
fn moving_an_idless_claim_requires_new_evidence() {
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();
    write_lib(
        tmp.path(),
        "#[aristo::intent(\"claim\", verify = \"neural\")] fn work() {} ",
    );
    aristo_in(tmp.path())
        .args(["stamp", "--skip-canon"])
        .assert()
        .success();
    let old_id = only_id(&read_index(tmp.path()));
    write_valid_proof(
        tmp.path(),
        &old_id,
        aristo_core::proof::VerdictType::Verified,
    );
    fs::rename(
        tmp.path().join("src/lib.rs"),
        tmp.path().join("src/moved.rs"),
    )
    .unwrap();
    aristo_in(tmp.path())
        .args(["stamp", "--skip-canon"])
        .assert()
        .success();
    assert_ne!(only_id(&read_index(tmp.path())), old_id);
    assert!(
        matches!(read_index(tmp.path()).entries.values().next().unwrap(), aristo_core::index::IndexEntry::Intent(e) if e.status == aristo_core::index::Status::Unknown)
    );
}

#[test]
fn stamp_reports_both_claims_that_share_an_explicit_id_and_indexes_neither() {
    // Neither claim may win: whichever were indexed would take the other's proof.
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();
    write_lib(
        tmp.path(),
        "#[aristo::intent(\"claim\", id = \"shared\")] fn a() {}\n\
         #[aristo::intent(\"another\", id = \"unique\")] fn c() {}\n",
    );
    fs::write(
        tmp.path().join("b.c"),
        "// @aristo intent(\"different claim\", id = \"shared\")\nint b(void) { return 0; }",
    )
    .unwrap();
    aristo_in(tmp.path())
        .args(["stamp", "--skip-canon"])
        .assert()
        .success()
        .stderr(contains(
            "warning: skipping b.c:1: duplicate id `shared`, also at src/lib.rs:1",
        ))
        .stderr(contains(
            "warning: skipping src/lib.rs:1: duplicate id `shared`, also at b.c:1",
        ));
    assert_eq!(only_id(&read_index(tmp.path())), "unique");
}

#[test]
fn stamp_reports_identical_claims_on_two_items_that_share_a_site_label() {
    // A site label does not name the module, so `fn new` in two modules of one
    // file is one label, and identical idless claims on them cannot be told
    // apart. That is reported, not fatal.
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();
    write_lib(
        tmp.path(),
        "#[aristo::intent(\"stays indexed\", id = \"kept\")] fn c() {}\n\
         mod a { #[aristo::intent(\"never panics\")] pub fn new() {} }\n\
         mod b { #[aristo::intent(\"never panics\")] pub fn new() {} }\n",
    );
    aristo_in(tmp.path())
        .args(["stamp", "--skip-canon"])
        .assert()
        .success()
        .stderr(contains(
            "warning: skipping src/lib.rs:2: identical to the claim at src/lib.rs:3",
        ))
        .stderr(contains(
            "warning: skipping src/lib.rs:3: identical to the claim at src/lib.rs:2",
        ));
    assert_eq!(only_id(&read_index(tmp.path())), "kept");
}

#[test]
fn stamp_warns_about_a_parent_that_names_no_claim_and_keeps_the_claim() {
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();
    write_lib(
        tmp.path(),
        "#[aristo::intent(\"root\", id = \"root\")] fn a() {}\n\
         #[aristo::intent(\"held\", id = \"held\", parent = \"root\")] fn b() {}\n\
         #[aristo::intent(\"lost\", id = \"lost\", parent = \"ghost\")] fn c() {}\n",
    );
    aristo_in(tmp.path())
        .args(["stamp", "--skip-canon"])
        .assert()
        .success()
        .stderr(contains(
            "warning: lost (src/lib.rs): parent `ghost` names no claim",
        ))
        .stderr(contains("parent `root`").not());
    lookup(&read_index(tmp.path()), "lost");
}

fn intent_status(root: &Path, id: &str) -> aristo_core::index::Status {
    match lookup(&read_index(root), id) {
        aristo_core::index::IndexEntry::Intent(e) => e.status,
        _ => panic!("expected Intent for `{id}`"),
    }
}

#[test]
fn stamp_judges_a_proof_by_the_project_default_method_when_the_claim_names_none() {
    use aristo_core::{index::Status, index::VerifyMethod, proof::VerdictType};
    // `verify = true` and a missing `verify` both mean "the project's default".
    for verify_arg in ["", ", verify = true"] {
        let tmp = tempfile::tempdir().unwrap();
        aristo_in(tmp.path()).arg("init").assert().success();
        fs::write(
            tmp.path().join("aristo.toml"),
            "[verify]\ndefault_method = \"neural\"\n",
        )
        .unwrap();
        write_lib(
            tmp.path(),
            &format!(
                "#[aristo::intent(\"returns one\", id = \"claim\"{verify_arg})] fn value() -> i32 {{ 1 }}"
            ),
        );
        let stamp = || {
            aristo_in(tmp.path())
                .args(["stamp", "--skip-canon"])
                .assert()
                .success();
        };
        stamp();
        write_valid_proof_by(
            tmp.path(),
            "claim",
            VerdictType::Verified,
            VerifyMethod::Neural,
        );
        stamp();
        assert_eq!(
            intent_status(tmp.path(), "claim"),
            Status::Neural,
            "{verify_arg:?}"
        );

        // A proof produced by another method than the default still does not count.
        write_valid_proof_by(
            tmp.path(),
            "claim",
            VerdictType::Verified,
            VerifyMethod::Full,
        );
        stamp();
        assert_eq!(
            intent_status(tmp.path(), "claim"),
            Status::Stale,
            "{verify_arg:?}"
        );
    }
}

#[test]
fn stamp_does_not_judge_a_documentation_only_intent_by_a_proof_it_still_has() {
    use aristo_core::{index::Status, proof::VerdictType};
    let tmp = tempfile::tempdir().unwrap();
    aristo_in(tmp.path()).arg("init").assert().success();
    let source = |verify: &str| {
        format!("#[aristo::intent(\"returns one\", verify = {verify}, id = \"claim\")] fn value() -> i32 {{ 1 }}")
    };
    let stamp = || {
        aristo_in(tmp.path())
            .args(["stamp", "--skip-canon"])
            .assert()
            .success();
    };
    write_lib(tmp.path(), &source("\"neural\""));
    stamp();
    write_valid_proof(tmp.path(), "claim", VerdictType::Verified);
    stamp();
    assert_eq!(intent_status(tmp.path(), "claim"), Status::Neural);

    // Made documentation only: the proof stays on disk and says nothing.
    write_lib(tmp.path(), &source("false"));
    stamp();
    assert_eq!(intent_status(tmp.path(), "claim"), Status::Unknown);
    assert!(tmp.path().join(".aristo/proofs/claim.proof").is_file());

    // Made checkable again: the kept proof still matches, so it counts again.
    write_lib(tmp.path(), &source("\"neural\""));
    stamp();
    assert_eq!(intent_status(tmp.path(), "claim"), Status::Neural);
}
