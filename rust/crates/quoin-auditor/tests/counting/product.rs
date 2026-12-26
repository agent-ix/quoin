// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! The product behind the model's steps and answers.
//!
//! It records into an in-memory store and audits as `quoin evidence audit` does:
//! the store's runs, the counting rule, the join of the failures, the auditor.
//! No expected answer is worked out here.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;

use quoin_auditor::{AuditInput, audit};
use quoin_evidence::join::ObligationJoin;
use quoin_evidence::origin::{SourceState, count};
use quoin_evidence::record::{RecordRequest, record_run_with_coverage_matrix};
use quoin_evidence::store::{audit_runs, gc, read_bindings, write_bindings};
use quoin_evidence::types::{Binding, RunRecord, SymbolOrigin};
use quoin_evidence::{EvidenceSource, MemoryEvidence, RunEntry, SuiteId, SymbolId};
use quoin_finding_types::{
    AuditReport, FindingKind, StaleCause, UnbackedReason, UnbackedTest, UnevaluatedCheck,
};
use quoin_quire_types::{
    CoverageMatrixBinder, CoverageMatrixCriterion, CoverageMatrixRequirement, Obligation,
    UnreadableSource,
};
use tempfile::TempDir;

use crate::model::{
    Bytes, Cause, Criterion, Failure, File, Origin, Outcome, ROOT, Reason, Recorded, Report, Run,
    Step, Stored, Unbacked, Verdict,
};

pub(crate) struct Product {
    criteria: Vec<Criterion>,
    source: Vec<File>,
    /// The repository: whether it has a file decides whose result a path is.
    repo: TempDir,
    store: MemoryEvidence,
}

/// The timestamp of an instant, below one hour.
fn stamp(at: u32, millis: bool) -> String {
    let millis = if millis { ".000" } else { "" };
    format!("2026-01-01T00:{:02}:{:02}{millis}Z", at / 60, at % 60)
}

fn instant(stamped: &str) -> u32 {
    (0..3600)
        .find(|&at| {
            [stamp(at, false), stamp(at, true)]
                .iter()
                .any(|it| it == stamped)
        })
        .expect("a timestamp that this test wrote")
}

fn outcome(outcome: Outcome) -> quoin_evidence::Outcome {
    match outcome {
        Outcome::Pass => quoin_evidence::Outcome::Pass,
        Outcome::Fail => quoin_evidence::Outcome::Fail,
        Outcome::Error => quoin_evidence::Outcome::Error,
        Outcome::Skip => quoin_evidence::Outcome::Skip,
    }
}

/// A run as the product is given it.
pub(crate) fn request(run: &Run) -> RecordRequest {
    let entries = run.entries.iter().map(|entry| {
        let traces: Vec<_> = entry.traces.iter().cloned().collect();
        RunEntry {
            path: entry.path.clone(),
            trace_ids: (!traces.is_empty()).then_some(traces),
            ..RunEntry::new(entry.test.as_str(), outcome(entry.outcome))
        }
    });
    RecordRequest {
        suite: SuiteId::new(&run.suite),
        tool: "runner 1.0.0".to_owned(),
        evidence_kind: None,
        lineage: None,
        timestamp: stamp(run.at, run.millis),
        entries: entries.collect(),
        source: None,
        measured_suite: None,
    }
}

impl Product {
    pub(crate) fn new(criteria: Vec<Criterion>) -> Self {
        Self {
            criteria,
            source: Vec::new(),
            repo: TempDir::new().expect("a folder for the repository"),
            store: MemoryEvidence::new(),
        }
    }

    pub(crate) fn step(&mut self, step: &Step) -> Option<Recorded> {
        match step {
            Step::Source(files) => self.write_source(files),
            Step::Record(run) => return Some(self.record(run)),
            Step::Forget => {
                let mut bindings = self.bindings();
                for binding in &mut bindings {
                    binding.origins.clear();
                    binding.files.clear();
                }
                write_bindings(&mut self.store, &bindings).expect("the store is written");
            }
            Step::DropRuns(suite) => {
                let folder = format!("runs/{suite}");
                for file in self.store.list_files(&folder).expect("the runs") {
                    let path = format!("{folder}/{file}");
                    self.store.remove(&path).expect("the run is removed");
                }
                // What `gc` kept of the deleted runs of the suite goes with them.
                let kept = format!("test-files/{suite}.json");
                self.store.remove(&kept).expect("the files are removed");
            }
            Step::Gc => {
                let mut unread = Vec::new();
                gc(&mut self.store, false, &mut unread).expect("the store is collected");
                let collected = self.store.clone();
                gc(&mut self.store, false, &mut unread).expect("the store is collected");
                assert_eq!(self.store, collected, "a second gc deletes nothing");
                assert!(unread.is_empty(), "{unread:?}");
            }
        }
        None
    }

