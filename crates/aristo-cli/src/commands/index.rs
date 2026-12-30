//! The indexer: walk source, parse annotations, build `.aristo/index.toml`
//! entries, detect cycles, write atomically. `aristo stamp` drives it;
//! the helpers here are shared by every command that reads the index.

use std::collections::{btree_map::Entry, BTreeMap, HashMap};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use aristo_core::id;
use aristo_core::index::{
    AnnotationId, AnnotationKind, AssumeEntry, BindingState, IndexEntry, IntentEntry, ParentLink,
    Status, VerifyLevel, VerifyMethod,
};
use aristo_core::walk::{DiscoveredAnnotation, ParentRaw, WalkOptions};

use crate::{CliError, CliResult, Workspace};

/// `(id-keyed entries, id → parent ids)` — the two parallel maps
/// the index walk builds in one pass: the first becomes the
/// `IndexFile.entries`, the second feeds [`detect_cycles`].
pub(crate) type BuiltEntries = (
    BTreeMap<AnnotationId, IndexEntry>,
    HashMap<AnnotationId, Vec<AnnotationId>>,
);

pub(crate) fn workspace_or_error() -> CliResult<Workspace> {
    Workspace::find(None).map_err(|e| match e {
        crate::WorkspaceError::NotFound { searched_from } => {
            CliError::NotInWorkspace { searched_from }
        }
    })
}

/// Read the workspace's `[index]` config and turn it into a
/// [`WalkOptions`]. Bad glob patterns surface as a hard error — the user
/// authored them and needs to know they don't compile.
pub(crate) fn walk_options_from_workspace(ws: &Workspace) -> CliResult<WalkOptions> {
    let cfg = ws.load_config();
    WalkOptions::from_index_config(&cfg.index).map_err(|e| CliError::Other {
        message: format!("aristo.toml [index].exclude: {e}"),
        exit_code: 2,
    })
}

#[aristo::intent(
    "Every discovered annotation gets an id: the user-written `id =` if \
     present, otherwise a deterministic content-addressed `aret_…` id \
     derived from the annotation's kind, text, and site. The build never \
     returns an entry without an id; there is no `unindexed` half-state. \
     Because the generated id is a pure function of identity, re-stamping \
     unchanged source mints the same ids, so the index keeps each entry's \
     prior status and proof instead of treating it as removed-then-new.",
    verify = "test",
    id = "build_entries_assigns_deterministic_ids_when_missing"
)]
pub(crate) fn build_entries(
    discovered: &[DiscoveredAnnotation],
    _root: &Path,
) -> CliResult<BuiltEntries> {
    let mut entries: BTreeMap<AnnotationId, IndexEntry> = BTreeMap::new();
    let mut parents_map: HashMap<AnnotationId, Vec<AnnotationId>> = HashMap::new();
    let mut skipped = 0usize;
    // Counts idless annotations per identity bucket so duplicates that would
    // otherwise mint the same deterministic id get distinct source-order
    // ordinals. Keyed exactly the way `id::deterministic_id` hashes (ID-D2).
    let mut ordinal_counter: HashMap<(AnnotationKind, String, String), usize> = HashMap::new();

    for d in discovered {
        let Some(ann_id) = resolve_id(d, &mut skipped, &mut ordinal_counter) else {
            continue;
        };
        let Some(parent_ids) = resolve_parent_ids(d, &mut skipped) else {
            continue;
        };
        let Some(verify) = resolve_verify(d, &mut skipped) else {
            continue;
        };

        let Entry::Vacant(slot) = entries.entry(ann_id.clone()) else {
            eprintln!(
                "warning: skipping {}:{}: duplicate id `{}` (each id must appear at most once)",
                d.file.display(),
                d.annotation.line,
                ann_id.as_str()
            );
            skipped += 1;
            continue;
        };
        let parent_link = parent_link_from_ids(&parent_ids);
        let entry = build_index_entry(d, parent_link, verify);
        slot.insert(entry);
        parents_map.insert(ann_id, parent_ids);
    }

    if skipped > 0 {
        eprintln!("→ Skipped {skipped} annotation(s) due to validation errors above");
    }
    Ok((entries, parents_map))
}

fn resolve_id(
    d: &DiscoveredAnnotation,
    skipped: &mut usize,
    ordinal_counter: &mut HashMap<(AnnotationKind, String, String), usize>,
) -> Option<AnnotationId> {
    match &d.annotation.id {
        Some(s) => match AnnotationId::parse(s) {
            Ok(id) => Some(id),
            Err(e) => {
                eprintln!(
                    "warning: skipping {}:{}: invalid id `{s}`: {e}",
                    d.file.display(),
                    d.annotation.line
                );
                *skipped += 1;
                None
            }
        },
        None => {
            // No user-written id → derive a deterministic content-addressed
            // one from (kind, text, site). Uses the LINE-FREE site
            // (`ExtractedAnnotation.site`, not the index entry's
            // `"… (line N)"`) so unrelated line shifts don't re-churn the id.
            let key = id::id_bucket_key(d.annotation.kind, &d.annotation.text, &d.annotation.site);
            let ordinal = ordinal_counter.entry(key).or_insert(0);
            let resolved = id::deterministic_id(
                d.annotation.kind,
                &d.annotation.text,
                &d.annotation.site,
                *ordinal,
            );
            *ordinal += 1;
            Some(resolved)
        }
    }
}

