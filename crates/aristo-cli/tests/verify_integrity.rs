//! End-to-end worker protocol: change source without refreshing the local cache.
use assert_cmd::{assert::Assert, Command};
use predicates::str::contains;
use serde_json::json;
use std::{fs, path::Path};
use tempfile::TempDir;

const SOURCE: &str = r#"// @aristo intent("Returns zero.", verify = "neural", id = "zero")
int zero(void) {
    return 0;
}
"#;
const PROOF: &str = ".aristo/proofs/zero.proof";
const INDEX: &str = ".aristo/index.toml";

struct Project(TempDir);

impl Project {
    fn new() -> Self {
        let p = Self(tempfile::tempdir().unwrap());
        p.run(&["init"]).success();
        p.source(SOURCE);
        p.run(&["stamp", "--skip-canon"]).success();
        p
    }

    fn path(&self) -> &Path {
        self.0.path()
    }

    fn source(&self, contents: &str) {
        fs::write(self.path().join("zero.c"), contents).unwrap();
    }

    fn run(&self, args: &[&str]) -> Assert {
        Command::cargo_bin("aristo")
            .unwrap()
            .current_dir(self.path())
            .env("HOME", self.path())
            .env("XDG_CONFIG_HOME", self.path())
            .env("ARISTO_NO_UPDATE_NOTIFIER", "1")
            .args(args)
            .assert()
    }

    fn assert_queue(&self, pending: u32, claimed: u32) {
        self.run(&["verify", "--queue-status"])
            .success()
            .stdout(format!("pending: {pending}\nclaimed: {claimed}\n"));
    }

    fn pop(&self) -> toml::Value {
        let result = self.run(&["verify", "--pop-next"]).success();
        toml::from_str(std::str::from_utf8(&result.get_output().stdout).unwrap()).unwrap()
    }

    fn dispatch(&self) -> toml::Value {
        self.run(&["verify"]).success();
        self.pop()
    }

    fn submit(&self, task: &toml::Value) -> Assert {
        let proof = json!({
            "verdict": {
                "type": "verified", "method": "neural",
                "produced_at_text_hash": task["text_hash"],
                "produced_at_body_hash": task["body_hash"],
                "produced_by": "fixture@1", "attempts": 1, "property_kind": "postcondition"
            },
            "verified": { "proof": { "conclusion": "Returns zero.", "steps": [{
                "path":"0", "claim":"The only return is zero.", "relation_to_parent":"decomposes",
                "grounds":[{"kind":"code","file":"zero.c","lines":"3-3","reason":"Returns zero."}]
            }] } }
        });
        self.run(&[
            "verify",
            "--submit-verdict",
            "--id",
            "zero",
            "--json",
            &proof.to_string(),
        ])
    }
}

/// Hold the verify queue's OS lock the way a running command does.
fn hold_queue_lock(p: &Project) -> fs::File {
    let dir = p.path().join(".aristo/verify-queue");
    fs::create_dir_all(&dir).unwrap();
    let file = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("queue.lock"))
        .unwrap();
    fs4::FileExt::lock(&file).unwrap();
    file
}

#[test]
fn submit_rejects_edits_after_pop_without_stamping_the_new_ground() {
    for (from, to, field) in [
        ("return 0", "return 1", "produced_at_body_hash"),
        ("Returns zero", "Returns none", "produced_at_text_hash"),
    ] {
        let p = Project::new();
        let task = p.dispatch();
        p.source(&SOURCE.replace(from, to));
        p.submit(&task)
            .code(1)
            .stderr(contains(field))
            .stderr(contains("source changed since task was popped"))
            .stderr(contains("aristo verify --filter id=zero"));
        assert!(!p.path().join(PROOF).exists());
    }
}

#[test]
fn apply_rechecks_focal_anchors_even_in_ground_migration_mode() {
    for (from, to) in [("return 0", "return 1"), ("Returns zero", "Returns none")] {
        let p = Project::new();
        p.submit(&p.dispatch()).success();
        p.assert_queue(0, 0);
        let proof = fs::read(p.path().join(PROOF)).unwrap();
        let index = fs::read(p.path().join(INDEX)).unwrap();
        p.source(&SOURCE.replace(from, to));
        for rewrite in [false, true] {
            let mut args = vec!["verify", "--apply-verdicts"];
            if rewrite {
                args.push("--rewrite-hashes");
            }
            p.run(&args)
                .code(1)
                .stdout(contains("applied: 0/1"))
                .stderr(contains("aristo verify --filter id=zero"));
            assert_eq!(proof, fs::read(p.path().join(PROOF)).unwrap());
            assert_eq!(index, fs::read(p.path().join(INDEX)).unwrap());
        }
    }
}

