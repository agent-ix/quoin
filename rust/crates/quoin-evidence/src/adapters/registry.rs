// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Which adapters exist, and which one a given invocation selects.
//!
//! Registration is a list rather than a hardcoded match so an external user can
//! add an adapter for their own tool. Nothing here is specific to agent-ix
//! repositories: the formats were chosen to exercise different corners of the
//! contract, not because of who produces them.

use ix_trace_rs::implements;

#[cfg(feature = "differential-report")]
use super::differential_report;

use super::{
    AdapterResult, CoverageResult, FindingResult, agent_eval, audit_script, cargo_clippy,
    cargo_deny, cargo_mutants, cedar_analysis, cobertura, contract_conformance, entries,
    fsl_monitor, gremlins, junit, lcov, licence_policy, mutmut, osv_scanner, sarif, sbom,
    security_testing, stryker,
};
use crate::error::EvidenceError;
use crate::mcdc::MCDC_ADAPTER;
use crate::monitoring::SESSION_ADAPTER;

/// One run-shaped adapter: a name, a `--help` line, the tool strings it claims,
/// and a pure text→entries function.
///
/// A function pointer rather than a trait object because there is one method
/// and no state: the purity the retained TypeScript could only state in a
/// doc comment is here a property of the type.
#[derive(Clone, Copy, Debug)]
pub struct RunAdapter {
    /// Registry key, and the value `--adapter` takes.
    pub name: &'static str,
    /// One line for `--help`; what format this reads.
    pub summary: &'static str,
    /// Tool identifiers this adapter claims, matched case-insensitively against
    /// the suite's declared `tool` as a substring. Empty means "never selected
    /// automatically" — an adapter that only runs when named explicitly.
    pub tools: &'static [&'static str],
    /// Whether each entry is the result of a test function. A monitor clause, a
    /// component or a mutated function is not, and has no test source to read.
    pub reports_tests: bool,
    /// The parser.
    pub parse: fn(&str) -> Result<AdapterResult, EvidenceError>,
}

/// One finding-shaped adapter.
///
/// A separate registry because the two produce different record types and the
/// command must know which it is writing BEFORE it parses — a scan written into
/// `runs/` would lose the clean-versus-unrun distinction that FR-034 exists to
/// make, silently and at the point of intake.
#[derive(Clone, Copy, Debug)]
pub struct FindingAdapter {
    /// Registry key, and the value `--adapter` takes.
    pub name: &'static str,
    /// One line for `--help`.
    pub summary: &'static str,
    /// Tool identifiers this adapter claims.
    pub tools: &'static [&'static str],
    /// The parser.
    pub parse: FindingParser,
}

/// What a finding adapter reads: the results document alone, or the results
/// and a person-authored policy file (`licence-policy`, FR-150).
#[derive(Clone, Copy, Debug)]
pub enum FindingParser {
    /// One input, the tool's own output.
    Results(fn(&str) -> Result<FindingResult, EvidenceError>),
    /// The results and the policy they are evaluated against.
    ResultsAndPolicy(fn(&str, &str) -> Result<FindingResult, EvidenceError>),
    /// A producer-execution result line and the text of the artifact it names
    /// (`osv-scanner`, FR-149).
    ProducerResult(fn(&str, Option<&str>) -> Result<FindingResult, EvidenceError>),
    /// The results and, where the caller gives it, the `Cargo.lock` that the
    /// scan read (`cargo-audit` and `cargo-deny`, FR-034-AC-36).
    ResultsAndLockfile(fn(&str, Option<&str>) -> Result<FindingResult, EvidenceError>),
}

/// The files that some adapters read beside the results.
#[derive(Clone, Copy, Debug, Default)]
pub struct FindingInputs<'a> {
    /// The person-authored policy file.
    pub policy: Option<&'a str>,
    /// The artifact that a producer result names.
    pub artifact: Option<&'a str>,
    /// The `Cargo.lock` that the scan read.
    pub lockfile: Option<&'a str>,
}

impl FindingAdapter {
    /// Whether it reads a static analysis of source files, whose findings a person can
    /// accept and whose record states the files that it read (FR-310).
    #[must_use]
    pub fn reads_source(self) -> bool {
        matches!(self.name, "sarif" | "cargo-clippy")
    }

