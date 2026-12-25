//! `aristo metrics` — the machine-readable project-metrics surface
//! (Phase 18 #9). Emits the index-derived [`Metrics`] as JSON (`--json`) or a
//! short human summary.
//!
//! The nudge/progress engine computes the same [`Metrics`] value internally;
//! this command exposes it for tooling and the `aristo-status` skill (#12).
//! It is read-only against the index (it walks source only for the coverage
//! denominator the tier formula needs), so it never mutates the workspace.

use aristo_core::badge::{compute_tier, count_fns_for_index, TierComputation};
use aristo_core::config::ConfigFile;
use aristo_core::index::IndexFile;
use aristo_core::metrics::Metrics;
use aristo_core::walk::FnCountByModule;

use crate::commands::index::{walk_options_from_workspace, workspace_or_error};
use crate::commands::show::load_index;
use crate::{CliError, CliResult, Workspace};

#[aristo::intent(
    "Every score surface counts functions with the same workspace exclusions \
     as the annotation walk. A file excluded from indexing must never lower \
     the tier or the session baseline.",
    verify = "test",
    id = "coverage_uses_index_walk_options"
)]
fn coverage_counts(ws: &Workspace, index: &IndexFile) -> CliResult<FnCountByModule> {
    let opts = walk_options_from_workspace(ws)?;
    count_fns_for_index(index, &ws.root, &opts).map_err(|e| CliError::Other {
        message: format!("failed to walk source for coverage: {e}"),
        exit_code: 1,
    })
}

#[aristo::intent(
    "Status and the badge use the same tier calculation, including the \
     project default for intents that request verification without naming \
     a method.",
    verify = "test",
    id = "status_tier_call_matches_badge_command_call"
)]
pub(super) fn compute_project_tier(
    ws: &Workspace,
    index: &IndexFile,
) -> CliResult<TierComputation> {
    let counts = coverage_counts(ws, index)?;
    Ok(compute_tier(
        index,
        &counts,
        ws.load_config().verify.default_method,
    ))
}

pub(super) fn project_metrics(
    ws: &Workspace,
    index: &IndexFile,
    config: &ConfigFile,
) -> CliResult<Metrics> {
    let counts = coverage_counts(ws, index)?;
    Ok(Metrics::from_index(
        index,
        &counts,
        config.verify.default_method,
    ))
}

pub(crate) fn run(json: bool) -> CliResult<()> {
    let ws = workspace_or_error()?;
    let index = load_index(&ws)?;

    let metrics = project_metrics(&ws, &index, &ws.load_config())?;

    if json {
        let out = serde_json::to_string_pretty(&metrics).map_err(|e| CliError::Other {
            message: format!("serializing metrics: {e}"),
            exit_code: 1,
        })?;
        println!("{out}");
    } else {
        print_human(&metrics);
    }
    Ok(())
}

fn print_human(m: &Metrics) {
    let pct = (m.verification_rate * 100.0).round() as u32;
    println!("Aristo metrics");
    println!("  intents:     {}", m.intents);
    println!("  assumes:     {}", m.assumes);
    println!("  verifiable:  {}", m.verifiable);
    println!(
        "  verified:    {} / {} ({pct}%)",
        m.verified_clean, m.verifiable
    );
    println!("  unverified:  {}", m.unverified);
    println!(
        "  tier:        {} (score {:.2})",
        m.tier.label(),
        m.visible_score
    );
}