#[test]
fn stale_dispatch_preserves_evidence_and_sends_current_hashes() {
    let p = Project::new();
    let old = p.dispatch();
    p.submit(&old).success();
    p.run(&["verify", "--apply-verdicts"]).success();
    let prior = fs::read(p.path().join(PROOF)).unwrap();
    p.source(
        &SOURCE
            .replace("Returns zero", "Always returns zero")
            .replace("return 0", "return 0 + 0"),
    );
    p.run(&["verify", "--filter", "status=stale"])
        .success()
        .stdout(contains("1 entry pending"));
    let current = p.pop();
    assert!(!p.path().join(format!("{PROOF}.bak")).exists());
    assert_ne!(old["body_hash"], current["body_hash"]);
    assert_ne!(old["text_hash"], current["text_hash"]);
    assert_eq!(fs::read(p.path().join(PROOF)).unwrap(), prior);
    p.run(&["verify", "--audit", "--strict"])
        .code(1)
        .stderr(contains("stale: zero"));
    p.submit(&current).success();
    assert_eq!(
        fs::read(p.path().join(format!("{PROOF}.bak"))).unwrap(),
        prior
    );
    p.run(&["verify", "--audit", "--strict"])
        .success()
        .stdout(contains("fresh: 1"));
}

#[test]
fn apply_reports_backup_removal_failure_without_consuming_the_rerun() {
    let p = Project::new();
    p.submit(&p.dispatch()).success();
    p.run(&["verify", "--rerun"]).success();

    // A directory at the backup path makes unlink fail even as root.
    let bak = p.path().join(format!("{PROOF}.bak"));
    fs::create_dir(&bak).unwrap();
    p.run(&["verify", "--apply-verdicts"])
        .code(1)
        .stderr(contains(bak.display().to_string()));
    p.assert_queue(1, 0);

    fs::remove_dir(&bak).unwrap();
    fs::copy(p.path().join(PROOF), &bak).unwrap();
    p.run(&["verify", "--apply-verdicts"]).success();
    assert!(!bak.exists());
    p.assert_queue(1, 0);
}

#[test]
fn applying_the_previous_proof_does_not_consume_a_requested_rerun() {
    let p = Project::new();
    p.submit(&p.dispatch()).success();
    p.run(&["verify", "--rerun"]).success();
    p.run(&["verify", "--apply-verdicts"])
        .success()
        .stdout(contains("applied: 1/1"));
    p.assert_queue(1, 0);
    p.pop();
    p.run(&["verify", "--apply-verdicts"]).success();
    p.assert_queue(0, 1);
}

#[test]
fn ci_guide_reports_inconclusive_without_failing_either_policy() {
    let p = Project::new();
    p.submit(&p.dispatch()).success();
    // Give the deletion check real history, so missing history can't mask
    // the exit status of the evidence policy.
    for args in [
        &["init", "-q"][..],
        &["add", "zero.c", PROOF],
        &["commit", "-qm", "Record the verified claim"],
    ] {
        Command::new("git")
            .current_dir(p.path())
            .env("HOME", p.path())
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.org"])
            .args(args)
            .assert()
            .success();
    }
    p.source(&SOURCE.replace("return 0", "return 0 + 0"));
    p.run(&["verify", "--audit", "--strict"])
        .code(1)
        .stderr(contains("stale: zero"));
    p.run(&["verify", "--rerun", "--filter", "id=zero"])
        .success();
    let task = p.pop();
    let proof = json!({
        "verdict": {
            "type": "inconclusive", "method": "neural",
            "produced_at_text_hash": task["text_hash"],
            "produced_at_body_hash": task["body_hash"],
            "produced_by": "fixture@1", "attempts": 1, "property_kind": "postcondition"
        },
        "inconclusive": { "gap": {
            "description": "Missing arithmetic premise.", "unfilled_path": "0",
            "suggested_annotations": [{
                "kind": "assume", "suggested_text": "Adding zero preserves the value.",
                "at_site": "fn zero (zero.c:2)", "rationale": "Justifies the sum."
            }]
        }}
    });
    p.run(&[
        "verify",
        "--submit-verdict",
        "--id",
        "zero",
        "--json",
        &proof.to_string(),
    ])
    .success();
    for flag in ["--strict", "--require-evidence"] {
        p.run(&["verify", "--audit", flag])
            .success()
            .stdout(contains("inconclusive: 1"))
            .stdout(contains("0 stale, 1 unverified"));
    }
    let guide = fs::read_to_string("../../docs/GETTING-STARTED.md").unwrap();
    let guide = guide.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(guide.contains("inconclusive verdict is reported as unverified"));
    assert!(guide.contains("neither policy fails on it"));
}

