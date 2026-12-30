//! `aristo show <selector>` — look up a single annotation (or set of
//! co-located annotations for `fn name` / `file:line`) by selector.
//!
//! Selectors:
//! - bare id: `returns_forty_two`, `aristos:foo`, `aret_a1b2c3d4`
//! - by item name: `fn name`, `mod name`, `struct name`, `enum name`,
//!   `trait name`, `impl name`, `type name`, `class name`, `interface name`,
//!   `const name`, `field name` (including dotted members)
//! - by source location: `<file>:<line>`
//!
//! Output modes (per F3-a in mockup 06): plain text by default, `--json`
//! / `--toml` for piping. The structured shape mirrors `.aristo/index.toml`
//! plus an `id` field (which is the table key on disk).

use std::fs;

use aristo_core::canon::cache::CanonMatchesFile;
use aristo_core::index::{
    AnnotationId, AssumeEntry, BindingState, IdNamespace, IndexEntry, IndexFile, IntentEntry,
    ParentLink, Sha256, Status, VerifyLevel, VerifyMethod,
};
use serde::Serialize;

use crate::commands::index::workspace_or_error;
use crate::{CliError, CliResult, Workspace};

/// How to render a found entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OutputMode {
    Text,
    Json,
    Toml,
}

pub(crate) fn run(selector: &str, mode: OutputMode) -> CliResult<()> {
    let ws = workspace_or_error()?;
    let index = load_index(&ws)?;
    let parsed = parse_selector(selector);
    match parsed {
        Selector::Id(raw) => show_by_id(&ws, &index, &raw, mode),
        Selector::Item { kind, name } => show_by_item(&ws, &index, kind, &name, mode),
        Selector::FileLine { file, line } => show_by_file_line(&ws, &index, &file, line, mode),
    }
}

// ─── Selector parsing ──────────────────────────────────────────────────────

#[derive(Debug, PartialEq, Eq)]
enum Selector {
    Id(String),
    Item { kind: ItemKind, name: String },
    FileLine { file: String, line: u32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ItemKind {
    Fn,
    Mod,
    Struct,
    Enum,
    Trait,
    Impl,
    Type,
    Class,
    Interface,
    Const,
    Field,
}

impl ItemKind {
    fn label(self) -> &'static str {
        match self {
            ItemKind::Fn => "fn",
            ItemKind::Mod => "mod",
            ItemKind::Struct => "struct",
            ItemKind::Enum => "enum",
            ItemKind::Trait => "trait",
            ItemKind::Impl => "impl",
            ItemKind::Type => "type",
            ItemKind::Class => "class",
            ItemKind::Interface => "interface",
            ItemKind::Const => "const",
            ItemKind::Field => "field",
        }
    }
}

fn parse_selector(raw: &str) -> Selector {
    // `<keyword> <name>` form.
    if let Some((head, rest)) = raw.split_once(' ') {
        let kind = match head {
            "fn" => Some(ItemKind::Fn),
            "mod" => Some(ItemKind::Mod),
            "struct" => Some(ItemKind::Struct),
            "enum" => Some(ItemKind::Enum),
            "trait" => Some(ItemKind::Trait),
            "impl" => Some(ItemKind::Impl),
            "type" => Some(ItemKind::Type),
            "class" => Some(ItemKind::Class),
            "interface" => Some(ItemKind::Interface),
            "const" => Some(ItemKind::Const),
            "field" => Some(ItemKind::Field),
            _ => None,
        };
        if let Some(kind) = kind {
            return Selector::Item {
                kind,
                name: rest.trim().to_string(),
            };
        }
    }
    // `<file>:<line>` form. Distinguished from the `aristos:` id
    // namespace by requiring the right-hand side to parse as a u32 — id
    // suffixes never start with a digit (validated by AnnotationId::parse).
    if let Some((path, tail)) = raw.rsplit_once(':') {
        if let Ok(line) = tail.parse::<u32>() {
            return Selector::FileLine {
                file: path.to_string(),
                line,
            };
        }
    }
    Selector::Id(raw.to_string())
}

// ─── Index loading ─────────────────────────────────────────────────────────

pub(crate) fn read_index(path: &std::path::Path) -> CliResult<IndexFile> {
    read_cache(path).map(|(index, _)| index)
}

fn read_cache(path: &std::path::Path) -> CliResult<(IndexFile, String)> {
    if !path.is_file() {
        return Err(CliError::Other {
            message: format!(
                "no .aristo/index.toml at {}\n\
                 hint: run `aristo stamp` to build one",
                path.display()
            ),
            exit_code: 2,
        });
    }
    let text = fs::read_to_string(path).map_err(CliError::Io)?;
    let index = toml::from_str(&text).map_err(|e| CliError::Other {
        message: format!("parsing {}: {e}", path.display()),
        exit_code: 1,
    })?;
    Ok((index, text))
}

#[aristo::intent(
    "A generated index cannot keep a claim verified after its source or \
     proof changes. Readers use the current source and proof files without \
     repairing or creating the on-disk cache.",
    verify = "test",
    id = "reads_use_current_source_and_proofs"
)]
pub(crate) fn load_index(ws: &Workspace) -> CliResult<IndexFile> {
    let Ok((mut cached, raw)) = read_cache(&ws.index_path()) else {
        return super::stamp::regenerate_index(ws);
    };

    if source_is_current(ws, &raw) {
        // The key covers source and canon, never verification. Even files
        // outside the walk can be cited grounds. A missing proof must leave
        // Unknown, not the verdict from the last stamp.
        for entry in cached.entries.values_mut() {
            super::stamp::set_status(entry, Status::Unknown);
        }
        super::stamp::merge_status_from_proofs(&mut cached.entries, ws)?;
        return Ok(cached);
    }

    // Preserve explicit, hand-authored inventories (index-as-local-cache,
    // as-built slices 3–7). These have entries but no generation metadata.
    // All SDK writers populate it, including pre-fingerprint stamp and init.
    if !raw.starts_with(CACHE_TAG)
        && cached.meta.schema_version == 1
        && cached.meta.generated_by.is_none()
        && cached.meta.generated_at.is_none()
        && cached.meta.source_root.is_none()
        && !cached.entries.is_empty()
    {
        return Ok(cached);
    }

    let mut current = super::stamp::regenerate_index(ws)?;
    // Only critique/apply knows which findings were accepted. Its skip hint
    // belongs to an id and exact claim hash, not to the implementation body.
    for (id, entry) in &mut current.entries {
        if let (IndexEntry::Intent(now), Some(IndexEntry::Intent(old))) =
            (entry, cached.entries.get(id))
        {
            if old.last_critiqued_at_text_hash.as_ref() == Some(&now.text_hash) {
                now.last_critiqued_at_text_hash
                    .clone_from(&old.last_critiqued_at_text_hash);
                now.last_critique_finding_count = old.last_critique_finding_count;
            }
        }
    }
    Ok(current)
}

