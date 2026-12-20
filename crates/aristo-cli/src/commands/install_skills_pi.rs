//! Project-only Pi resources. No settings changes, agent profiles or trust decisions.
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use aristo_core::hash::body_hash;
use aristo_core::walk::fs::PI_EXTENSION_PATH;

use super::install_skills::AuditState;
use crate::{skills, CliError, CliResult};

#[path = "../skills/pi/render.rs"]
mod render;

const SKILL: &str = "---\n# aristo-managed: ";
const EXTENSION: &str = "// aristo-managed: ";

#[derive(PartialEq)]
enum State {
    Missing,
    Current,
    Outdated,
    Conflict,
}

struct Resource {
    path: PathBuf,
    rendered: String,
    state: State,
    is_skill: bool,
}

#[aristo::intent(
    "An earlier Pi install is replaceable only if its ownership header still \
     matches its own payload. Comparing the version alone would erase edits \
     during upgrades. Checkout line endings are not edits.",
    verify = "test",
    id = "pi_upgrade_requires_intact_payload"
)]
fn inspect(path: PathBuf, header: &str, payload: String) -> Resource {
    let payload = payload.replace("\r\n", "\n");
    let rendered = format!("{header}{}\n{payload}", body_hash(&payload));
    let state = match fs::read_to_string(&path) {
        Err(e) if e.kind() == ErrorKind::NotFound => State::Missing,
        Err(_) => State::Conflict,
        Ok(text) => {
            let normalized = text.replace("\r\n", "\n");
            if normalized == rendered {
                State::Current
            } else if normalized
                .strip_prefix(header)
                .and_then(|s| s.split_once('\n'))
                .is_some_and(|(digest, old)| {
                    digest == body_hash(old).as_str()
                        && (header == EXTENSION || old.lines().next() == payload.lines().next())
                })
            {
                State::Outdated
            } else {
                State::Conflict
            }
        }
    };
    Resource {
        path,
        rendered,
        state,
        is_skill: header == SKILL,
    }
}

fn resources(root: &Path) -> Vec<Resource> {
    let pi = root.join(".pi");
    let mut files = Vec::new();
    for skill in skills::bundled() {
        let path = pi.join("skills").join(skill.name).join("SKILL.md");
        files.push(inspect(path, SKILL, render::render(skill)));
    }
    let extension = include_str!("../skills/pi/aristo.ts");
    let version = env!("CARGO_PKG_VERSION");
    files.push(inspect(
        root.join(PI_EXTENSION_PATH),
        EXTENSION,
        format!("// sdk_version: {version}\n{extension}"),
    ));
    files
}

pub(super) fn audit(root: &Path) -> AuditState {
    if !root.join(".pi").exists() {
        return AuditState::NotInstalled;
    }
    let files = resources(root);
    if files.iter().all(|r| r.state == State::Missing) {
        return AuditState::NotInstalled;
    }
    let mut changes = Vec::new();
    for file in &files {
        let reason = match file.state {
            State::Current => continue,
            State::Outdated => "outdated",
            State::Missing => "missing",
            State::Conflict => "conflict",
        };
        changes.push(format!(
            "{reason}: {}",
            file.path.strip_prefix(root).unwrap().display()
        ));
    }
    if changes.is_empty() {
        AuditState::UpToDate
    } else {
        AuditState::Changed(changes.join(", "))
    }
}

fn conflicts(files: &[Resource]) -> CliResult<()> {
    let paths: Vec<_> = files
        .iter()
        .filter(|r| r.state == State::Conflict)
        .map(|r| r.path.display().to_string())
        .collect();
    if paths.is_empty() {
        return Ok(());
    }
    Err(CliError::Other {
        message: format!("Pi conflict: preserved unrecognized, edited or unreadable files: {}. Review and move them before retrying.", paths.join(", ")),
        exit_code: 1,
    })
}

#[aristo::intent(
    "Every Pi destination is checked before the first install write. A local \
     extension conflict must not leave a newly published set of skills that \
     expects a different extension.",
    verify = "test",
    id = "pi_install_preflights_entire_bundle"
)]
pub(super) fn install(root: &Path) -> CliResult<()> {
    let files = resources(root);
    conflicts(&files)?;
    for file in files {
        match file.state {
            State::Current => continue,
            State::Missing => {
                fs::create_dir_all(file.path.parent().unwrap())?;
                fs::File::create_new(&file.path)?.write_all(file.rendered.as_bytes())?;
            }
            State::Outdated => fs::write(&file.path, file.rendered)?,
            State::Conflict => unreachable!("checked before writing"),
        }
        println!("  • Wrote: {}", file.path.display());
    }
    println!(
        "ok: {} Pi skills + 1 local extension installed in {}.",
        skills::bundled().len(),
        root.join(".pi").display()
    );
    println!("Review files first: extensions run as you. From this directory /reload a trusted Pi project, then /skill:aristo-help.");
    println!("Shipyard requires host support; otherwise read .pi/skills/aristo-help/SKILL.md explicitly.");
    Ok(())
}

pub(super) fn uninstall(root: &Path) -> CliResult<()> {
    let files = resources(root);
    let (mut skills, mut extensions) = (0, 0);
    for file in &files {
        if !matches!(file.state, State::Current | State::Outdated) {
            continue;
        }
        fs::remove_file(&file.path)?;
        println!("  • Removed: {}", file.path.display());
        if file.is_skill {
            skills += 1;
            // Only the named skill directory is ours, never a shared Pi directory.
            let _ = fs::remove_dir(file.path.parent().unwrap());
        } else {
            extensions += 1;
        }
    }
    if skills + extensions > 0 {
        let plural = if skills == 1 { "" } else { "s" };
        let local = if extensions == 1 {
            "1 local extension"
        } else {
            "0 local extensions"
        };
        println!("Removed {skills} Pi skill{plural} and {local}.");
    } else if files.iter().all(|r| r.state == State::Missing) {
        println!("ok: no Pi resources installed — nothing to remove.");
    }
    conflicts(&files)
}