    /// Run the adapter for a caller that holds no input but a policy.
    ///
    /// # Errors
    ///
    /// As [`FindingAdapter::run_with`].
    pub fn run(&self, results: &str, policy: Option<&str>) -> Result<FindingResult, EvidenceError> {
        self.run_with(
            results,
            FindingInputs {
                policy,
                ..FindingInputs::default()
            },
        )
    }

    /// Run the adapter over its inputs.
    ///
    /// # Errors
    ///
    /// Refuses a policy, artifact or lock file given to an adapter that takes none, and a
    /// missing one for an adapter that needs it, each naming the adapter; and
    /// whatever the parser refuses.
    pub fn run_with(
        &self,
        results: &str,
        inputs: FindingInputs<'_>,
    ) -> Result<FindingResult, EvidenceError> {
        let FindingInputs {
            policy,
            artifact,
            lockfile,
        } = inputs;
        if policy.is_some() && !matches!(self.parse, FindingParser::ResultsAndPolicy(_)) {
            return Err(refuse_policy(self.name));
        }
        if artifact.is_some() && !matches!(self.parse, FindingParser::ProducerResult(_)) {
            return Err(refuse_artifact(self.name));
        }
        if lockfile.is_some() && !matches!(self.parse, FindingParser::ResultsAndLockfile(_)) {
            return Err(refuse_lockfile(self.name));
        }
        let result = match self.parse {
            FindingParser::Results(parse) => parse(results),
            FindingParser::ResultsAndPolicy(parse) => {
                let policy = policy.ok_or_else(|| {
                    EvidenceError::adapter(
                        self.name,
                        "usage: --policy <file> is required (a person-authored licence-policy-v1 file)",
                    )
                })?;
                parse(results, policy)
            }
            FindingParser::ProducerResult(parse) => parse(results, artifact),
            FindingParser::ResultsAndLockfile(parse) => parse(results, lockfile),
        }?;
        Ok(result.on_one_line())
    }
}

/// `--capability-root` given to an adapter that reads no producer artifact.
#[must_use]
pub fn refuse_artifact(adapter: &str) -> EvidenceError {
    EvidenceError::adapter(
        adapter,
        "--capability-root applies only to the osv-scanner adapter; nothing was recorded",
    )
}

/// `--lockfile` given to an adapter that reads none (FR-034-AC-37).
#[must_use]
pub fn refuse_lockfile(adapter: &str) -> EvidenceError {
    EvidenceError::adapter(
        adapter,
        "--lockfile applies only to the cargo-audit and cargo-deny adapters; nothing was recorded",
    )
}

/// `--policy` given to an adapter that takes none (FR-150-AC-13).
#[must_use]
pub fn refuse_policy(adapter: &str) -> EvidenceError {
    EvidenceError::adapter(
        adapter,
        "--policy applies only to the licence-policy adapter; nothing was recorded",
    )
}