fn resolve_parent_ids(d: &DiscoveredAnnotation, skipped: &mut usize) -> Option<Vec<AnnotationId>> {
    let raws: Vec<&str> = match &d.annotation.parent {
        None => Vec::new(),
        Some(ParentRaw::Single(s)) => vec![s.as_str()],
        Some(ParentRaw::Multiple(ss)) => ss.iter().map(String::as_str).collect(),
    };
    let mut out = Vec::with_capacity(raws.len());
    for raw in raws {
        match AnnotationId::parse(raw) {
            Ok(id) => out.push(id),
            Err(e) => {
                eprintln!(
                    "warning: skipping {}:{}: invalid parent id `{raw}`: {e}",
                    d.file.display(),
                    d.annotation.line
                );
                *skipped += 1;
                return None;
            }
        }
    }
    Some(out)
}

fn resolve_verify(d: &DiscoveredAnnotation, skipped: &mut usize) -> Option<VerifyLevel> {
    match parse_verify(&d.annotation.verify, d) {
        Ok(v) => Some(v),
        Err(e) => {
            eprintln!(
                "warning: skipping {}:{}: {}",
                d.file.display(),
                d.annotation.line,
                e
            );
            *skipped += 1;
            None
        }
    }
}

fn parent_link_from_ids(ids: &[AnnotationId]) -> Option<ParentLink> {
    match ids.len() {
        0 => None,
        1 => Some(ParentLink::Single(ids[0].clone())),
        _ => Some(ParentLink::Multiple(ids.to_vec())),
    }
}

fn build_index_entry(
    d: &DiscoveredAnnotation,
    parent: Option<ParentLink>,
    verify: VerifyLevel,
) -> IndexEntry {
    let file_str = d.file.display().to_string();
    let site = format!("{} (line {})", d.annotation.site, d.annotation.line);
    let common_text = d.annotation.text.clone();
    let text_hash = d.annotation.text_hash.clone();
    let body_hash = d.annotation.body_hash.clone();
    let covered_region = d.annotation.covered_region;

    match d.annotation.kind {
        AnnotationKind::Intent => IndexEntry::Intent(IntentEntry {
            text: common_text,
            verify,
            status: Status::Unknown,
            text_hash,
            body_hash,
            file: file_str,
            site,
            covered_region,
            binding: BindingState::Local,
            parent,
            last_critiqued_at_text_hash: None,
            last_critique_finding_count: None,
        }),
        AnnotationKind::Assume => IndexEntry::Assume(AssumeEntry {
            text: common_text,
            status: Status::Unknown,
            text_hash,
            body_hash,
            file: file_str,
            site,
            covered_region,
            linked: None,
            parent,
        }),
    }
}

fn parse_verify(raw: &Option<String>, d: &DiscoveredAnnotation) -> CliResult<VerifyLevel> {
    let Some(raw) = raw else {
        // No `verify =` argument → resolves to project default at verify
        // time; in the index we record `true` as the placeholder
        // ("project default"), matching ConfigFile.verify.default_method's
        // resolution rule.
        return Ok(VerifyLevel::Bool(true));
    };
    // The walker captures verify as raw token text (`true`, `false`,
    // `"test"`, `"neural"`, `"full"`, etc.). Strip surrounding quotes for
    // string-form values.
    let trimmed = raw.trim();
    let inner = trimmed.strip_prefix('"').and_then(|s| s.strip_suffix('"'));
    Ok(match (trimmed, inner) {
        ("true", _) => VerifyLevel::Bool(true),
        ("false", _) => VerifyLevel::Bool(false),
        (_, Some("false")) => VerifyLevel::Bool(false),
        (_, Some("test")) => VerifyLevel::Method(VerifyMethod::Test),
        (_, Some("neural")) => VerifyLevel::Method(VerifyMethod::Neural),
        (_, Some("full")) => VerifyLevel::Method(VerifyMethod::Full),
        _ => {
            return Err(CliError::Other {
                message: format!(
                    "invalid verify value `{raw}` at {}:{} (expected true, false, \"false\", \"test\", \"neural\", or \"full\")",
                    d.file.display(),
                    d.annotation.line
                ),
                exit_code: 2,
            });
        }
    })
}