    fn write_source(&mut self, files: &[File]) {
        for file in &self.source {
            fs::remove_file(self.repo.path().join(&file.path)).expect("the file is removed");
        }
        for file in files {
            let path = self.repo.path().join(&file.path);
            let folder = path.parent().expect("a file is in a folder");
            fs::create_dir_all(folder).expect("the folder is made");
            fs::write(&path, "").expect("the file is written");
        }
        self.source = files.to_vec();
    }

    fn record(&mut self, run: &Run) -> Recorded {
        let mut request = request(run);
        for path in request.entries.iter_mut().filter_map(|it| it.path.as_mut()) {
            if let Some(inside) = path.strip_prefix(ROOT).filter(|it| it.starts_with('/')) {
                *path = format!("{}{inside}", self.repo.path().display());
            }
        }
        let (obligations, matrix, state) = (self.obligations(), self.matrix(), self.state());
        let before = self.store.clone();
        let recorded = record_run_with_coverage_matrix(
            &mut self.store,
            &request,
            &obligations,
            &matrix,
            &state,
        );
        if let Ok(recorded) = recorded {
            let unmatched = recorded.unmatched.into_iter().collect();
            return Recorded::Accepted { unmatched };
        }
        assert_eq!(self.store, before, "a refusal changes nothing");
        Recorded::Refused
    }

    fn obligations(&self) -> Vec<Obligation> {
        let obligation = |criterion: &Criterion| Obligation {
            id: criterion.id.clone(),
            identity: None,
            document: None,
            statement: "The system works.".to_owned(),
            target_ids: Some(criterion.test_cases.iter().cloned().collect()),
            method: None,
            criticality: None,
            parameters: None,
        };
        self.criteria.iter().map(obligation).collect()
    }

    /// Every test that Quire finds, with its tags.
    fn found(&self) -> impl Iterator<Item = (CoverageMatrixBinder, &BTreeSet<String>)> {
        let read = self.source.iter().filter(|file| file.bytes == Bytes::Read);
        read.flat_map(|file| {
            file.tests.iter().map(|(test, tags)| {
                let binder = CoverageMatrixBinder {
                    path: file.path.clone(),
                    line: 1,
                    column: 1,
                    qualified_name: test.clone(),
                    kind: "function".to_owned(),
                    ignored: false,
                    gated: false,
                };
                (binder, tags)
            })
        })
    }

    fn matrix(&self) -> Vec<CoverageMatrixRequirement> {
        let criterion = |criterion: &Criterion| {
            let carriers = |carries: &dyn Fn(&str) -> bool| -> Vec<CoverageMatrixBinder> {
                self.found()
                    .filter(|(_, tags)| tags.iter().any(|id| carries(id)))
                    .map(|(binder, _)| binder)
                    .collect()
            };
            let binders = carriers(&|id| id == criterion.id);
            let status = if binders.is_empty() {
                "untagged"
            } else {
                "tagged"
            };
            CoverageMatrixCriterion {
                id: criterion.id.clone(),
                method: None,
                status: status.to_owned(),
                binders,
                test_case_binders: Some(carriers(&|id| criterion.test_cases.contains(id))),
                identity: None,
                unbacked_claims: Vec::new(),
            }
        };
        vec![CoverageMatrixRequirement {
            document: "spec/FR-001.md".to_owned(),
            carried: None,
            criteria: self.criteria.iter().map(criterion).collect(),
        }]
    }