/// Every run-shaped adapter quoin ships, in the order `--help` lists them.
pub static ADAPTERS: &[RunAdapter] = &[
    RunAdapter {
        name: "entries",
        summary: r#"Normalized {"entries": [{symbol, outcome, traceIds?}]} — the default."#,
        tools: &[],
        reports_tests: true,
        parse: entries::parse_entries,
    },
    RunAdapter {
        name: "junit",
        summary: "JUnit XML (<testsuite>/<testcase>), as emitted by most runners.",
        tools: &["junit", "pytest", "jest", "vitest", "gotestsum", "surefire"],
        reports_tests: true,
        parse: junit::parse_junit,
    },
    RunAdapter {
        name: "cargo-mutants",
        summary: "cargo-mutants outcomes.json — mutation score per mutated function.",
        tools: &["cargo-mutants", "cargo mutants"],
        reports_tests: false,
        parse: cargo_mutants::parse_cargo_mutants,
    },
    RunAdapter {
        name: "stryker",
        summary: "StrykerJS mutation.json (schema 1 or 2) — mutation score per file.",
        tools: &["stryker"],
        reports_tests: false,
        parse: stryker::parse_stryker,
    },
    RunAdapter {
        name: "mutmut",
        summary: "Text of `mutmut results --all true` — mutation score per function.",
        tools: &["mutmut"],
        reports_tests: false,
        parse: mutmut::parse_mutmut,
    },
    RunAdapter {
        name: gremlins::ADAPTER,
        summary: "Gremlins JSON report (schema 1) — mutation score per Go function.",
        tools: &["gremlins"],
        reports_tests: false,
        parse: gremlins::parse_gremlins,
    },
    RunAdapter {
        name: "sbom",
        summary: "CycloneDX or SPDX JSON — one entry per component, so an empty inventory reads as vacuous.",
        tools: &["cyclonedx", "spdx", "syft", "cdxgen", "cargo-cyclonedx"],
        reports_tests: false,
        parse: sbom::parse_sbom,
    },
    RunAdapter {
        name: "agent-eval",
        summary: "cli-agent-evals report JSON — one entry per scenario, keyed on the scenario id.",
        tools: &["cli-agent-evals", "agent-evals", "agent-pty"],
        reports_tests: false,
        parse: agent_eval::parse_agent_eval,
    },
    RunAdapter {
        name: "contract-conformance",
        summary: concat!(
            "Contract conformance JSONL (",
            "filament.contract.conformance-jsonl/v1",
            ") — one replayed fixture per line."
        ),
        tools: &[
            "filament-contract-conformance",
            "contract-conformance",
            "filament-contract-ir",
        ],
        reports_tests: false,
        parse: contract_conformance::parse_contract_conformance,
    },
    #[cfg(feature = "differential-report")]
    RunAdapter {
        name: "differential-report",
        summary: "filament-analyze differential report (filament.differential-report/v2) — one analysis request judged by two SMT engines.",
        tools: &["differential-report", "filament-analyze"],
        reports_tests: false,
        parse: differential_report::parse_differential_report,
    },
    RunAdapter {
        name: cedar_analysis::CEDAR_ANALYSIS,
        summary: "Cedar policy analysis (authorization-policy-analysis-result/v1) — one entry per question. Selected only by this name, with --tool 'cedar <semver>'.",
        tools: &[],
        reports_tests: false,
        parse: cedar_analysis::parse_cedar_analysis,
    },
    RunAdapter {
        name: "fsl-monitor",
        summary: "FSL monitor summary plus its observation log (filament.monitor-summary/1).",
        tools: &["fsl monitor"],
        reports_tests: false,
        parse: fsl_monitor::parse_summary_without_log,
    },
    RunAdapter {
        name: SESSION_ADAPTER,
        summary: "Result document of a monitoring session (monitoring-session-result/v1), kept beside its run. Selected only by this name.",
        tools: &[],
        reports_tests: false,
        parse: fsl_monitor::parse_session_without_store,
    },
];

/// The MC/DC reader needs the test run and the source files, so the recorder
/// calls it by its name (FR-298).
fn refuse_mcdc_without_run(_: &str) -> Result<FindingResult, EvidenceError> {
    Err(EvidenceError::adapter(
        MCDC_ADAPTER,
        "an MC/DC export is recorded with --test-run",
    ))
}