#[test]
fn unverified_is_not_fresh_and_no_history_is_not_a_strict_failure() {
    let p = Project::new();
    fs::remove_file(p.path().join(INDEX)).unwrap();
    for args in [
        &["verify", "--audit"][..],
        &["verify", "--audit", "--strict"],
    ] {
        let result = p
            .run(args)
            .success()
            .stdout(contains("0 stale, 1 unverified"));
        let stdout = String::from_utf8_lossy(&result.get_output().stdout);
        assert!(!stdout.contains("all verification-bearing annotations are fresh"));
    }
    assert!(!p.path().join(INDEX).exists());
}

#[test]
fn deletion_check_requires_git_only_when_evidence_is_required() {
    let p = Project::new();
    p.submit(&p.dispatch()).success();
    p.run(&["verify", "--audit", "--strict"])
        .success()
        .stdout(contains("fresh: 1"))
        .stderr("");
    p.run(&["verify", "--audit", "--require-evidence"])
        .code(1)
        .stderr(contains("proof deletion check"))
        .stderr(contains("fetch-depth: 0"));
}

#[test]
fn require_evidence_only_works_with_audit() {
    let p = Project::new();
    p.run(&["verify", "--require-evidence"])
        .code(2)
        .stderr(contains("--audit"));
    p.assert_queue(0, 0);
}

#[test]
fn text_only_drift_is_not_labeled_as_code_drift() {
    let p = Project::new();
    p.submit(&p.dispatch()).success();
    p.source(&SOURCE.replace("Returns zero", "Returns none"));
    p.run(&["verify", "--audit", "--strict"])
        .code(1)
        .stderr(contains("stale: zero — claim text drifted"));
}

fn refuted_project() -> Project {
    let p = Project::new();
    p.source(&SOURCE.replace("return 0", "return 1"));
    let task = p.dispatch();
    let proof = json!({
        "verdict": {
            "type": "counterexample", "method": "neural",
            "produced_at_text_hash": task["text_hash"],
            "produced_at_body_hash": task["body_hash"],
            "produced_by": "fixture@1", "attempts": 1, "property_kind": "postcondition"
        },
        "counterexample": { "violation": {
            "description": "The return value is not zero.", "violated_step_path": "0",
            "trigger_steps": [{
                "path":"0", "claim":"The return value is nonzero.", "relation_to_parent":"decomposes",
                "grounds":[{"kind":"code","file":"zero.c","lines":"3-3","reason":"Returns one."}]
            }]
        }}
    });
    p.run(&[
        "verify",
        "--submit-verdict",
        "--id",
        "zero",
        "--json",
        &proof.to_string(),
    ])
    .success();
    p
}

#[test]
fn a_current_counterexample_is_refuted_not_stale() {
    let p = refuted_project();
    p.run(&["verify", "--audit", "--strict"])
        .code(1)
        .stdout(contains("stale: 0, refuted: 1"))
        .stderr(contains(
            "1 freshness problem(s): 1 refuted. Fix the code or the claim.",
        ));
    fs::write(p.path().join(".aristo/proofs/ghost.proof"), "").unwrap();
    p.run(&["verify", "--audit", "--strict"])
        .code(1)
        .stderr(contains("2 freshness problem(s): 1 refuted, 1 orphan proof(s). Fix the code or the claim. Remove the orphaned proofs."));
}

#[test]
fn a_counterexample_for_another_method_is_refuted_and_never_called_obsolete() {
    let p = refuted_project();
    p.source(
        &SOURCE
            .replace("return 0", "return 1")
            .replace("\"neural\"", "\"test\""),
    );
    let result = p
        .run(&["verify", "--audit", "--strict"])
        .code(1)
        .stdout(contains("stale: 0, refuted: 1"))
        .stderr(contains("refuted: zero — counterexample on record"))
        .stderr(contains(
            "1 freshness problem(s): 1 refuted. Fix the code or the claim.",
        ));
    // Removing it would be reported as a deleted proof, so never advise that.
    assert!(!String::from_utf8_lossy(&result.get_output().stderr).contains("obsolete proof"));
}