    fn state(&self) -> SourceState {
        let tests: Vec<_> = self.found().map(|(binder, _)| binder).collect();
        let unread = self.source.iter().filter(|file| file.bytes != Bytes::Read);
        let found: BTreeSet<&str> = tests.iter().map(|it| it.qualified_name.as_str()).collect();
        let unread: Vec<_> = unread
            .map(|file| {
                let held: BTreeSet<_> = file
                    .tests
                    .values()
                    .flatten()
                    .chain(&file.mentions)
                    .collect();
                let criteria = self.criteria.iter().filter(|criterion| {
                    held.contains(&criterion.id)
                        || criterion.test_cases.iter().any(|id| held.contains(id))
                });
                let criteria = criteria.map(|criterion| criterion.id.clone()).collect();
                UnreadableSource {
                    path: file.path.clone(),
                    criteria: (file.bytes == Bytes::Unread).then_some(criteria),
                    names: match file.bytes {
                        Bytes::Unread => {
                            let names = file.tests.keys();
                            let names = names.filter(|name| found.contains(name.as_str()));
                            names.cloned().collect()
                        }
                        Bytes::Read | Bytes::Opaque => BTreeSet::new(),
                    },
                }
            })
            .collect();
        let mut state = SourceState::scanned(&self.matrix(), &tests, &unread);
        state.set_root(self.repo.path());
        for criterion in &self.criteria {
            for case in &criterion.test_cases {
                state.add_case(&criterion.id, case);
            }
        }
        state
    }

    fn bindings(&self) -> Vec<Binding> {
        read_bindings(&self.store)
            .expect("the graph is read")
            .bindings
    }

    /// The stored tests by criterion and suite.
    pub(crate) fn stored(&self) -> BTreeMap<(String, String), BTreeMap<String, Stored>> {
        let mut all = BTreeMap::new();
        for binding in self.bindings() {
            let tests = binding.symbols.iter().map(|test| {
                let stored = Stored {
                    origin: binding.origins.get(test).copied().map(origin),
                    files: binding.files.get(test).cloned().unwrap_or_default(),
                };
                (test.as_str().to_owned(), stored)
            });
            let key = (
                binding.obligation.as_str().to_owned(),
                binding.suite.as_str().to_owned(),
            );
            let before = all.insert(key, tests.collect());
            assert!(before.is_none(), "one binding for a criterion and a suite");
        }
        all
    }

    pub(crate) fn report(&self) -> Result<Report, String> {
        let mut unread = Vec::new();
        let runs = audit_runs(&self.store, &mut unread).expect("the runs are read");
        assert!(unread.is_empty(), "{unread:?}");
        let bindings = self.bindings();
        let suites = bindings.iter().map(|it| it.suite.as_str().to_owned());
        let suites: BTreeSet<String> = suites.collect();
        let source = self.state();
        let open = open_tests(&bindings, &runs.newest, &source);
        let mut counted = count(bindings, &runs.newest, &source);
        counted.unbacked.extend(open);
        counted.unbacked.sort();

        let (obligations, matrix) = (self.obligations(), self.matrix());
        let mut history = runs.failure_history;
        let join = ObligationJoin::new(&obligations, &matrix, &source);
        for entry in history.iter_mut().flat_map(|run| &mut run.entries) {
            entry.path = source.path_of(entry);
            if entry.outcome != quoin_evidence::Outcome::Pass {
                let named = join.obligations_of(entry);
                entry.trace_ids = Some(named.into_iter().map(str::to_owned).collect());
            }
        }
        let triple = |binding: &Binding, test: &SymbolId| {
            (
                binding.obligation.as_str().to_owned(),
                binding.suite.as_str().to_owned(),
                test.as_str().to_owned(),
            )
        };
        let tests = counted
            .bindings
            .iter()
            .flat_map(|binding| binding.symbols.iter().map(|test| triple(binding, test)))
            .collect();
        let report = audit(&AuditInput {
            obligations,
            bindings: counted.bindings.clone(),
            unbacked_tests: counted.unbacked.clone(),
            runs: runs.newest,
            run_history: Some(history),
            injections: Some(Vec::new()),
            mock_inspection_suites: Some(suites.into_iter().collect()),
            ..AuditInput::default()
        })
        .expect("the audit runs");

        let verdicts = self.criteria.iter().map(|criterion| {
            let verdict = verdict(&report, &criterion.id)?;
            Ok((criterion.id.clone(), verdict))
        });
        let unbacked = report.unbacked_tests.iter().map(|test| Unbacked {
            criterion: test.obligation.clone(),
            suite: test.suite.clone(),
            test: test.symbol.clone(),
            reason: reason(test.reason),
            failed: test.failed,
        });
        let failures = report.recorded_failures.iter().map(|failure| Failure {
            criterion: failure.obligation.clone(),
            suite: failure.suite.clone(),
            test: failure.symbol.clone(),
            outcome: match failure.outcome.as_str() {
                "fail" => Outcome::Fail,
                "error" => Outcome::Error,
                other => panic!("{other} is no failure"),
            },
            at: instant(&failure.timestamp),
        });
        Ok(Report {
            unbacked: unbacked.collect(),
            failures: failures.collect(),
            counted: tests,
            verdicts: verdicts.collect::<Result<_, String>>()?,
        })
    }
}

