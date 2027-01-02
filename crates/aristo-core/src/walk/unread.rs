//! Claims in source files that no front-end reads.
//!
//! The walk passes over a file whose extension it doesn't know. That is
//! right for a picture or a lock file, and wrong for a `.rb` file with a
//! claim in it: to its author, "not read" looks the same as "no claims".

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::fs::{is_ignored_dir, walk_for_freshness_with, FsWalkError, WalkOptions};

/// A source file with claims that this build has no front-end for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadClaims {
    /// Path relative to the walk root.
    pub file: PathBuf,
    /// The extension as it is spelled in the file name, without the dot.
    pub extension: String,
    pub claims: usize,
}

/// Extensions of programming languages, in lower case. Only these files
/// are opened, so that data and pictures cost nothing and prose that
/// quotes a claim (`.md`, `.rst`, `.html`) isn't mistaken for one. A
/// language that gains a front-end may stay in the list: what the walk
/// reads is never looked at here.
const SOURCE_EXTENSIONS: &[&str] = &[
    "adb", "ads", "astro", "bash", "c", "cc", "cjs", "clj", "cljs", "cpp", "cr", "cs", "cts", "cu",
    "cxx", "d", "dart", "erl", "ex", "exs", "f90", "fs", "go", "groovy", "h", "hh", "hpp", "hs",
    "hxx", "inl", "ipp", "java", "jl", "js", "jsx", "kt", "kts", "lean", "lua", "m", "mjs", "ml",
    "mli", "mm", "mts", "nim", "php", "pl", "pm", "proto", "ps1", "py", "pyi", "pyx", "r", "rb",
    "rs", "scala", "sh", "sol", "sql", "sv", "svelte", "swift", "ts", "tsx", "v", "vhd", "vue",
    "zig", "zsh",
];

#[aristo::intent(
    "A readable file with one of `SOURCE_EXTENSIONS` that spells a claim in \
     a comment is either read by the annotation walk or returned here, never \
     neither. What the walk reads is asked of the walk itself, so a language \
     that gains a front-end drops out without a change here.",
    verify = "test",
    id = "unread_claims_complement_the_walk"
)]
pub fn unread_claims_with(
    root: &Path,
    opts: &WalkOptions,
) -> Result<Vec<UnreadClaims>, FsWalkError> {
    let read: HashSet<PathBuf> = walk_for_freshness_with(root, opts)?.into_iter().collect();
    let mut out = Vec::new();
    let walker = walkdir::WalkDir::new(root)
        .follow_links(false)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| !is_ignored_dir(e));
    for entry in walker {
        let entry = entry.map_err(|e| FsWalkError::Io {
            path: e.path().unwrap_or(root).to_path_buf(),
            source: e
                .into_io_error()
                .unwrap_or_else(|| std::io::Error::other("walkdir error without underlying io")),
        })?;
        if !entry.file_type().is_file() {
            continue;
        }
        let Some(extension) = entry.path().extension().and_then(|s| s.to_str()) else {
            continue;
        };
        if read.contains(entry.path())
            || !SOURCE_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str())
        {
            continue;
        }
        let rel = entry.path().strip_prefix(root).unwrap_or(entry.path());
        if opts.excludes_path(rel) {
            continue;
        }
        // The walk doesn't fail over such a file, so a warning mustn't either.
        let Ok(source) = std::fs::read(entry.path()) else {
            continue;
        };
        let claims = String::from_utf8_lossy(&source)
            .lines()
            .filter(|line| spells_claim(line))
            .count();
        if claims > 0 {
            out.push(UnreadClaims {
                file: rel.to_path_buf(),
                extension: extension.to_string(),
                claims,
            });
        }
    }
    Ok(out)
}

/// Whether a line has `@aristo intent(` or `@aristo assume(` right after
/// something that opens or continues a comment: `//`, `#`, `--`, `/*`,
/// `*`, `;`, `%` or `<!--`.
fn spells_claim(line: &str) -> bool {
    line.match_indices("@aristo").any(|(at, marker)| {
        let rest = line[at + marker.len()..].trim_start();
        line[..at]
            .trim_end()
            .ends_with(['/', '#', '-', '*', ';', '%', '!'])
            && ["intent", "assume"].iter().any(|kind| {
                rest.strip_prefix(kind)
                    .is_some_and(|args| args.trim_start().starts_with('('))
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::walk::walk_directory_with;

    fn write(root: &Path, rel: &str, content: &str) {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    fn unread(root: &Path, excludes: &[&str]) -> Vec<(String, usize)> {
        let opts = WalkOptions::from_patterns(excludes).unwrap();
        unread_claims_with(root, &opts)
            .unwrap()
            .into_iter()
            .map(|u| (u.file.display().to_string(), u.claims))
            .collect()
    }

    #[test]
    fn a_claim_is_either_read_or_reported() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let slashes = "// @aristo intent(\"returns one\")\n";
        write(root, "src/lib.js", &format!("{slashes}function f() {{}}"));
        write(root, "src/old.JS", &format!("{slashes}function f() {{}}"));
        write(
            root,
            "app/a.rb",
            "# @aristo intent(\"x\")\n# @aristo assume( \"y\")\ndef f; end",
        );
        write(root, "db/q.sql", "SELECT 1; -- @aristo   intent (\"z\")");
        write(
            root,
            "src/A.java",
            "/**\n * @aristo intent(\"w\")\n */\nclass A {}",
        );

        let read: Vec<_> = walk_directory_with(root, &WalkOptions::none())
            .unwrap()
            .into_iter()
            .map(|a| a.file.display().to_string())
            .collect();
        assert_eq!(read, ["src/lib.js"]);
        assert_eq!(
            unread(root, &[]),
            [
                ("app/a.rb".to_string(), 2),
                ("db/q.sql".to_string(), 1),
                ("src/A.java".to_string(), 1),
                ("src/old.JS".to_string(), 1),
            ]
        );
    }

    #[test]
    fn skipped_directories_and_excludes_are_not_reported() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        for file in ["node_modules/a.rb", "target/a.rb", "gen/a.rb", "lib/a.rb"] {
            write(root, file, "# @aristo intent(\"x\")\n");
        }
        assert_eq!(unread(root, &["gen/**"]), [("lib/a.rb".to_string(), 1)]);
    }

    #[test]
    fn only_a_claim_in_a_comment_counts() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        write(root, "README.md", "// @aristo intent(\"an example\")\n");
        write(root, "data.json", "{\"a\": \"// @aristo intent(1)\"}\n");
        write(
            root,
            "a.rb",
            "# @aristo is a tool\n# @aristo intentional\nputs '@aristo intent('\n# see @aristo intent(x)\n",
        );
        std::fs::write(root.join("b.rb"), b"\xff\xfe\x00# nothing here\n").unwrap();
        assert_eq!(unread(root, &[]), []);
    }
}
