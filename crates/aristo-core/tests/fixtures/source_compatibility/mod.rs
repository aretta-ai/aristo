//! Fixed Rust/C reference outputs for the source-provider refactor.
//!
//! What the references record, since issues #108, #109 and #110 were fixed:
//! a Rust statement claim hashes the statement that follows it; Rust and C
//! both hash the file's own bytes, so a CRLF checkout has its own body hash
//! wherever the covered code spans a line break; a generated id is scoped to
//! its file; identical idless claims are reported and left out of the index;
//! and a C claim inside an include guard is read.
//!
//! One known issue is still pinned deliberately, not as intended behaviour:
//! Q1: a raw-string `verify` literal (`verify = r#"test"#`) is not decoded,
//!     so `aristo stamp` reports the claim and leaves it out of the index.
//! A fix must update these references explicitly.
//!
//! A row whose `index_id` is null is a claim `aristo stamp` leaves out; its
//! `warning` is the line `stamp` prints for it.

use serde_json::Value;
use std::fs;

const EXPECTED: &str = include_str!("expected.json");

pub fn workspace(crlf: bool) -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    fs::write(
        tmp.path().join("aristo.toml"),
        "[doc]\ncommit_artifacts = false\n",
    )
    .unwrap();
    for (name, source) in [
        ("a.rs", include_str!("a.rs")),
        ("b.c", include_str!("b.c")),
        ("c.rs", include_str!("c.rs")),
        ("d.h", include_str!("d.h")),
        ("e.h", include_str!("e.h")),
    ] {
        // Construct both byte profiles independently of Git's checkout settings.
        let source = source.replace("\r\n", "\n");
        fs::write(
            tmp.path().join(name),
            if crlf {
                source.replace('\n', "\r\n")
            } else {
                source
            },
        )
        .unwrap();
    }
    tmp
}

pub fn expected(crlf: bool) -> Vec<Value> {
    let mut rows: Vec<Value> = serde_json::from_str(EXPECTED).unwrap();
    for row in &mut rows {
        if let Some(hash) = row.as_object_mut().unwrap().remove("crlf_body_hash") {
            if crlf {
                row["body_hash"] = hash;
            }
        }
    }
    rows
}