// Bump when extraction changes even if the package version does not.
const CACHE_TAG: &str = "# aristo-source-v4 ";

#[aristo::intent(
    "Source cache identity covers config, canon, and every included path and its bytes. \
     Replacing contents without changing length or modification time \
     invalidates the cache just as adding or removing a file does.",
    verify = "test",
    id = "source_cache_covers_paths_and_contents"
)]
pub(super) fn source_key(ws: &Workspace) -> Option<Sha256> {
    let opts = super::index::walk_options_from_workspace(ws).ok()?;
    let mut files = aristo_core::walk::walk_for_freshness_with(&ws.root, &opts).ok()?;
    files.push(ws.config_path());
    let canon = ws.canon_matches_path();
    if canon.try_exists().ok()? {
        files.push(canon);
    }
    let mut manifest = env!("CARGO_PKG_VERSION").as_bytes().to_vec();
    // The walker supplies deterministic order. NUL cannot occur in a path
    // and each content digest is fixed width; never join lossy path strings.
    for path in files {
        let rel = path.strip_prefix(&ws.root).ok()?;
        manifest.push(0);
        manifest.extend_from_slice(rel.as_os_str().as_encoded_bytes());
        manifest.push(0);
        let digest = Sha256::from_bytes(&fs::read(&path).ok()?);
        manifest.extend_from_slice(digest.as_str().as_bytes());
    }
    Some(Sha256::from_bytes(&manifest))
}

fn cache_header(key: &Sha256, toml: &str) -> String {
    format!("{CACHE_TAG}{key} {}", Sha256::from_bytes(toml.as_bytes()))
}

/// Keep the hint and its payload in one atomic write. A TOML comment
/// preserves the schema; other writers can safely omit it to force a miss.
pub(super) fn tag_cache(ws: &Workspace, before: Option<Sha256>, toml: String) -> String {
    match before {
        Some(key) if source_key(ws).as_ref() == Some(&key) => {
            format!("{}\n{toml}", cache_header(&key, &toml))
        }
        _ => toml,
    }
}

fn source_is_current(ws: &Workspace, raw: &str) -> bool {
    let Some((header, toml)) = raw.split_once('\n') else {
        return false;
    };
    header.starts_with(CACHE_TAG)
        && source_key(ws).is_some_and(|key| header == cache_header(&key, toml))
}

// ─── Lookup paths ──────────────────────────────────────────────────────────

fn show_by_id(ws: &Workspace, index: &IndexFile, raw: &str, mode: OutputMode) -> CliResult<()> {
    let parsed = AnnotationId::parse(raw).ok();
    let entry = parsed.as_ref().and_then(|id| index.entries.get(id));
    match (parsed, entry) {
        (Some(id), Some(entry)) => emit_one(ws, &id, entry, index, mode),
        _ => Err(no_id_error(index, raw)),
    }
}

fn show_by_item(
    ws: &Workspace,
    index: &IndexFile,
    kind: ItemKind,
    name: &str,
    mode: OutputMode,
) -> CliResult<()> {
    let matches: Vec<(&AnnotationId, &IndexEntry)> = index
        .entries
        .iter()
        .filter(|(_, e)| site_matches(entry_site(e), kind, name))
        .collect();

    match matches.len() {
        0 => Err(CliError::Other {
            message: format!(
                "No items matching `{} {name}` found in indexed source files.\n\
                 \n\
                 Try:\n  \
                   * `aristo list --filter file=<path>` to see annotations in a file\n  \
                   * `aristo stamp` to refresh if you've added new sources",
                kind.label()
            ),
            exit_code: 1,
        }),
        1 => {
            let (id, entry) = matches[0];
            emit_one(ws, id, entry, index, mode)
        }
        n => emit_disambiguation(kind, name, n, &matches, mode),
    }
}