/// Every finding-shaped adapter quoin ships.
pub static FINDING_ADAPTERS: &[FindingAdapter] = &[
    FindingAdapter {
        name: "sarif",
        summary: "SARIF 2.1.0 — semgrep --sarif, CodeQL, ESLint, ZAP via converter.",
        tools: &["sarif", "semgrep", "codeql"],
        parse: FindingParser::Results(sarif::parse_sarif),
    },
    FindingAdapter {
        name: "cargo-clippy",
        summary: "cargo clippy --message-format=json — lints and the packages that were checked; a failed run is refused.",
        tools: &["cargo-clippy", "cargo clippy", "clippy"],
        parse: FindingParser::Results(cargo_clippy::parse_cargo_clippy),
    },
    FindingAdapter {
        name: MCDC_ADAPTER,
        summary: "llvm-cov export JSON of a program built with clang -fcoverage-mcdc; needs --test-run (FR-298).",
        tools: &[],
        parse: FindingParser::Results(refuse_mcdc_without_run),
    },
    FindingAdapter {
        name: "audit-script",
        summary: "Architecture-conformance audit scripts: '<name>: OK' / '<name>: FAIL — … (AC-ID)'.",
        tools: &[
            "audit-script",
            "make ci",
            "audit-static",
            "import-linter",
            "dependency-cruiser",
        ],
        parse: FindingParser::Results(audit_script::parse_audit_script),
    },
    FindingAdapter {
        name: "cargo-audit",
        summary: "cargo audit --json — RUSTSEC advisories and warning kinds; --lockfile lists what was covered.",
        tools: &["cargo-audit", "cargo audit"],
        parse: FindingParser::ResultsAndLockfile(sarif::cargo_audit_scan),
    },
    FindingAdapter {
        name: "pen-test",
        summary: "Structured penetration-test evidence with scope, independence, dates and vulnerability-linked retests.",
        tools: &["penetration test", "pen-test"],
        parse: FindingParser::Results(security_testing::parse_pen_test),
    },
    FindingAdapter {
        name: "cargo-fuzz",
        summary: "cargo-fuzz campaign envelope with native libFuzzer output and explicit anomaly links.",
        tools: &["cargo-fuzz", "cargo fuzz"],
        parse: FindingParser::Results(security_testing::parse_cargo_fuzz),
    },
    FindingAdapter {
        name: "libfuzzer",
        summary: "libFuzzer campaign envelope with native output and explicit anomaly links.",
        tools: &["libfuzzer"],
        parse: FindingParser::Results(security_testing::parse_libfuzzer),
    },
    FindingAdapter {
        name: "afl++",
        summary: "AFL++ campaign envelope with native fuzzer_stats and explicit anomaly links.",
        tools: &["afl++", "aflplusplus", "afl-fuzz"],
        parse: FindingParser::Results(security_testing::parse_afl_plus_plus),
    },
    FindingAdapter {
        name: "cargo-deny",
        summary: "cargo deny --format json check — advisory, ban, licence and source diagnostics; --lockfile lists what was covered.",
        tools: &["cargo-deny", "cargo deny"],
        parse: FindingParser::ResultsAndLockfile(cargo_deny::cargo_deny_scan),
    },
    FindingAdapter {
        name: "osv-scanner",
        summary: "A completed engineering-assurance producer result of OSV-Scanner and its report (--capability-root) — one finding per vulnerability and package.",
        tools: &["osv-scanner"],
        parse: FindingParser::ProducerResult(osv_scanner::parse_osv_scanner),
    },
    FindingAdapter {
        name: "licence-policy",
        summary: "An SBOM's declared licences against a person-authored licence-policy-v1 file (--policy) — denied, not-allowed, unknown and banned components.",
        tools: &["licence-policy"],
        parse: FindingParser::ResultsAndPolicy(licence_policy::parse_licence_policy),
    },
];

/// One coverage adapter: a report and the tool that wrote it → figures.
#[derive(Clone, Copy, Debug)]
pub struct CoverageAdapter {
    /// Registry key, and the value `--adapter` takes.
    pub name: &'static str,
    /// One line for `--help`.
    pub summary: &'static str,
    /// Tool identifiers this adapter claims, as for [`RunAdapter::tools`].
    pub tools: &'static [&'static str],
    /// The parser, given the report and `--tool`.
    pub parse: fn(&str, &str) -> Result<CoverageResult, EvidenceError>,
}

/// Every coverage adapter quoin ships.
pub static COVERAGE_ADAPTERS: &[CoverageAdapter] = &[
    CoverageAdapter {
        name: "lcov",
        summary: "lcov tracefile — line and branch coverage per file.",
        tools: &["lcov", "llvm-cov"],
        parse: lcov::parse_lcov,
    },
    CoverageAdapter {
        name: "cobertura",
        summary: "Cobertura XML — line and branch coverage per file.",
        tools: &["cobertura", "coverage.py"],
        parse: |report, _| cobertura::parse_cobertura(report),
    },
];

/// The coverage adapter for these options, or `None`.
#[implements("FR-290-AC-2")]
#[must_use]
pub fn select_coverage_adapter(selection: AdapterSelection<'_>) -> Option<CoverageAdapter> {
    if let Some(name) = selection.adapter.filter(|name| !name.is_empty()) {
        return COVERAGE_ADAPTERS
            .iter()
            .find(|adapter| adapter.name == name)
            .copied();
    }
    let tool = selection.tool.unwrap_or("").to_lowercase();
    COVERAGE_ADAPTERS
        .iter()
        .find(|adapter| adapter.tools.iter().any(|claim| tool.contains(claim)))
        .copied()
}