#[test]
fn statusline_keeps_refutations_distinct_in_the_cached_snapshot() {
    let p = refuted_project();
    p.run(&["verify", "--apply-verdicts"]).success();
    let index = p.path().join(INDEX);
    let cached = fs::read(&index).unwrap();
    p.source(SOURCE); // The live proof is now stale; the bar must not revalidate it.
    p.run(&["statusline"])
        .success()
        .stdout(contains("0/1 verified"))
        .stdout(contains("⚠ 1 refuted"));
    assert_eq!(fs::read(index).unwrap(), cached);
}

#[test]
fn an_unmappable_proof_filename_is_still_an_orphan() {
    let p = Project::new();
    p.submit(&p.dispatch()).success();
    fs::write(p.path().join(".aristo/proofs/not an id.proof"), "").unwrap();
    p.run(&["verify", "--audit", "--strict"])
        .code(1)
        .stderr(contains("orphan proof: not an id"));
}

#[cfg(unix)]
mod tracked {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    // Use a read-only Git stand-in: scripts never create refs or mutate an index.
    // Our "base" can contain proofs that no longer exist in HEAD or on disk.
    fn audit(p: &Project, flag: &str, base: &str) -> Assert {
        let git = p.path().join("git");
        fs::create_dir_all(p.path().join(".git")).unwrap();
        fs::write(
            &git,
            r#"#!/bin/sh
case "$1" in
  rev-list)
    if [ "$BASE" = boundary ]; then echo head; else echo 'head parent'; fi ;;
  rev-parse) echo true ;;
  show) /bin/cat base.proof 2>/dev/null || exit 128 ;;
  ls-tree)
    case "$*" in
      *HEAD*) exit 0 ;;
      *) case "$BASE" in
        gone) printf '.aristo/proofs/kanon__removed.proof\000.aristo/proofs/old.proof.bak\000' ;;
        zero) printf '.aristo/proofs/zero.proof\000' ;;
        local) printf '.aristo/proofs/zero__value.proof\000' ;;
        shallow) echo 'fatal: missing tree' >&2; exit 128 ;;
        empty) ;;
        *) exit 2 ;;
      esac ;;
    esac ;;
  *) exit 2 ;;
