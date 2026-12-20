//! Pin Pi interaction boundaries as well as shared protocol content. Rendering
//! every skill exercises the adapter's unique, ordered section assertions.
use std::fs;
use tempfile::TempDir;

#[test]
fn all_skills_keep_their_protocol_not_the_other_hosts_tools() {
    let dir = TempDir::new().unwrap();
    assert_cmd::Command::cargo_bin("aristo")
        .unwrap()
        .current_dir(dir.path())
        .env("HOME", dir.path().join("home"))
        .env("ARISTO_NO_UPDATE_NOTIFIER", "1")
        .args(["install-skills", "--agent", "pi"])
        .assert()
        .success();
    let read = |name: &str| {
        fs::read_to_string(
            dir.path()
                .join(format!(".pi/skills/aristo-{name}/SKILL.md")),
        )
        .unwrap()
    };
    let help = read("help");
    for entry in fs::read_dir(dir.path().join(".pi/skills")).unwrap() {
        let path = entry.unwrap().path();
        let slug = path.file_name().unwrap().to_str().unwrap();
        let content = fs::read_to_string(path.join("SKILL.md")).unwrap();
        assert!(content.starts_with("---\n"));
        assert!(content
            .split_once("\n---\n")
            .unwrap()
            .1
            .trim_start()
            .starts_with("# Aristo"));
        assert!(content.contains(&format!("\nname: {slug}\n")));
        assert!(
            help.contains(&format!("/skill:{slug}")),
            "{slug} missing in help"
        );
        let raw = content
            .lines()
            .find_map(|l| l.strip_prefix("description: "))
            .unwrap();
        let description: String = serde_json::from_str(raw).unwrap();
        assert!((1..=1024).contains(&description.chars().count()));
        for token in [
            "{{",
            "AskUserQuestion",
            "Agent(",
            "run_in_background",
            "UserPromptSubmit",
            "SessionStart",
            "Claude",
            "CLAUDE.md",
            "Sonnet",
            "Opus",
            "4/page",
            "4 questions per page",
            "zero-argument",
            "`/aristo-",
            "chain-of-thought",
            "option preview",
            "`Bash`",
            "`Read`",
            "`Write`",
            "`Edit`",
            "statusLine",
            "./cases/",
        ] {
            assert!(!content.contains(token), "{slug} still contains {token}");
        }
    }
    for (skill, required) in [
        (
            "authoring",
            &[
                "P-VERIFY-MATCHES-SHAPE",
                "P-SPEC-STYLE",
                "aristo lang --file",
                "// @aristo intent",
                "Diff mode",
                "ask_user",
                "/skill:aristo-intent-suggestions",
            ][..],
        ),
        (
            "authored-review",
            &[
                "Critique-first",
                "Review now",
                "Not now",
                "aristo review --mark",
                "aristo critique --filter id=",
                "baseline_captured",
            ],
        ),
        (
            "catalogue",
            &[
                "aristo canon catalogue",
                "/skill:aristo-authoring",
                ".aristo/catalogue.json",
            ],
        ),
        ("instrumenting", &["Rust", "yield_point!", "TS/JS"]),
        (
            "status",
            &[
                "aristo metrics --json",
                "aristo review --json",
                "aristo nudge",
                "/skill:aristo-verify",
            ],
        ),
        (
            "verify",
            &[
                "one-shot",
                "aristo verify --queue-status",
                "aristo verify --pop-next",
                "aristo verify --submit-verdict",
                "aristo verify --apply-verdicts",
                "prior_attempts + 1",
                "Cited id discipline",
                "accepted: sha256:",
                "aristo session start proof-review",
                "✗ Refuted",
                "✓ Verified",
            ],
        ),
        (
            "critique",
            &[
                "aristo critique --filter id=",
                "aristo critique --pop-next",
                "aristo critique --submit-findings",
                "aristo critique --apply-findings",
                "parent-shape",
                "strong-suggest",
                "aristo session start critique-review",
            ],
        ),
        (
            "intent-suggestions",
            &[
                "aristo session start intent-review",
                "aristo canon suggestions",
                "aristo stamp --refresh-canon",
                "aristo canon accept",
                "independent",
            ],
        ),
    ] {
        let content = read(skill);
        for text in required {
            assert!(content.contains(text), "{skill} missing {text}");
        }
    }
    for name in ["verify", "critique", "intent-suggestions"] {
        let content = read(name);
        for text in [
            "ask_user",
            "one question at a time",
            "aristo session active",
            "aristo session decide --item",
            "aristo session exit --defer-undecided",
        ] {
            assert!(content.contains(text), "{name} missing {text}");
        }
        if name != "intent-suggestions" {
            for text in [
                "delegate_task",
                "sequential",
                "second confirmation",
                "claimed",
            ] {
                assert!(content.contains(text), "{name} missing {text}");
            }
        }
    }
}