/// Every registered name, run-shaped first and coverage last, in `--help` order.
#[must_use]
pub fn adapter_names() -> Vec<&'static str> {
    ADAPTERS
        .iter()
        .map(|adapter| adapter.name)
        .chain(FINDING_ADAPTERS.iter().map(|adapter| adapter.name))
        .chain(COVERAGE_ADAPTERS.iter().map(|adapter| adapter.name))
        .collect()
}

/// The options a selection is made from: an explicit `--adapter` and the
/// suite's declared `--tool`.
#[derive(Debug, Clone, Copy, Default)]
pub struct AdapterSelection<'a> {
    /// An explicit `--adapter`. Empty is treated as absent, as in the retained
    /// source, where `""` fails the `!== ""` guard.
    pub adapter: Option<&'a str>,
    /// The suite's declared tool.
    pub tool: Option<&'a str>,
}

/// The finding-shaped adapter for these options, or `None` when the selection
/// is run-shaped.
///
/// Checked before [`select_adapter`] so a `--adapter sarif` never falls through
/// to the run path, where its output would be parsed as entries and fail with a
/// message about JSON shape.
#[must_use]
pub fn select_finding_adapter(selection: AdapterSelection<'_>) -> Option<FindingAdapter> {
    if let Some(name) = selection.adapter.filter(|name| !name.is_empty()) {
        return FINDING_ADAPTERS
            .iter()
            .find(|adapter| adapter.name == name)
            .copied();
    }
    let tool = selection.tool.unwrap_or("").to_lowercase();
    if tool.is_empty() {
        return None;
    }
    FINDING_ADAPTERS
        .iter()
        .find(|adapter| {
            adapter.tools.iter().any(|claim| {
                if adapter.name == "afl++" {
                    matches_declared_tool(&tool, claim)
                } else {
                    tool.contains(claim)
                }
            })
        })
        .copied()
}

/// Whether a run recorded under `tool` holds results of test functions.
///
/// Only an exact claim of an adapter for other results says no. Adapter
/// selection matches a claim anywhere in the tool's name; here that would let a
/// test runner called `spdx-tests` pass as an SBOM tool.
#[implements("FR-032-AC-41")]
#[must_use]
pub fn reports_tests(tool: &str) -> bool {
    let mut others = ADAPTERS.iter().filter(|adapter| !adapter.reports_tests);
    // Cedar claims no tool: its adapter is selected by name and requires this one.
    !(matches_declared_tool(tool, "cedar")
        || others.any(|adapter| {
            let mut claims = adapter.tools.iter();
            claims.any(|claim| matches_declared_tool(tool, claim))
        }))
}

/// Whether a declared tool alias exactly matches an identity with a version.
#[must_use]
pub fn matches_declared_tool(requested: &str, alias: &str) -> bool {
    if requested.trim() != requested {
        return false;
    }
    let Some(prefix) = requested.get(..alias.len()) else {
        return false;
    };
    if !prefix.eq_ignore_ascii_case(alias) {
        return false;
    }
    let Some(suffix) = requested.get(alias.len()..) else {
        return false;
    };
    let Some(version) = suffix.strip_prefix(char::is_whitespace).map(str::trim) else {
        return false;
    };
    valid_tool_version(version)
}

fn valid_tool_version(value: &str) -> bool {
    if value.is_empty() || !value.is_ascii() || value.bytes().any(|byte| byte.is_ascii_whitespace())
    {
        return false;
    }
    let (numeric, suffix) = value
        .find('-')
        .or_else(|| value.find('+'))
        .map_or((value, None), |index| {
            (&value[..index], Some(&value[index..]))
        });
    if suffix.is_some_and(|suffix| {
        suffix.len() < 2
            || suffix[1..]
                .bytes()
                .any(|byte| !byte.is_ascii_alphanumeric() && !matches!(byte, b'.' | b'-' | b'+'))
    }) {
        return false;
    }
    let mut segments = numeric.split('.').peekable();
    while let Some(segment) = segments.next() {
        if segment.is_empty() {
            return false;
        }
        if segments.peek().is_some() {
            if !segment.bytes().all(|byte| byte.is_ascii_digit()) {
                return false;
            }
        } else {
            let digits = segment.bytes().take_while(u8::is_ascii_digit).count();
            if digits == 0
                || !segment[digits..]
                    .bytes()
                    .all(|byte| byte.is_ascii_alphabetic())
            {
                return false;
            }
        }
    }
    true
}

