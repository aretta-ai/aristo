//! Sets `ARISTO_BUILD_VERSION`, which `aristo --version` prints: the release
//! from crates.io is `0.8.4`, a build from this repository is `0.8.4+3b352930f`.
//! `main` keeps the last release's number until the next one, so without the
//! commit two builds that read different languages look the same.

use std::path::Path;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let release = env!("CARGO_PKG_VERSION");
    let version = match commit() {
        Some(commit) => format!("{release}+{commit}"),
        None => release.to_owned(),
    };
    println!("cargo:rustc-env=ARISTO_BUILD_VERSION={version}");
}

/// The commit that this source is from. `None` outside of our own checkout: a
/// copy vendored into another repository must not name that one's commit.
fn commit() -> Option<String> {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = here.parent()?.parent()?;
    if !here.ends_with("crates/aristo-cli") || !root.join(".git").exists() {
        return None;
    }
    // `logs/HEAD` changes with every commit, `HEAD` with every checkout.
    for file in ["HEAD", "logs/HEAD"] {
        let path = root.join(git(root, &["rev-parse", "--git-path", file])?);
        if path.exists() {
            println!("cargo:rerun-if-changed={}", path.display());
        }
    }
    let commit = git(root, &["rev-parse", "HEAD"])?;
    commit.get(..9).map(str::to_owned)
}

fn git(root: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    output.status.success().then(|| text.trim().to_owned())
}