fn show_by_file_line(
    ws: &Workspace,
    index: &IndexFile,
    file: &str,
    line: u32,
    mode: OutputMode,
) -> CliResult<()> {
    let matches: Vec<(&AnnotationId, &IndexEntry)> = index
        .entries
        .iter()
        .filter(|(_, e)| entry_file(e) == file && site_line(e) == Some(line))
        .collect();

    if matches.is_empty() {
        return Err(CliError::Other {
            message: format!(
                "No annotation at {file}:{line} in the index.\n\
                 hint: line numbers must match an annotation's source line exactly; \
                 use `aristo list --filter file={file}` to see what's indexed."
            ),
            exit_code: 1,
        });
    }
    if matches.len() == 1 {
        let (id, entry) = matches[0];
        return emit_one(ws, id, entry, index, mode);
    }
    // Multiple annotations sharing one source line — list all.
    emit_disambiguation(
        ItemKind::Fn,
        &format!("{file}:{line}"),
        matches.len(),
        &matches,
        mode,
    )
}

// ─── Selector matching ─────────────────────────────────────────────────────

fn site_matches(site: &str, kind: ItemKind, name: &str) -> bool {
    // Index entry's `site` is e.g. `"fn balance_non_root (line 3010)"` (per
    // build_entries in commands/index.rs). Match the leading kind + name
    // tokens regardless of trailing line annotation.
    let (head, _) = split_site(site);
    let expected_prefix = format!("{} {name}", kind.label());
    head == expected_prefix || head.starts_with(&format!("{expected_prefix}::"))
}

fn entry_site(entry: &IndexEntry) -> &str {
    match entry {
        IndexEntry::Intent(e) => &e.site,
        IndexEntry::Assume(e) => &e.site,
    }
}

fn entry_file(entry: &IndexEntry) -> &str {
    match entry {
        IndexEntry::Intent(e) => &e.file,
        IndexEntry::Assume(e) => &e.file,
    }
}

/// Only the final ` (line N)` is stamped by the index. A quoted
/// TypeScript method name can itself contain ` (line 99)`.
pub(super) fn split_site(site: &str) -> (&str, Option<u32>) {
    match site.rsplit_once(" (line ") {
        Some((item, line)) => (item, line.strip_suffix(')').and_then(|n| n.parse().ok())),
        None => (site, None),
    }
}

pub(super) fn site_line(entry: &IndexEntry) -> Option<u32> {
    split_site(entry_site(entry)).1
}

// ─── Did-you-mean ──────────────────────────────────────────────────────────

fn no_id_error(index: &IndexFile, raw: &str) -> CliError {
    let mut message = format!("no annotation with id `{raw}`.");
    if let Some(suggestions) = did_you_mean(index, raw) {
        message.push_str("\n\nDid you mean:");
        for (id, entry) in suggestions {
            message.push_str(&format!("\n  * {id}  ({})", entry_file(entry)));
        }
    } else {
        message.push_str(
            "\nTry `aristo list` to see what's indexed, or \
             `aristo show fn <name>` to look up by item.",
        );
    }
    CliError::Other {
        message,
        exit_code: 1,
    }
}

#[aristo::intent(
    "The Levenshtein threshold is tuned to suppress unrelated ids: too \
     loose floods the user with noise, too tight hides real typos. Both \
     regressions silently erode trust in the \"did you mean\" signal \
     until it gets ignored.",
    verify = "neural",
    id = "did_you_mean_threshold_filters_noise"
)]
/// Pick up to 3 close ids by Levenshtein distance, capped at one third of
/// the query length so unrelated ids don't bubble up.
fn did_you_mean<'a>(
    index: &'a IndexFile,
    raw: &str,
) -> Option<Vec<(&'a AnnotationId, &'a IndexEntry)>> {
    let max_dist = (raw.len() / 3).max(1);
    let mut scored: Vec<(usize, &AnnotationId, &IndexEntry)> = index
        .entries
        .iter()
        .map(|(id, e)| (levenshtein(raw, id.as_str()), id, e))
        .filter(|(d, _, _)| *d <= max_dist)
        .collect();
    if scored.is_empty() {
        return None;
    }
    scored.sort_by_key(|(d, _, _)| *d);
    Some(
        scored
            .into_iter()
            .take(3)
            .map(|(_, id, e)| (id, e))
            .collect(),
    )
}