/// Choose a run-shaped adapter: an explicit `--adapter` wins, else the suite's
/// declared `tool` selects one, else the normalized default.
///
/// **An unknown explicit name is an error, never a silent fall back to the
/// default.** Falling back would parse the file as normalized entries, fail
/// with a message about JSON shape, and send the reader to look at their `JUnit`
/// file instead of at their typo.
///
/// # Errors
///
/// Returns [`EvidenceError::UnknownAdapter`] when `--adapter` names an adapter
/// no registry holds.
pub fn select_adapter(selection: AdapterSelection<'_>) -> Result<RunAdapter, EvidenceError> {
    if let Some(name) = selection.adapter.filter(|name| !name.is_empty()) {
        return ADAPTERS
            .iter()
            .find(|adapter| adapter.name == name)
            .copied()
            .ok_or_else(|| EvidenceError::UnknownAdapter {
                name: name.to_owned(),
                available: adapter_names().join(", "),
            });
    }
    let tool = selection.tool.unwrap_or("").to_lowercase();
    if !tool.is_empty()
        && let Some(matched) = ADAPTERS
            .iter()
            .find(|adapter| adapter.tools.iter().any(|claim| tool.contains(claim)))
    {
        return Ok(*matched);
    }
    // The escape hatch that keeps the registry from being a gate.
    ADAPTERS
        .first()
        .copied()
        .ok_or_else(|| EvidenceError::adapter("adapter", "no adapters are registered"))
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use super::{
        ADAPTERS, AdapterSelection, FINDING_ADAPTERS, adapter_names, matches_declared_tool,
        select_adapter, select_finding_adapter,
    };
    use ix_trace_rs::trace;
    use std::collections::BTreeSet;

    #[test]
    fn the_registry_lists_every_shipped_adapter_run_shaped_first() {
        assert_eq!(
            adapter_names(),
            [
                "entries",
                "junit",
                "cargo-mutants",
                "stryker",
                "mutmut",
                "gremlins",
                "sbom",
                "agent-eval",
                "contract-conformance",
                #[cfg(feature = "differential-report")]
                "differential-report",
                "cedar-analysis",
                "fsl-monitor",
                "fsl-monitor-session",
                "sarif",
                "cargo-clippy",
                "llvm-cov-mcdc",
                "audit-script",
                "cargo-audit",
                "pen-test",
                "cargo-fuzz",
                "libfuzzer",
                "afl++",
                "cargo-deny",
                "osv-scanner",
                "licence-policy",
                "lcov",
                "cobertura",
            ]
        );
        let distinct: BTreeSet<&str> = adapter_names().into_iter().collect();
        assert_eq!(distinct.len(), adapter_names().len());
        assert!(!ADAPTERS.is_empty() && !FINDING_ADAPTERS.is_empty());
    }

    #[test]
    fn an_explicit_name_wins_over_the_declared_tool() {
        let chosen = select_adapter(AdapterSelection {
            adapter: Some("junit"),
            tool: Some("cargo-mutants"),
        })
        .unwrap();
        assert_eq!(chosen.name, "junit");
    }

    #[test]
    fn an_unknown_explicit_name_is_refused_and_lists_what_exists() {
        let error = select_adapter(AdapterSelection {
            adapter: Some("juint"),
            tool: None,
        })
        .unwrap_err();
        assert_eq!(
            error.to_string(),
            format!(
                "adapter: unknown adapter 'juint'. Available: {}",
                adapter_names().join(", ")
            )
        );
    }

    #[test]
    fn a_declared_tool_matches_case_insensitively_as_a_substring() {
        let chosen = select_adapter(AdapterSelection {
            adapter: None,
            tool: Some("PyTest 8.0"),
        })
        .unwrap();
        assert_eq!(chosen.name, "junit");
    }

    #[test]
    fn an_unmatched_tool_falls_back_to_the_normalized_default() {
        let chosen = select_adapter(AdapterSelection {
            adapter: None,
            tool: Some("a tool nobody claims"),
        })
        .unwrap();
        assert_eq!(chosen.name, "entries");
        assert_eq!(
            select_adapter(AdapterSelection::default()).unwrap().name,
            "entries"
        );
    }

    /// Each format-specific adapter is reachable both by `--adapter` and by
    /// the tool strings its producers spell.
    ///
    /// Selection is the half of an adapter nothing else asserts: a parser that
    /// works and is never selected reads, from the store, exactly like a parser
    /// that does not exist.
    ///
    /// Provenance: quoin#458
    #[trace("FR-036-AC-5", "FR-041-AC-6", "FR-042-AC-5")]
    #[test]
    fn tc_458_240_each_adapter_is_reachable_by_name_and_by_declared_tool() {
        let by_name = [
            ("sbom", "sbom"),
            ("agent-eval", "agent-eval"),
            ("audit-script", "audit-script"),
            ("fsl-monitor", "fsl-monitor"),
        ];
        for (adapter, expected) in by_name {
            let chosen = select(adapter, expected);
            assert_eq!(chosen, expected, "--adapter {adapter}");
        }
        let by_tool = [
            ("syft 1.0.0", "sbom"),
            ("cyclonedx-npm 6.0.1", "sbom"),
            ("cli-agent-evals 0.4.0", "agent-eval"),
            ("make ci", "audit-script"),
            ("import-linter 2.0", "audit-script"),
            ("fsl monitor 1.0.0", "fsl-monitor"),
        ];
        for (tool, expected) in by_tool {
            let chosen = select_by_tool(tool, expected);
            assert_eq!(chosen, expected, "--tool {tool}");
        }
    }

    /// `select_adapter` or `select_finding_adapter`, whichever registry the
    /// named adapter is in — the command makes the same choice by shape.
    fn select(adapter: &'static str, expected: &str) -> &'static str {
        let selection = AdapterSelection {
            adapter: Some(adapter),
            tool: None,
        };
        if FINDING_ADAPTERS.iter().any(|a| a.name == expected) {
            select_finding_adapter(selection).unwrap().name
        } else {
            select_adapter(selection).unwrap().name
        }
    }

    fn select_by_tool(tool: &'static str, expected: &str) -> &'static str {
        let selection = AdapterSelection {
            adapter: None,
            tool: Some(tool),
        };
        if FINDING_ADAPTERS.iter().any(|a| a.name == expected) {
            select_finding_adapter(selection).map_or("(none)", |adapter| adapter.name)
        } else {
            select_adapter(selection).unwrap().name
        }
    }

    #[test]
    fn a_finding_shaped_selection_is_caught_before_the_run_path() {
        assert_eq!(
            select_finding_adapter(AdapterSelection {
                adapter: Some("sarif"),
                tool: None
            })
            .unwrap()
            .name,
            "sarif"
        );
        assert_eq!(
            select_finding_adapter(AdapterSelection {
                adapter: None,
                tool: Some("semgrep")
            })
            .unwrap()
            .name,
            "sarif"
        );
        assert!(
            select_finding_adapter(AdapterSelection {
                adapter: Some("junit"),
                tool: None
            })
            .is_none()
        );
        assert!(select_finding_adapter(AdapterSelection::default()).is_none());
        assert!(
            select_finding_adapter(AdapterSelection {
                adapter: None,
                tool: Some("not-afl-fuzz 4.31.0"),
            })
            .is_none()
        );
    }

    #[trace("FR-278-AC-5")]
    #[test]
    fn tc_fr278_afl_alias_selection_matches_exact_case_insensitive_names() {
        for tool in ["afl-fuzz 4.31c", "AFL-FUZZ 4.31c", "afl++ 4.31c"] {
            assert_eq!(select_by_tool(tool, "afl++"), "afl++", "{tool}");
        }
        assert_eq!(select_by_tool("not-afl-fuzz 4.31c", "afl++"), "(none)");
        assert!(matches_declared_tool("afl-fuzz 4.31.0", "afl-fuzz"));
        assert!(matches_declared_tool("AFL-FUZZ 4.31c", "afl-fuzz"));
        assert!(!matches_declared_tool("afl-fuzz", "afl-fuzz"));
        assert!(!matches_declared_tool(
            "afl-fuzz wrapper 4.31.0",
            "afl-fuzz"
        ));
        assert!(!matches_declared_tool(
            "afl-fuzz 4.31.0 wrapper",
            "afl-fuzz"
        ));
    }
}