esac
"#,
        )
        .unwrap();
        fs::set_permissions(&git, fs::Permissions::from_mode(0o755)).unwrap();
        Command::cargo_bin("aristo")
            .unwrap()
            .current_dir(p.path())
            .env("HOME", p.path())
            .env("PATH", p.path())
            .env("ARISTO_NO_UPDATE_NOTIFIER", "1")
            .env("BASE", base)
            .env_remove("GITHUB_EVENT_PATH")
            .args(["verify", "--audit", flag])
            .assert()
    }

    #[test]
    fn deleted_proof_for_a_live_claim_fails_strict_even_without_a_cache() {
        let p = Project::new();
        p.submit(&p.dispatch()).success();
        audit(&p, "--strict", "zero").success();
        p.source(&SOURCE.replace("return 0", "return 1"));
        audit(&p, "--strict", "zero")
            .code(1)
            .stderr(contains("stale: zero"));
        fs::remove_file(p.path().join(PROOF)).unwrap();
        fs::remove_file(p.path().join(INDEX)).unwrap();
        for flag in ["--strict", "--require-evidence"] {
            audit(&p, flag, "zero")
                .code(1)
                .stderr(contains("deleted proof: zero"))
                .stderr(contains(
                    "1 freshness problem(s): 1 deleted proof(s). Restore the deleted proofs.",
                ));
        }
        assert!(!p.path().join(INDEX).exists());
    }

    #[test]
    fn a_verified_proof_retires_when_its_claim_no_longer_requests_the_method() {
        let p = Project::new();
        p.submit(&p.dispatch()).success();
        // The base commit tracked this verified neural proof.
        fs::copy(p.path().join(PROOF), p.path().join("base.proof")).unwrap();
        let as_test = SOURCE.replace("\"neural\"", "\"test\"");
        p.source(&as_test);
        audit(&p, "--strict", "zero").code(1).stderr(contains(
            "stale: zero — claim no longer requests neural verification; remove the obsolete proof",
        ));
        fs::remove_file(p.path().join(PROOF)).unwrap();
        for flag in ["--strict", "--require-evidence"] {
            audit(&p, flag, "zero")
                .success()
                .stdout(contains("proof retired: zero"));
        }
        // Same-method deletions and unreadable proofs are still lost evidence.
        p.source(SOURCE);
        audit(&p, "--strict", "zero")
            .code(1)
            .stderr(contains("deleted proof: zero"));
        p.source(&as_test);
        fs::write(p.path().join("base.proof"), "not a proof").unwrap();
        audit(&p, "--strict", "zero")
            .code(1)
            .stderr(contains("deleted proof: zero"));
    }

    #[test]
    fn a_counterexample_does_not_retire_when_the_claim_changes_method() {
        let p = refuted_project();
        fs::rename(p.path().join(PROOF), p.path().join("base.proof")).unwrap();
        p.source(
            &SOURCE
                .replace("return 0", "return 1")
                .replace("\"neural\"", "\"test\""),
        );
        audit(&p, "--strict", "zero")
            .code(1)
            .stderr(contains("deleted proof: zero"));
    }

    #[test]
    fn a_local_id_with_double_underscores_is_not_a_removed_claim() {
        let p = Project::new();
        p.source(&SOURCE.replace("id = \"zero\"", "id = \"zero__value\""));
        audit(&p, "--strict", "local")
            .code(1)
            .stderr(contains("deleted proof: zero__value"));
    }

    #[test]
    fn removing_the_claim_and_proof_together_is_informational() {
        let p = Project::new();
        p.source("");
        for flag in ["--strict", "--require-evidence"] {
            audit(&p, flag, "gone")
                .success()
                .stdout(contains("removed with claim: kanon:removed"));
        }
    }

    #[test]
    fn shallow_history_warns_once_or_fails_closed() {
        let p = Project::new();
        p.submit(&p.dispatch()).success();
        for base in ["shallow", "boundary"] {
            let result = audit(&p, "--strict", base)
                .success()
                .stderr(contains("warning: proof deletion check skipped"))
                .stderr(contains("fetch-depth: 0"));
            assert_eq!(
                String::from_utf8_lossy(&result.get_output().stderr)
                    .lines()
                    .count(),
                1
            );
            audit(&p, "--require-evidence", base)
                .code(1)
                .stderr(contains("fetch-depth: 0"));
        }
    }

    #[test]
    fn evidence_policy_resolves_neural_obligations_and_implies_strict() {
        let p = Project::new();
        fs::write(
            p.path().join("aristo.toml"),
            "[verify]\ndefault_method = \"neural\"\n",
        )
        .unwrap();
        for mode in ["\"neural\"", "true"] {
            p.source(&SOURCE.replace("\"neural\"", mode));
            audit(&p, "--strict", "empty")
                .success()
                .stdout(contains("0 stale, 1 unverified"));
            audit(&p, "--require-evidence", "empty")
                .code(1)
                .stderr(contains("unverified: zero"))
                .stderr(contains("aristo verify --filter id=zero"))
                .stderr(contains(
                    "1 unverified neural. Verify claims without neural proofs.",
                ));
        }
        p.source(SOURCE);
        p.submit(&p.dispatch()).success();
        audit(&p, "--require-evidence", "empty").success();
        p.source(&SOURCE.replace("return 0", "return 1"));
        audit(&p, "--require-evidence", "empty")
            .code(1)
            .stderr(contains("stale: zero"));
    }

    #[test]
    fn evidence_policy_does_not_require_unavailable_runners_or_opt_outs() {
        let p = Project::new();
        fs::write(
            p.path().join("aristo.toml"),
            "[verify]\ndefault_method = \"test\"\n",
        )
        .unwrap();
        for mode in ["\"test\"", "true"] {
            p.source(&SOURCE.replace("\"neural\"", mode));
            audit(&p, "--require-evidence", "empty")
                .success()
                .stdout(contains("1 awaiting a test runner"))
                .stdout(contains("0 stale, 1 unverified"));
        }
        p.source(&SOURCE.replace("\"neural\"", "\"full\""));
        audit(&p, "--require-evidence", "empty")
            .success()
            .stdout(contains("0 stale, 1 unverified"));
        p.source(&SOURCE.replace("\"neural\"", "false"));
        audit(&p, "--require-evidence", "empty")
            .success()
            .stdout(contains("unknown (unverified): 0"));
    }

    #[test]
    fn a_proof_that_is_not_utf8_does_not_retire() {
        let p = Project::new();
        p.submit(&p.dispatch()).success();
        // The base commit tracked this proof with one corrupted byte.
        let mut base = fs::read(p.path().join(PROOF)).unwrap();
        let key = b"produced_by = \"";
        let at = base.windows(key.len()).position(|w| w == key).unwrap() + key.len();
        base[at] = 0xff;
        fs::write(p.path().join("base.proof"), base).unwrap();
        p.source(&SOURCE.replace("\"neural\"", "\"test\""));
        fs::remove_file(p.path().join(PROOF)).unwrap();
        for flag in ["--strict", "--require-evidence"] {
            audit(&p, flag, "zero")
                .code(1)
                .stderr(contains("deleted proof: zero"));
        }
    }
}