/// The passes that no binding holds because they can be of several tests, as
/// `quoin evidence audit` lists them (FR-030-AC-57).
fn open_tests(
    bindings: &[Binding],
    runs: &[RunRecord],
    source: &SourceState,
) -> BTreeSet<UnbackedTest> {
    let mut open = BTreeSet::new();
    for run in runs {
        let passes = run.entries.iter();
        for entry in passes.filter(|entry| entry.outcome == quoin_evidence::Outcome::Pass) {
            for criterion in source.open_criteria(entry) {
                let is_bound = bindings.iter().any(|binding| {
                    binding.obligation.as_str() == criterion
                        && binding.suite == run.suite
                        && binding.symbols.contains(&entry.symbol)
                });
                if !is_bound {
                    open.insert(UnbackedTest {
                        obligation: criterion.to_owned(),
                        suite: run.suite.as_str().to_owned(),
                        symbol: entry.symbol.as_str().to_owned(),
                        reason: UnbackedReason::SeveralTests,
                        failed: false,
                        skipped: false,
                        unread: String::new(),
                        candidates: source.candidates(entry.symbol.as_str()),
                    });
                }
            }
        }
    }
    open
}

/// The one thing that the audit says about a criterion.
fn verdict(report: &AuditReport, id: &str) -> Result<Verdict, String> {
    let findings = report.findings.iter().filter(|it| it.obligation == id);
    let findings: Vec<_> = findings.map(|it| (it.kind.as_str(), it.cause)).collect();
    let unevaluated = report.unevaluated.iter().filter(|it| it.obligation == id);
    let unevaluated: Vec<_> = unevaluated.map(|it| it.check.as_str()).collect();
    let is_healthy = report.healthy.iter().any(|it| it == id);
    match (is_healthy, findings.as_slice(), unevaluated.as_slice()) {
        (true, [], []) => Ok(Verdict::Healthy),
        (false, [], [UnevaluatedCheck::TEST_ORIGIN]) => Ok(Verdict::NotEvaluated),
        (false, [(FindingKind::UNDISCHARGED, None)], []) => Ok(Verdict::Undischarged),
        (false, [(FindingKind::VACUOUS_EVIDENCE, None)], []) => Ok(Verdict::Vacuous),
        (false, [(FindingKind::STALE_EVIDENCE, Some(cause))], []) => match cause {
            StaleCause::MissingRun => Ok(Verdict::Stale(Cause::MissingRun)),
            StaleCause::FailedRun => Ok(Verdict::Stale(Cause::FailedRun)),
            StaleCause::Invalid => Err(format!("{id}: an invalid cause")),
        },
        other => Err(format!(
            "{id}: healthy, findings and unevaluated are {other:?}"
        )),
    }
}

fn origin(origin: SymbolOrigin) -> Origin {
    match origin {
        SymbolOrigin::Tagged => Origin::Tagged,
        SymbolOrigin::Untagged => Origin::Untagged,
        SymbolOrigin::AbsentCriterionTagged => Origin::AbsentCriterionTagged,
        SymbolOrigin::Absent => Origin::Absent,
        SymbolOrigin::Lost => Origin::Lost,
        SymbolOrigin::LostTagged => Origin::LostTagged,
    }
}

fn reason(reason: UnbackedReason) -> Reason {
    match reason {
        UnbackedReason::TagRemoved => Reason::TagRemoved,
        UnbackedReason::TestRemoved => Reason::TestRemoved,
        UnbackedReason::SourceUnreadable => Reason::SourceUnreadable,
        UnbackedReason::CriterionUntagged => Reason::CriterionUntagged,
        UnbackedReason::AbsentWhenRecorded => Reason::AbsentWhenRecorded,
        UnbackedReason::OriginNotRecorded => Reason::OriginNotRecorded,
        UnbackedReason::SeveralTests => Reason::SeveralTests,
        UnbackedReason::TestSkipped | UnbackedReason::SkipNotRecorded => {
            panic!("the histories mark no test as skipped")
        }
        UnbackedReason::ExternalSourceUnevaluated | UnbackedReason::ExternalRunSuperseded => {
            panic!("the generated histories contain only local suites")
        }
    }
}