/// Standard iterative Levenshtein. O(|a|·|b|) time, O(min(|a|,|b|)) space.
fn levenshtein(a: &str, b: &str) -> usize {
    if a.is_empty() {
        return b.chars().count();
    }
    if b.is_empty() {
        return a.chars().count();
    }
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut curr: Vec<usize> = vec![0; b.len() + 1];
    for (i, ac) in a.iter().enumerate() {
        curr[0] = i + 1;
        for (j, bc) in b.iter().enumerate() {
            let cost = if ac == bc { 0 } else { 1 };
            curr[j + 1] = (curr[j] + 1).min(prev[j + 1] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[b.len()]
}

// ─── Output formatting ─────────────────────────────────────────────────────

fn emit_one(
    ws: &Workspace,
    id: &AnnotationId,
    entry: &IndexEntry,
    index: &IndexFile,
    mode: OutputMode,
) -> CliResult<()> {
    match mode {
        OutputMode::Text => {
            print!("{}", format_text(id, entry, index));
            print!("{}", format_canon_binding(ws, id, entry));
            Ok(())
        }
        OutputMode::Json => {
            let record = ShowRecord::from_entry(id, entry, index);
            let s = serde_json::to_string_pretty(&record).map_err(|e| CliError::Other {
                message: format!("serializing show record as JSON: {e}"),
                exit_code: 1,
            })?;
            println!("{s}");
            Ok(())
        }
        OutputMode::Toml => {
            // Mirror the on-disk schema: a single quoted-key table with the
            // entry's fields. Re-using the IndexFile serializer with one
            // entry gives us byte-for-byte index-shape output.
            let mut single = std::collections::BTreeMap::new();
            single.insert(id.clone(), entry.clone());
            let synthetic = aristo_core::index::IndexFile {
                meta: aristo_core::index::Meta {
                    schema_version: 1,
                    generated_by: None,
                    generated_at: None,
                    source_root: None,
                },
                entries: single,
            };
            let s = toml::to_string_pretty(&synthetic).map_err(|e| CliError::Other {
                message: format!("serializing as TOML: {e}"),
                exit_code: 1,
            })?;
            print!("{s}");
            Ok(())
        }
    }
}

fn emit_disambiguation(
    kind: ItemKind,
    name: &str,
    n: usize,
    matches: &[(&AnnotationId, &IndexEntry)],
    mode: OutputMode,
) -> CliResult<()> {
    match mode {
        OutputMode::Text => {
            println!(
                "Found {n} sites matching `{} {name}`. Disambiguate by id, file:line, or item path:",
                kind.label()
            );
            println!();
            for (id, entry) in matches {
                let kind_label = match entry {
                    IndexEntry::Intent(_) => "intent",
                    IndexEntry::Assume(_) => "assume",
                };
                println!(
                    "  {id}  ({kind_label}, status={})\n    {}  - {}",
                    status_label(entry_status(entry)),
                    entry_file(entry),
                    entry_site(entry),
                );
            }
            println!();
            println!("To show one, run: `aristo show <id>` or `aristo show <file>:<line>`");
            Ok(())
        }
        OutputMode::Json => {
            let arr: Vec<ShowRecord> = matches
                .iter()
                .map(|(id, e)| ShowRecord::from_entry(id, e, &empty_index()))
                .collect();
            let s = serde_json::to_string_pretty(&arr).map_err(|e| CliError::Other {
                message: format!("serializing disambiguation as JSON: {e}"),
                exit_code: 1,
            })?;
            println!("{s}");
            Ok(())
        }
        OutputMode::Toml => {
            // Build a synthetic IndexFile with all matches; same shape as
            // single-match TOML emission.
            let mut entries = std::collections::BTreeMap::new();
            for (id, e) in matches {
                entries.insert((*id).clone(), (*e).clone());
            }
            let synthetic = aristo_core::index::IndexFile {
                meta: aristo_core::index::Meta {
                    schema_version: 1,
                    generated_by: None,
                    generated_at: None,
                    source_root: None,
                },
                entries,
            };
            let s = toml::to_string_pretty(&synthetic).map_err(|e| CliError::Other {
                message: format!("serializing as TOML: {e}"),
                exit_code: 1,
            })?;
            print!("{s}");
            Ok(())
        }
    }
}

fn empty_index() -> IndexFile {
    IndexFile {
        meta: aristo_core::index::Meta {
            schema_version: 1,
            generated_by: None,
            generated_at: None,
            source_root: None,
        },
        entries: std::collections::BTreeMap::new(),
    }
}

fn format_text(id: &AnnotationId, entry: &IndexEntry, index: &IndexFile) -> String {
    let mut out = String::new();
    let kind_word = match entry {
        IndexEntry::Intent(_) => "intent",
        IndexEntry::Assume(_) => "assume",
    };
    out.push_str(&format!("{id} ({kind_word})\n"));
    let status = entry_status(entry);
    out.push_str(&format!("  status:    {}\n", status_label(status)));

    if let IndexEntry::Intent(e) = entry {
        out.push_str(&format!("  verify:    {}\n", verify_label(e.verify)));
    }

    out.push_str(&format!("  file:      {}\n", entry_file(entry)));
    out.push_str(&format!("  site:      {}\n", entry_site(entry)));
    out.push_str(&format!(
        "  covered_region: {}\n",
        covered_region_label(entry)
    ));
    out.push_str(&format!("  text_hash: {}\n", entry_text_hash(entry)));
    out.push_str(&format!("  body_hash: {}\n", entry_body_hash(entry)));

    // Server binding (intent only — assume's binding is just `linked`).
    //
    // Per canon-strategy.md §CS10 ("what the card deliberately hides"),
    // the opaque `linked` ref is hidden from the user surface for
    // canon-bound (`aristos:` / `kanon:`) annotations. In Phase 1
    // those `linked` values are synthesized placeholders anyway (see
    // `canon::types::synthesize_phase1_linked` rationale); surfacing
    // them would be misleading. For non-canon BindingState::Bound /
    // Certified entries — i.e., the B5a/B5b server-bound path,
    // distinct from the canon flow — we still render `linked:`
    // because there it's a real server-issued value.
    let is_canon_bound = matches!(id.namespace(), IdNamespace::Aristos | IdNamespace::Kanon);
    if let IndexEntry::Intent(e) = entry {
        match &e.binding {
            BindingState::Local => {}
            BindingState::Bound { linked } => {
                if !is_canon_bound {
                    out.push_str(&format!("  linked:    {linked}\n"));
                }
            }
            BindingState::Certified {
                linked,
                verified_outcome,
                last_verified_at_commit,
            } => {
                if !is_canon_bound {
                    out.push_str(&format!("  linked:    {linked}\n"));
                }
                out.push_str(&format!("  verified_outcome: {verified_outcome}\n"));
                out.push_str(&format!(
                    "  last_verified_at_commit: {last_verified_at_commit}\n"
                ));
            }
        }
    } else if let IndexEntry::Assume(a) = entry {
        if let Some(linked) = &a.linked {
            if !is_canon_bound {
                out.push_str(&format!("  linked:    {linked}\n"));
            }
        }
    }

    if let Some(parent) = entry_parent(entry) {
        out.push_str("  parent:    ");
        let parents: Vec<String> = parent.iter().map(|p| p.to_string()).collect();
        out.push_str(&parents.join(", "));
        out.push('\n');
    }

    out.push('\n');
    out.push_str("  Text:\n");
    for line in entry_text(entry).lines() {
        out.push_str("    ");
        out.push_str(line);
        out.push('\n');
    }

    let children = collect_children(index, id);
    if !children.is_empty() {
        out.push('\n');
        out.push_str(&format!(
            "  Children (annotations with parent = \"{id}\"):\n"
        ));
        for (cid, ce) in children {
            let kind_label = match ce {
                IndexEntry::Intent(_) => "intent",
                IndexEntry::Assume(_) => "assume",
            };
            let verify_str = match ce {
                IndexEntry::Intent(e) => format!(", verify={}", verify_label(e.verify)),
                IndexEntry::Assume(_) => String::new(),
            };
            out.push_str(&format!(
                "    {cid}  ({kind_label}{verify_str}, status={})\n      {}  - {}\n",
                status_label(entry_status(ce)),
                entry_file(ce),
                entry_site(ce),
            ));
        }
    }

    out
}

fn collect_children<'a>(
    index: &'a IndexFile,
    parent_id: &AnnotationId,
) -> Vec<(&'a AnnotationId, &'a IndexEntry)> {
    let mut out: Vec<(&'a AnnotationId, &'a IndexEntry)> = index
        .entries
        .iter()
        .filter(|(_, e)| match entry_parent(e) {
            Some(link) => link.iter().any(|p| p == parent_id),
            None => false,
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(b.0));
    out
}

fn entry_status(entry: &IndexEntry) -> Status {
    match entry {
        IndexEntry::Intent(e) => e.status,
        IndexEntry::Assume(e) => e.status,
    }
}

fn entry_parent(entry: &IndexEntry) -> Option<&ParentLink> {
    match entry {
        IndexEntry::Intent(e) => e.parent.as_ref(),
        IndexEntry::Assume(e) => e.parent.as_ref(),
    }
}

fn entry_text(entry: &IndexEntry) -> &str {
    match entry {
        IndexEntry::Intent(e) => &e.text,
        IndexEntry::Assume(e) => &e.text,
    }
}

fn entry_text_hash(entry: &IndexEntry) -> String {
    match entry {
        IndexEntry::Intent(e) => e.text_hash.to_string(),
        IndexEntry::Assume(e) => e.text_hash.to_string(),
    }
}

fn entry_body_hash(entry: &IndexEntry) -> String {
    match entry {
        IndexEntry::Intent(e) => e.body_hash.to_string(),
        IndexEntry::Assume(e) => e.body_hash.to_string(),
    }
}

fn covered_region_label(entry: &IndexEntry) -> &'static str {
    use aristo_core::index::CoveredRegion::*;
    let region = match entry {
        IndexEntry::Intent(e) => e.covered_region,
        IndexEntry::Assume(e) => e.covered_region,
    };
    match region {
        Function => "function",
        Statement => "statement",
        ImplMethods => "impl_methods",
        ModuleInlineBody => "module_inline_body",
        Type => "type",
        Field => "field",
        Crate => "crate",
        Trait => "trait",
    }
}

pub(crate) fn status_label(status: Status) -> &'static str {
    match status {
        Status::Verified => "verified",
        Status::Tested => "tested",
        Status::Neural => "neural",
        Status::Stale => "stale",
        Status::Orphan => "orphan",
        Status::Forged => "forged",
        Status::Unknown => "unknown",
        Status::PendingDeepen => "pending-deepen",
        Status::Counterexample => "counterexample",
        Status::Inconclusive => "inconclusive",
    }
}

pub(crate) fn verify_label(level: VerifyLevel) -> String {
    match level {
        VerifyLevel::Bool(true) => "true".to_string(),
        VerifyLevel::Bool(false) => "false".to_string(),
        VerifyLevel::Method(VerifyMethod::Test) => "test".to_string(),
        VerifyLevel::Method(VerifyMethod::Neural) => "neural".to_string(),
        VerifyLevel::Method(VerifyMethod::Full) => "full".to_string(),
    }
}

// ─── Structured (JSON) projection ──────────────────────────────────────────
//
// Public shape pinned here so future schema additions to IndexEntry don't
// silently leak into `--json` output without a deliberate update.

#[derive(Debug, Serialize)]
pub(super) struct AnnotationDetails {
    #[serde(skip_serializing_if = "Option::is_none")]
    line: Option<u32>,
    covered_region: &'static str,
    text: String,
    text_hash: String,
    body_hash: String,
}

impl AnnotationDetails {
    pub(super) fn from_entry(entry: &IndexEntry) -> Self {
        Self {
            line: site_line(entry),
            covered_region: covered_region_label(entry),
            text: entry_text(entry).to_string(),
            text_hash: entry_text_hash(entry),
            body_hash: entry_body_hash(entry),
        }
    }
}

#[derive(Debug, Serialize)]
pub(crate) struct ShowRecord {
    pub id: String,
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verify: Option<String>,
    pub status: String,
    pub file: String,
    pub site: String,
    #[serde(flatten)]
    details: AnnotationDetails,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub linked: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verified_outcome: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_verified_at_commit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<ShowChildRecord>,
}

#[derive(Debug, Serialize)]
pub(crate) struct ShowChildRecord {
    pub id: String,
    pub kind: &'static str,
    pub status: String,
    pub file: String,
    pub site: String,
}

impl ShowRecord {
    pub(crate) fn from_entry(id: &AnnotationId, entry: &IndexEntry, index: &IndexFile) -> Self {
        let (kind, verify, linked, outcome, commit) = match entry {
            IndexEntry::Intent(e) => intent_facets(e),
            IndexEntry::Assume(e) => assume_facets(e),
        };
        let parent: Option<Vec<String>> =
            entry_parent(entry).map(|p| p.iter().map(|x| x.to_string()).collect());
        let children: Vec<ShowChildRecord> = collect_children(index, id)
            .into_iter()
            .map(|(cid, ce)| ShowChildRecord {
                id: cid.to_string(),
                kind: match ce {
                    IndexEntry::Intent(_) => "intent",
                    IndexEntry::Assume(_) => "assume",
                },
                status: status_label(entry_status(ce)).to_string(),
                file: entry_file(ce).to_string(),
                site: entry_site(ce).to_string(),
            })
            .collect();
        Self {
            id: id.to_string(),
            kind,
            verify,
            status: status_label(entry_status(entry)).to_string(),
            file: entry_file(entry).to_string(),
            site: entry_site(entry).to_string(),
            details: AnnotationDetails::from_entry(entry),
            linked,
            verified_outcome: outcome,
            last_verified_at_commit: commit,
            parent,
            children,
        }
    }
}

type EntryFacets = (
    &'static str,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

fn intent_facets(e: &IntentEntry) -> EntryFacets {
    let (linked, outcome, commit) = match &e.binding {
        BindingState::Local => (None, None, None),
        BindingState::Bound { linked } => (Some(linked.to_string()), None, None),
        BindingState::Certified {
            linked,
            verified_outcome,
            last_verified_at_commit,
        } => (
            Some(linked.to_string()),
            Some(verified_outcome.to_string()),
            Some(last_verified_at_commit.to_string()),
        ),
    };
    (
        "intent",
        Some(verify_label(e.verify)),
        linked,
        outcome,
        commit,
    )
}

fn assume_facets(e: &AssumeEntry) -> EntryFacets {
    let linked = e.linked.as_ref().map(|l| l.to_string());
    ("assume", None, linked, None, None)
}

// ─── Trust card (PR #10) ──────────────────────────────────────────────────
//
// When `aristo show` displays a canon-bound annotation (id namespace is
// `aristos:` or `kanon:`), append a trust-card block. The card sources
// everything from local state (the index entry + the cache's
// `accepted_matches[..]` for this id) — no network call.
//
// Visual contract per cli-sessions.md "Cross-cutting: aristo show":
// - `aristos:` tier: heavy box-drawing header (═) marking "backed".
// - `kanon:` tier:   light box-drawing header (─) marking "unbacked".
// - Renders `backed_by` for `aristos:`; says plainly that `kanon:` has
//   no verifier behind it yet.
// - Phase 1: no per-user Verification block — that lands in Phase 2
//   alongside the verification execution endpoint (see
//   `_deferred/verification-execution.md`).

fn format_canon_binding(ws: &Workspace, id: &AnnotationId, entry: &IndexEntry) -> String {
    let ns = id.namespace();
    if !matches!(ns, IdNamespace::Aristos | IdNamespace::Kanon) {
        return String::new();
    }
    // Only intent entries can be canon-bound (assumes don't have a
    // binding state). Skip for assumes — though the namespace check
    // upstream should prevent this. The `intent` itself is no longer
    // read inside this block (the trust card now hides `linked` per
    // §CS10, which was the only field we destructured), but the
    // pattern match still has to be exhaustive to confirm "is intent."
    let IndexEntry::Intent(_intent) = entry else {
        return String::new();
    };
    // Read the canon cache for the accepted_matches entry under this id.
    let cache_path = ws.canon_matches_path();
    let cache = CanonMatchesFile::read(&cache_path).unwrap_or_default();
    let accepted = cache
        .entries
        .get(id)
        .and_then(|e| e.accepted_matches.first());

    let (rule_char, tier_label) = match ns {
        IdNamespace::Aristos => ('═', "aristos:  (backed for your scope)"),
        IdNamespace::Kanon => (
            '─',
            "kanon:    (no verification backing yet for :vanilla scope)",
        ),
        _ => unreachable!(),
    };
    let rule: String = std::iter::repeat_n(rule_char, 70).collect();

    let mut out = String::new();
    out.push('\n');
    out.push_str(&rule);
    out.push('\n');
    out.push_str(&format!("  Canon binding — {tier_label}\n"));
    out.push_str(&rule);
    out.push('\n');
    out.push_str(&format!("    id:           {}\n", id.as_str()));
    if let Some(a) = accepted {
        out.push_str(&format!("    canon_id:     {}\n", a.canon_id));
        out.push_str(&format!(
            "    version:      {} (canon {})\n",
            a.version, a.canon_version
        ));
        out.push_str(&format!("    confidence:   {:.2}\n", a.confidence));
        out.push_str(&format!("    bound_at:     {}\n", a.bound_at));
    }
    // Per canon-strategy.md §CS10 ("what the card deliberately hides"),
    // the opaque `linked` ref is intentionally absent from the trust
    // card. In Phase 1 the value is a client-derived placeholder
    // (`synthesize_phase1_linked`); even when Phase 2 makes it a
    // server-issued binding handle, the card still hides it — it's
    // plumbing, not user-facing identity.
    match ns {
        IdNamespace::Aristos => {
            let backed = accepted
                .and_then(|a| a.backed_by.clone())
                .unwrap_or_else(|| "—".to_string());
            out.push_str(&format!("    backed by:    {backed}\n"));
            out.push('\n');
            out.push_str(
                "    Aretta has committed to a verifier for this property; it\n    \
                 isn't wired up yet, so the binding stands without an attached\n    \
                 verification result for now.\n",
            );
        }
        IdNamespace::Kanon => {
            out.push_str("    backed by:    — (no backing yet for your scope)\n");
            out.push('\n');
            out.push_str(
                "    This property is canonically recognized but doesn't have a\n    \
                 verifier behind it yet.\n",
            );
        }
        _ => unreachable!(),
    }
    out.push('\n');
    out.push_str(&rule);
    out.push('\n');
    out
}

#[cfg(test)]
mod load_index_tests {
    use super::*;
    use aristo_core::index::{CoveredRegion, Meta, Sha256};
    use std::collections::BTreeMap;
    use tempfile::TempDir;

    fn make_ws_no_index() -> (TempDir, Workspace) {
        let tmp = TempDir::new().unwrap();
        std::fs::write(
            tmp.path().join("aristo.toml"),
            "[verify]\ndefault_method = \"neural\"\n",
        )
        .unwrap();
        std::fs::create_dir_all(tmp.path().join(".aristo")).unwrap();
        let ws = Workspace::find(Some(tmp.path())).unwrap();
        (tmp, ws)
    }

    #[test]
    fn load_index_does_not_error_when_index_absent() {
        // The whole point of Option B: a missing index is not an error.
        // read_index hard-errors; load_index regenerates an (empty) index.
        let (_tmp, ws) = make_ws_no_index();
        assert!(!ws.index_path().is_file());
        assert!(read_index(&ws.index_path()).is_err());
        let idx = load_index(&ws).expect("load_index must not error on a missing index");
        assert_eq!(idx.entries.len(), 0);
    }

    #[test]
    fn extraction_changes_invalidate_an_otherwise_current_cache() {
        assert_reindexed(1, "f.c", "// @aristo intent(\"one\")\nint one(void) {}");
    }

    #[test]
    fn upgrading_c_syntax_discovers_block_claims_in_unchanged_files() {
        assert_reindexed(2, "f.c", "/* @aristo intent(\"one\") */\nint one(void) {}");
    }

    #[test]
    fn upgrading_shared_headers_rechecks_existing_method_owners() {
        assert_reindexed(
            3,
            "cache.h",
            "struct Cache { int get(); };\n// @aristo intent(\"one\")\nint Cache::get() { return 1; }",
        );
    }

    fn assert_reindexed(generation: u32, file: &str, source: &str) {
        let (_tmp, ws) = make_ws_no_index();
        fs::write(ws.root.join(file), source).unwrap();
        let mut index = crate::commands::stamp::regenerate_index(&ws).unwrap();
        index.entries.clear();
        let payload = toml::to_string(&index).unwrap();
        let raw = format!(
            "# aristo-source-v{generation} {} {}\n{payload}",
            source_key(&ws).unwrap(),
            Sha256::from_bytes(payload.as_bytes())
        );
        fs::write(ws.index_path(), &raw).unwrap();
        assert_eq!(load_index(&ws).unwrap().entries.len(), 1);
        assert_eq!(fs::read_to_string(ws.index_path()).unwrap(), raw);
    }

    #[test]
    fn a_fresh_generated_cache_skips_extraction_but_not_proofs() {
        let (_tmp, ws) = make_ws_no_index();
        let source = ws.root.join("f.rs");
        fs::write(
            &source,
            r#"#[aristo::intent("The result is true.", id = "truth")] fn f() -> bool { true }"#,
        )
        .unwrap();
        let mut index = crate::commands::stamp::regenerate_index(&ws).unwrap();
        index.meta.generated_by = Some("aristo stamp".into());
        let IndexEntry::Intent(entry) = index.entries.values_mut().next().unwrap() else {
            panic!("expected intent")
        };
        entry.status = Status::Neural;
        let key = source_key(&ws);
        let raw = tag_cache(&ws, key.clone(), toml::to_string(&index).unwrap());
        fs::write(ws.index_path(), &raw).unwrap();
        let loaded = load_index(&ws).unwrap();
        assert_eq!(loaded.meta.generated_by, index.meta.generated_by);
        assert_eq!(
            entry_status(loaded.entries.values().next().unwrap()),
            Status::Unknown
        );

        fs::remove_file(source).unwrap();
        assert!(load_index(&ws).unwrap().entries.is_empty());
        // Do not bless a cache if the tree changed during the writer's walk.
        let plain = toml::to_string(&index).unwrap();
        assert_eq!(tag_cache(&ws, key, plain.clone()), plain);
    }

    #[test]
    fn untagged_generated_index_only_carries_matching_critique_markers() {
        let (_tmp, ws) = make_ws_no_index();
        let source = ws.root.join("f.rs");
        let initial = r#"#[aristo::intent("Returns true.", id = "truth")] fn f() -> bool { true }"#;
        fs::write(&source, initial).unwrap();
        let mut index = crate::commands::stamp::regenerate_index(&ws).unwrap();
        let IndexEntry::Intent(entry) = index.entries.values_mut().next().unwrap() else {
            panic!()
        };
        entry.last_critiqued_at_text_hash = Some(entry.text_hash.clone());
        entry.last_critique_finding_count = Some(3);
        entry.status = Status::Neural;
        fs::write(ws.index_path(), toml::to_string(&index).unwrap()).unwrap();
        for (new_source, expected_count) in [
            (initial.replace("{ true }", "{ false }"), Some(3)),
            (initial.replace("Returns true", "Always succeeds"), None),
        ] {
            fs::write(&source, new_source).unwrap();
            let current = load_index(&ws).unwrap();
            let IndexEntry::Intent(now) = current.entries.values().next().unwrap() else {
                panic!()
            };
            assert_eq!(now.status, Status::Unknown);
            assert_eq!(now.last_critique_finding_count, expected_count);
            assert_eq!(
                now.last_critiqued_at_text_hash,
                expected_count.map(|_| now.text_hash.clone())
            );
        }
    }

    #[test]
    fn load_index_reads_local_cache_when_present() {
        // When a local index.toml cache is present, load_index reads it (fast
        // path). A "ghost" entry absent from source proves the cache was read,
        // not regenerated. (On a fresh clone the cache is gitignored/absent, and
        // load_index regenerates instead — see the absent-index test.)
        let (_tmp, ws) = make_ws_no_index();
        let mut entries = BTreeMap::new();
        entries.insert(
            AnnotationId::parse("ghost").unwrap(),
            IndexEntry::Intent(IntentEntry {
                text: "x".into(),
                verify: VerifyLevel::Method(VerifyMethod::Neural),
                status: Status::Unknown,
                text_hash: Sha256::parse(&format!("sha256:{}", "a".repeat(64))).unwrap(),
                body_hash: Sha256::parse(&format!("sha256:{}", "b".repeat(64))).unwrap(),
                file: "src/lib.rs".into(),
                site: "fn foo (line 1)".into(),
                covered_region: CoveredRegion::Function,
                binding: BindingState::Local,
                parent: None,
                last_critiqued_at_text_hash: None,
                last_critique_finding_count: None,
            }),
        );
        let idx = IndexFile {
            meta: Meta {
                schema_version: 1,
                generated_by: None,
                generated_at: None,
                source_root: None,
            },
            entries,
        };
        std::fs::write(ws.index_path(), toml::to_string(&idx).unwrap()).unwrap();
        let loaded = load_index(&ws).unwrap();
        assert_eq!(loaded.entries.len(), 1, "present local cache is read");
        assert!(loaded
            .entries
            .contains_key(&AnnotationId::parse("ghost").unwrap()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bare_id_selector() {
        assert_eq!(parse_selector("foo_bar"), Selector::Id("foo_bar".into()));
        assert_eq!(
            parse_selector("aristos:thing"),
            Selector::Id("aristos:thing".into()),
        );
        assert_eq!(
            parse_selector("aret_a1b2c3d4"),
            Selector::Id("aret_a1b2c3d4".into()),
        );
    }

    #[test]
    fn parses_fn_keyword_selector() {
        assert_eq!(
            parse_selector("fn balance"),
            Selector::Item {
                kind: ItemKind::Fn,
                name: "balance".into(),
            }
        );
    }

    #[test]
    fn ts_selectors_match_indexed_sites_and_directive_lines() {
        for label in [
            "fn parse",
            "fn Store.#read",
            "class Store",
            "interface Cache",
            "type Key",
            "enum State",
            "mod API",
            "const VERSION",
            "field State.Ready",
        ] {
            let Selector::Item { kind, name } = parse_selector(label) else {
                panic!("not an item: {label}");
            };
            assert!(site_matches(&format!("{label} (line 9)"), kind, &name));
            assert!(!site_matches(
                &format!("{label}Extra (line 9)"),
                kind,
                &name
            ));
        }
        assert_eq!(
            parse_selector("src/view.tsx:9"),
            Selector::FileLine {
                file: "src/view.tsx".into(),
                line: 9
            }
        );
    }

    #[test]
    fn parses_struct_keyword_selector() {
        assert_eq!(
            parse_selector("struct BTreeCursor"),
            Selector::Item {
                kind: ItemKind::Struct,
                name: "BTreeCursor".into(),
            }
        );
    }

    #[test]
    fn parses_file_line_selector() {
        assert_eq!(
            parse_selector("src/lib.rs:42"),
            Selector::FileLine {
                file: "src/lib.rs".into(),
                line: 42,
            }
        );
    }

    #[test]
    fn aristos_id_does_not_get_misparsed_as_file_line() {
        // The right side of `:` must parse as u32; `thing` doesn't, so we
        // fall back to the id path.
        assert_eq!(
            parse_selector("aristos:thing"),
            Selector::Id("aristos:thing".into()),
        );
    }

    #[test]
    fn levenshtein_basic() {
        assert_eq!(levenshtein("kitten", "sitting"), 3);
        assert_eq!(levenshtein("", "abc"), 3);
        assert_eq!(levenshtein("abc", ""), 3);
        assert_eq!(levenshtein("same", "same"), 0);
    }

    #[test]
    fn site_matches_strips_line_suffix() {
        assert!(site_matches("fn answer (line 1)", ItemKind::Fn, "answer"));
        assert!(!site_matches(
            "fn answer (line 1)",
            ItemKind::Fn,
            "answer_other"
        ));
        assert!(!site_matches(
            "fn answer (line 1)",
            ItemKind::Struct,
            "answer"
        ));
    }

    #[test]
    fn site_matches_keeps_a_line_marker_inside_the_name() {
        let site = "fn Pick.x (line 99) (line 2)";
        assert!(site_matches(site, ItemKind::Fn, "Pick.x (line 99)"));
        assert!(!site_matches(site, ItemKind::Fn, "Pick.x"));
    }

    #[test]
    fn site_matches_module_qualified_paths() {
        assert!(site_matches(
            "fn outer::inner (line 5)",
            ItemKind::Fn,
            "outer"
        ));
    }
}