#[test]
fn unsupported_dispatch_modes_fail_before_queue_or_proof_changes() {
    for mode in ["test", "full"] {
        let p = Project::new();
        p.submit(&p.dispatch()).success();
        let prior = fs::read(p.path().join(PROOF)).unwrap();
        p.source(&format!(
            r#"{SOURCE}// @aristo intent("Returns one.", verify = "{mode}", id = "one")
int one(void) {{ return 1; }}
"#
        ));
        p.run(&["stamp", "--skip-canon"]).success();
        let legacy = p.path().join(".aristo/pending-neural.toml");
        fs::write(&legacy, "schema_version = 1\npending = []\n").unwrap();
        p.run(&["verify", "--rerun"])
            .code(64)
            .stderr(contains("one"))
            .stderr(contains("--filter id="));
        assert!(legacy.is_file());
        p.assert_queue(0, 0);
        assert_eq!(fs::read(p.path().join(PROOF)).unwrap(), prior);
    }
}

#[test]
fn concurrent_redispatch_and_pop_leave_one_worker_per_id() {
    let p = Project::new();
    p.run(&["verify"]).success();
    std::thread::scope(|scope| {
        let mut workers = Vec::new();
        for _ in 0..4 {
            scope.spawn(|| p.run(&["verify"]).success());
            workers.push(scope.spawn(|| {
                !p.run(&["verify", "--pop-next"])
                    .success()
                    .get_output()
                    .stdout
                    .is_empty()
            }));
        }
        let claims = workers
            .into_iter()
            .map(|w| w.join().unwrap())
            .filter(|claimed| *claimed)
            .count();
        assert_eq!(claims, 1);
    });
    p.assert_queue(0, 1);
}

#[test]
fn rejected_submission_recovers_without_duplicate_claims() {
    let p = Project::new();
    let task = p.dispatch();
    p.run(&["verify", "--filter", "id=zero"]).success();
    p.assert_queue(0, 1);
    // The skill retries in place, so a rejection must not silently offer
    // the task to a second worker. Only an explicit single-id rerun reclaims.
    for invalid in ["{", "{}"] {
        p.run(&[
            "verify",
            "--submit-verdict",
            "--id",
            "zero",
            "--json",
            invalid,
        ])
        .code(2)
        .stderr(contains("aristo verify --rerun --filter id=zero"));
        p.run(&["verify", "--rerun"]).success();
        p.assert_queue(0, 1);
        p.run(&["verify", "--rerun", "--filter", "id=zero"])
            .success()
            .stderr(contains("reclaimed"));
        p.assert_queue(1, 0);
        assert_eq!(p.pop(), task);
    }
    let mut bad = task.clone();
    bad["body_hash"] = bad["text_hash"].clone();
    p.submit(&bad)
        .code(1)
        .stderr(contains("aristo verify --rerun --filter id=zero"));
    p.assert_queue(0, 1);
    p.run(&["verify", "--rerun", "--filter", "id=zero"])
        .success();
    p.assert_queue(1, 0);
    p.run(&["verify"]).success();
    p.submit(&p.pop()).success();
    p.assert_queue(0, 0);
}

#[test]
fn stale_worker_cannot_displace_a_newer_claim() {
    let p = Project::new();
    let old = p.dispatch();
    p.source(&SOURCE.replace("Returns zero", "Always returns zero"));
    p.submit(&old).code(1);
    let current = p.dispatch();
    assert_ne!(current["text_hash"], old["text_hash"]);
    p.submit(&old).code(1);
    p.assert_queue(0, 1);
    p.submit(&current).success();
}