#[aristo::intent(
    "Each writer exclusively creates its own temporary file in the \
     target directory and renames it over the target only after writing \
     all bytes. Even if a concurrent writer crashes, readers see only \
     the prior state or a complete replacement, never a partial file. \
     Targets ending in `.tmp` (ignoring case and trailing dots or spaces) \
     are refused. A path that the file system resolves to a staging file \
     some other way (ignorable characters, streams, links) is out of scope.",
    verify = "neural",
    id = "atomic_write_via_tempfile_rename"
)]
pub(crate) fn atomic_write(target: &Path, content: &str) -> CliResult<()> {
    if target.file_name().is_some_and(is_staging_name) {
        return Err(CliError::Other {
            message: format!(
                "refusing to write {}: names ending in .tmp are reserved for staging files",
                target.display()
            ),
            exit_code: 1,
        });
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let (tmp, mut file) = create_write_temp(target)?;
    let written = file.write_all(content.as_bytes());
    drop(file);
    if let Err(err) = written.and_then(|()| fs::rename(&tmp, target)) {
        if let Err(cleanup) = fs::remove_file(&tmp) {
            eprintln!("warning: cannot remove {}: {cleanup}", tmp.display());
        }
        return Err(err.into());
    }
    Ok(())
}

/// Staging names end in `.tmp`. Case-insensitive file systems, Windows
/// trailing-dot/space trimming and 8.3 short names all keep that suffix,
/// so refusing it rules out every alias of a staging file.
fn is_staging_name(name: &std::ffi::OsStr) -> bool {
    let name = name.to_string_lossy();
    let trimmed = name.trim_end_matches(['.', ' ']).as_bytes();
    trimmed.len() >= 4 && trimmed[trimmed.len() - 4..].eq_ignore_ascii_case(b".tmp")
}

fn create_write_temp(target: &Path) -> io::Result<(PathBuf, fs::File)> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let pid = std::process::id();
    loop {
        let seq = NEXT.fetch_add(1, Ordering::Relaxed);
        let tmp = target.with_file_name(format!(".aristo-{pid}-{seq}.toml.tmp"));
        match fs::File::create_new(&tmp) {
            Ok(file) => return Ok((tmp, file)),
            // A previous process with the same PID may have crashed mid-write.
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
}

pub(crate) fn now_rfc3339() -> String {
    use time::format_description::well_known::Rfc3339;
    use time::OffsetDateTime;
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    use aristo_core::walk::AnnotationForm;

    #[test]
    fn atomic_write_stages_overlapping_writes_in_distinct_files() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("test-review.toml");
        let (a, mut first) = create_write_temp(&target).unwrap();
        first.write_all(b"first").unwrap();
        drop(first);

        // Pause B between open and write. Publishing A must not expose B's empty file.
        let (b, mut second) = create_write_temp(&target).unwrap();
        fs::rename(&a, &target).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"first");
        assert_ne!(a, b);
        second.write_all(b"partial").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"first");
    }

    #[test]
    fn atomic_write_refuses_targets_that_could_alias_a_staging_file() {
        let dir = tempfile::tempdir().unwrap();
        for name in [
            ".aristo-1-0.toml.tmp",
            "REPORT.TMP",
            "notes.tmp. ",
            "x.Tmp..",
        ] {
            let target = dir.path().join(name);
            let err = atomic_write(&target, "new").unwrap_err().to_string();
            assert!(err.contains("reserved for staging"), "{name}: {err}");
        }
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn atomic_write_cleans_up_after_a_failed_rename() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("index.toml");
        fs::create_dir(&target).unwrap();
        assert!(atomic_write(&target, "new").is_err());
        assert!(target.is_dir());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn parse_verify_handles_all_documented_forms() {
        let dummy = DiscoveredAnnotation {
            file: std::path::PathBuf::from("x.rs"),
            annotation: aristo_core::walk::ExtractedAnnotation {
                kind: AnnotationKind::Intent,
                form: AnnotationForm::Attribute,
                text: "x".to_string(),
                verify: None,
                parent: None,
                id: None,
                site: "fn x".to_string(),
                line: 1,
                covered_region: aristo_core::index::CoveredRegion::Function,
                text_hash: aristo_core::hash::text_hash("x"),
                body_hash: aristo_core::hash::body_hash("x"),
            },
        };
        assert_eq!(
            parse_verify(&None, &dummy).unwrap(),
            VerifyLevel::Bool(true)
        );
        assert_eq!(
            parse_verify(&Some("true".into()), &dummy).unwrap(),
            VerifyLevel::Bool(true)
        );
        assert_eq!(
            parse_verify(&Some("false".into()), &dummy).unwrap(),
            VerifyLevel::Bool(false)
        );
        assert_eq!(
            parse_verify(&Some("\"test\"".into()), &dummy).unwrap(),
            VerifyLevel::Method(VerifyMethod::Test)
        );
        assert_eq!(
            parse_verify(&Some("\"neural\"".into()), &dummy).unwrap(),
            VerifyLevel::Method(VerifyMethod::Neural)
        );
        assert_eq!(
            parse_verify(&Some("\"full\"".into()), &dummy).unwrap(),
            VerifyLevel::Method(VerifyMethod::Full)
        );
        assert_eq!(
            parse_verify(&Some("\"false\"".into()), &dummy).unwrap(),
            VerifyLevel::Bool(false)
        );
        assert!(parse_verify(&Some("\"yolo\"".into()), &dummy).is_err());
    }
}