#[test]
fn out_of_band_submission_completes_a_pending_task() {
    let p = Project::new();
    let task = p.dispatch();
    p.submit(&task).success();
    p.run(&["verify", "--rerun"]).success();
    p.submit(&task).success();
    p.assert_queue(0, 0);
}

#[test]
fn deleted_claim_rejects_submission_and_retires_the_obsolete_task() {
    let p = Project::new();
    let task = p.dispatch();
    fs::remove_file(p.path().join("zero.c")).unwrap();
    p.submit(&task)
        .code(2)
        .stderr(contains("zero"))
        .stderr(contains("no such annotation"));
    assert!(!p.path().join(PROOF).exists());
    p.assert_queue(0, 0);
}

#[test]
fn copying_new_hashes_into_an_old_claim_cannot_bypass_revalidation() {
    let p = Project::new();
    let _old = p.dispatch();
    let edited = SOURCE.replace("Returns zero", "Always returns zero");
    p.source(&edited);
    let reference = Project::new();
    reference.source(&edited);
    let new_hashes = reference.dispatch();
    p.submit(&new_hashes)
        .code(1)
        .stderr(contains("source changed since task was popped"))
        .stderr(contains("aristo verify --filter id=zero"));
    assert!(!p.path().join(PROOF).exists());
}

#[test]
fn critique_and_review_see_current_text_without_stamp() {
    let p = Project::new();
    p.source(&SOURCE.replace("Returns zero", "Always returns zero"));
    p.run(&["critique", "--filter", "id=zero"]).success();
    p.run(&["critique", "--pop-next"])
        .success()
        .stdout(contains("Always returns zero."));
    p.run(&["review", "--mark", "zero"]).success();
    p.run(&["stamp", "--skip-canon"]).success();
    p.run(&["review", "--json"])
        .success()
        .stdout(contains("\"unreviewed_count\": 0"));
    p.source(SOURCE);
    p.run(&["review", "--json"])
        .success()
        .stdout(contains("\"unreviewed_count\": 1"));
}

#[test]
fn critique_pop_refreshes_even_a_previously_enqueued_task() {
    let p = Project::new();
    p.run(&["critique", "--filter", "id=zero"]).success();
    p.source(&SOURCE.replace("Returns zero", "Always returns zero"));
    p.run(&["critique", "--pop-next"])
        .success()
        .stdout(contains("Always returns zero."));
}

#[test]
fn proof_writers_do_not_validate_a_snapshot_taken_before_waiting_for_the_queue() {
    for submit in [true, false] {
        let p = Project::new();
        let task = p.dispatch();
        if !submit {
            p.submit(&task).success();
        }
        let lock = hold_queue_lock(&p);
        std::thread::scope(|scope| {
            let writer = scope.spawn(|| {
                if submit {
                    p.submit(&task)
                } else {
                    p.run(&["verify", "--apply-verdicts"])
                }
            });
            // Simulate contention. Even a writer that starts late must reject
            // the changed source; the edit happens before the lock is free.
            std::thread::sleep(std::time::Duration::from_millis(150));
            p.source(&SOURCE.replace("Returns zero", "Always returns zero"));
            drop(lock);
            writer
                .join()
                .unwrap()
                .code(1)
                .stderr(contains("produced_at_text_hash"));
        });
        if submit {
            assert!(!p.path().join(PROOF).exists());
        }
    }
}

#[test]
fn a_lock_file_left_by_an_interrupted_command_does_not_block_the_queue() {
    let p = Project::new();
    p.run(&["verify"]).success();
    // Ctrl-C skips destructors, so an interrupted command can leave the file behind.
    fs::write(p.path().join(".aristo/verify-queue/queue.lock"), "").unwrap();
    p.pop();
    p.assert_queue(0, 1);
}

#[test]
fn a_command_waits_for_a_live_lock_holder_longer_than_five_seconds() {
    let p = Project::new();
    p.run(&["verify"]).success();
    let lock = hold_queue_lock(&p);
    std::thread::scope(|scope| {
        let pop = scope.spawn(|| p.run(&["verify", "--pop-next"]));
        std::thread::sleep(std::time::Duration::from_secs(6));
        drop(lock);
        pop.join()
            .unwrap()
            .success()
            .stderr(contains("waiting for the verify queue lock"));
    });
    p.assert_queue(0, 1);
}
