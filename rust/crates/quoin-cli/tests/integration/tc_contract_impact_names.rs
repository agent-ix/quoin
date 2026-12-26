// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What each form of a link and of a trace mark names in `quoin import impact`
//! (FR-272), as tables of form by state.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "a failed fixture or behavioral assertion is a test failure"
)]

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use ix_trace_rs::trace;
use serde_json::{Value, json};
use tempfile::{TempDir, tempdir};

use crate::tc_contract_impact::{commit, record, report, repository, run_with_home, write};

const SIDES: [&str; 2] = ["base", "head"];

/// The default modules, which declare constraints, measures and test cases.
fn default_modules() -> (TempDir, PathBuf) {
    let scratch = tempdir().expect("scratch folder");
    let ix_home = crate::tc_catalog_command::install_defaults(&scratch.path().join("home"));
    (scratch, ix_home)
}

fn impact(ix_home: &Path, repo: &Path, namespace: &str, base: &str, head: &str) -> Value {
    let args = ["--namespace", namespace, "--base", base, "--head", head];
    let output = run_with_home(ix_home, repo, "impact", &args);
    let code = output.status.code().expect("an exit code");
    assert!(code == 0 || code == 1, "{output:?}");
    report(&output, code)
}

/// A requirement with a criterion, and a constraint or a measure.
fn requirement(id: &str, criterion: &str, constraint: &str, verification: &str) -> String {
    let kind = if id.starts_with("NFR") { "NFR" } else { "FR" };
    let measures = if kind == "NFR" {
        "\n## Measurement and Evaluation\n\n\
         | Metric | Target | Threshold | Method |\n| --- | --- | --- | --- |\n\
         | Closing time | 10 ms | 20 ms | Test |\n"
    } else {
        ""
    };
    format!(
        "---\nid: {id}\ntitle: Row\ntype: {kind}\n---\n\n# {id}: Row\n\n\
         ## Acceptance Criteria\n\n\
         | ID | Criteria | Verification |\n| --- | --- | --- |\n\
         | {criterion} | The row holds. | {verification} |\n\n\
         ## Constraints\n\n\
         | ID | Constraint | Type | Validation |\n| --- | --- | --- | --- |\n\
         | {constraint} | The row stays small. | Technical | Inspection |\n{measures}"
    )
}

/// The form of a link in this repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    Id,
    Address,
    ClassPath,
    File,
    AddressFragment,
    ClassPathFragment,
    FileFragment,
    Criterion,
    CriterionAddress,
    CriterionFragment,
    Constraint,
    ConstraintAddress,
    Measure,
    MeasureAddress,
    /// From a requirement to a written endpoint, with a fragment.
    EndpointFragment,
    /// From a requirement to an endpoint of an `OpenAPI` file.
    Contract,
}

impl Form {
    const ALL: [Self; 16] = [
        Self::Id,
        Self::Address,
        Self::ClassPath,
        Self::File,
        Self::AddressFragment,
        Self::ClassPathFragment,
        Self::FileFragment,
        Self::Criterion,
        Self::CriterionAddress,
        Self::CriterionFragment,
        Self::Constraint,
        Self::ConstraintAddress,
        Self::Measure,
        Self::MeasureAddress,
        Self::EndpointFragment,
        Self::Contract,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// The change touches neither end.
    Unchanged,
    TargetChanged,
    Misspelled,
    RemovedAtHead,
    OtherRepository,
    /// The change edits the record that holds the link.
    OtherRepositoryReached,
    TwoRecords,
}

impl State {
    const ALL: [Self; 7] = [
        Self::Unchanged,
        Self::TargetChanged,
        Self::Misspelled,
        Self::RemovedAtHead,
        Self::OtherRepository,
        Self::OtherRepositoryReached,
        Self::TwoRecords,
    ];
}

#[derive(Debug, Clone, Copy)]
struct Row {
    form: Form,
    state: State,
    number: usize,
}

impl Row {
    fn all() -> Vec<Self> {
        let mut rows = Vec::new();
        for form in Form::ALL {
            for state in State::ALL {
                let is_bare = matches!(
                    form,
                    Form::Id | Form::Criterion | Form::Constraint | Form::Measure
                );
                // A bare id names no repository, and a file has one record of each name.
                if is_bare
                    && matches!(
                        state,
                        State::OtherRepository | State::OtherRepositoryReached
                    )
                    || form == Form::Contract && state == State::TwoRecords
                {
                    continue;
                }
                let number = rows.len() + 1;
                rows.push(Self {
                    form,
                    state,
                    number,
                });
            }
        }
        rows
    }

    fn requirement(self) -> String {
        let kind = match self.form {
            Form::Measure | Form::MeasureAddress => "NFR",
            _ => "FR",
        };
        format!("{kind}-{:03}", self.number)
    }

    fn endpoint(self) -> String {
        format!("row-{}-endpoint", self.number)
    }

    fn is_held_by_requirement(self) -> bool {
        matches!(self.form, Form::EndpointFragment | Form::Contract)
    }

    fn target(self) -> String {
        let number = self.number;
        let is_misspelled = self.state == State::Misspelled;
        let named = if is_misspelled { number + 500 } else { number };
        let item = if is_misspelled { 9 } else { 1 };
        let id = self.requirement();
        let other = matches!(
            self.state,
            State::OtherRepository | State::OtherRepositoryReached
        );
        let space = if other {
            "ix://example/other"
        } else {
            "ix://example/shop"
        };
        match self.form {
            Form::Id => format!("FR-{named:03}"),
            Form::Address => format!("{space}/FR-{named:03}"),
            Form::ClassPath => format!("{space}/spec/functional/FR-{named:03}"),
            Form::File => format!("{space}/spec/functional/FR-{named:03}.md"),
            Form::AddressFragment => format!("{space}/FR-{named:03}#behavior"),
            Form::ClassPathFragment => format!("{space}/spec/functional/FR-{named:03}#behavior"),
            Form::FileFragment => format!("{space}/spec/functional/FR-{named:03}.md#behavior"),
            Form::Criterion => format!("{id}-AC-{item}"),
            Form::CriterionAddress => format!("{space}/{id}-AC-{item}"),
            Form::CriterionFragment => format!("{space}/spec/functional/{id}-AC-{item}#row"),
            Form::Constraint => format!("{id}-CON-{item}"),
            Form::ConstraintAddress => format!("{space}/{id}-CON-{item}"),
            Form::Measure => format!("{id}-M-{item}"),
            Form::MeasureAddress => format!("{space}/{id}-M-{item}"),
            Form::EndpointFragment => format!("{space}/row-{named}-endpoint#get"),
            Form::Contract => format!("{space}/openapi.yaml#/paths/~1row{named}/get"),
        }
    }

    /// The path of the record that holds the link.
    fn holder(self) -> String {
        if self.is_held_by_requirement() {
            format!("spec/functional/{}.md", self.requirement())
        } else {
            format!("spec/api/{}.md", self.endpoint())
        }
    }

    fn write(self, repo: &Path, at_head: bool) {
        let id = self.requirement();
        let is_changed = at_head && self.state == State::TargetChanged;
        let is_removed = at_head && self.state == State::RemovedAtHead;
        let holder_text = if at_head && self.state == State::OtherRepositoryReached {
            "New text."
        } else {
            "Text."
        };
        let link = format!(
            "relationships:\n  - {{target: '{}', type: depends_on}}\n",
            self.target()
        );
        let endpoint = self.endpoint();
        let (requirement_file, endpoint_file) = (
            format!("spec/functional/{id}.md"),
            format!("spec/api/{endpoint}.md"),
        );
        if self.is_held_by_requirement() {
            let text = format!("---\nid: {id}\ntype: FR\n{link}---\n# {id}\n\n{holder_text}\n");
            write(repo, &requirement_file, &text);
            if self.form == Form::Contract {
                return;
            }
            let title = if is_changed { "# New\n" } else { "# Row\n" };
            let target = record("api_endpoint", &endpoint, title);
            if is_removed {
                std::fs::remove_file(repo.join(&endpoint_file)).expect("remove the endpoint");
            } else {
                write(repo, &endpoint_file, &target);
            }
            if self.state == State::TwoRecords {
                write(repo, &format!("spec/api/{endpoint}-copy.md"), &target);
            }
            return;
        }
        let text =
            format!("---\nid: {endpoint}\ntype: api_endpoint\n{link}---\n# Row\n\n{holder_text}\n");
        write(repo, &endpoint_file, &text);
        let mut target = requirement(&id, &format!("{id}-AC-1"), &format!("{id}-CON-1"), "Test");
        if is_changed {
            target.push_str("\nNew text.\n");
        }
        if is_removed {
            match self.form {
                Form::Criterion | Form::CriterionAddress | Form::CriterionFragment => {
                    target = target.replace("-AC-1", "-AC-2");
                }
                Form::Constraint | Form::ConstraintAddress => {
                    target = target.replace("-CON-1", "-CON-2");
                }
                Form::Measure | Form::MeasureAddress => {
                    target = target.replace("| Closing time | 10 ms | 20 ms | Test |\n", "");
                }
                _ => {
                    std::fs::remove_file(repo.join(&requirement_file)).expect("remove the record");
                    return;
                }
            }
        }
        write(repo, &requirement_file, &target);
        if self.state == State::TwoRecords {
            write(repo, &format!("spec/functional/{id}-copy.md"), &target);
        }
    }

    /// Whether the report leads from the target to the record that holds the link.
    fn leads(self, data: &Value, side: &str) -> bool {
        let holder = if self.is_held_by_requirement() {
            self.requirement()
        } else {
            self.endpoint()
        };
        data["written"]
            .as_array()
            .expect("written")
            .iter()
            .any(|hit| {
                hit["id"] == format!("ix://example/shop/{holder}")
                    && hit["site"]["side"] == side
                    && hit["reason"]
                        .as_str()
                        .is_some_and(|reason| reason.starts_with("linked "))
            })
    }

    fn is_gap(self, data: &Value, side: &str) -> bool {
        let detail = format!("depends_on {}", self.target());
        data["gaps"].as_array().expect("gaps").iter().any(|gap| {
            gap["code"] == "written_link_unresolved"
                && gap["side"] == side
                && gap["path"] == self.holder()
                && gap["detail"].as_str().is_some_and(|found| {
                    if self.state == State::TwoRecords {
                        found.starts_with(&detail) && found.contains("-copy.md")
                    } else {
                        found == detail
                    }
                })
        })
    }

    /// Whether the link leads somewhere and whether it is a gap, on one side.
    fn expected(self, side: &str) -> (bool, bool) {
        match self.state {
            State::Unchanged | State::OtherRepository => (false, false),
            State::TargetChanged => (true, false),
            State::Misspelled | State::OtherRepositoryReached | State::TwoRecords => (false, true),
            State::RemovedAtHead => (side == "base", side == "head"),
        }
    }
}

/// An `OpenAPI` file with an endpoint for each row that names one.
fn contracts(rows: &[Row], at_head: bool) -> String {
    let mut text = "openapi: 3.1.0\ninfo:\n  title: Row API\n  version: '1'\npaths:\n".to_owned();
    for row in rows.iter().filter(|row| row.form == Form::Contract) {
        let summary = match row.state {
            State::RemovedAtHead if at_head => continue,
            State::TargetChanged if at_head => "New",
            _ => "Row",
        };
        write!(
            text,
            "  /row{}:\n    get:\n      summary: {summary}\n      responses:\n        \
             '200':\n          description: Row\n",
            row.number
        )
        .expect("write to a string");
    }
    text
}

#[trace("FR-272-AC-12", "FR-272-AC-15")]
#[test]
fn every_form_of_a_link_leads_to_its_record_or_is_a_gap() {
    let (_scratch, ix_home) = default_modules();
    let repo = repository();
    let path = repo.path();
    let rows = Row::all();
    let revision = |at_head: bool| {
        for row in &rows {
            row.write(path, at_head);
        }
        write(path, "openapi.yaml", &contracts(&rows, at_head));
        commit(path)
    };
    let (base, head) = (revision(false), revision(true));

    let data = impact(&ix_home, path, "example/shop", &base, &head);
    let mut wrong = Vec::new();
    for row in &rows {
        for side in SIDES {
            let found = (row.leads(&data, side), row.is_gap(&data, side));
            if found != row.expected(side) {
                wrong.push(format!("{side} {row:?} {}: {found:?}", row.target()));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}\n{data}");

    // GitHub passes the owner and repository in the letter case of the page.
    let capitals = impact(&ix_home, path, "Example/SHOP", &base, &head);
    let capitals = capitals
        .to_string()
        .replace("ix://Example/SHOP/", "ix://example/shop/");
    let sorted = |data: &Value, member: &str| -> BTreeSet<String> {
        let items = data[member].as_array().expect("a list");
        items.iter().map(Value::to_string).collect()
    };
    let capitals: Value = serde_json::from_str(&capitals).expect("a report");
    for member in ["contracts", "written", "gaps"] {
        assert_eq!(sorted(&capitals, member), sorted(&data, member), "{member}");
    }
}

/// How an id of a trace mark belongs to a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Owner {
    Constraint,
    Measure,
    /// A criterion of an interface, which is a contract and no requirement.
    InterfaceCriterion,
    /// A test case with a record that says what it verifies.
    CaseRecord,
    /// A test case with a row in a Test Matrix.
    CaseRow,
    /// A test case that only the verification cell of a criterion names.
    CaseCell,
}

impl Owner {
    const ALL: [Self; 6] = [
        Self::Constraint,
        Self::Measure,
        Self::InterfaceCriterion,
        Self::CaseRecord,
        Self::CaseRow,
        Self::CaseCell,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MarkState {
    Present,
    /// Written as an address of this repository, in other letter case.
    OwnAddress,
    Misspelled,
    RemovedAtHead,
    OtherRepository,
    TwoRecords,
    /// The test case verifies an id that no record holds.
    TargetMissing,
    /// The record of the test case says nothing about what it verifies.
    TargetNone,
}

impl MarkState {
    const ALL: [Self; 8] = [
        Self::Present,
        Self::OwnAddress,
        Self::Misspelled,
        Self::RemovedAtHead,
        Self::OtherRepository,
        Self::TwoRecords,
        Self::TargetMissing,
        Self::TargetNone,
    ];
}

#[derive(Debug, Clone, Copy)]
struct Marked {
    owner: Owner,
    state: MarkState,
    number: usize,
}

impl Marked {
    fn all() -> Vec<Self> {
        let mut rows = Vec::new();
        for owner in Owner::ALL {
            for state in MarkState::ALL {
                // Only a record or a row has a target, and the cell is its own.
                if matches!(state, MarkState::TargetMissing | MarkState::TargetNone)
                    && !matches!(owner, Owner::CaseRecord | Owner::CaseRow)
                {
                    continue;
                }
                let number = rows.len() + 1;
                rows.push(Self {
                    owner,
                    state,
                    number,
                });
            }
        }
        rows
    }

    /// The record to which the mark leads.
    fn record(self) -> String {
        let number = self.number;
        match self.owner {
            Owner::Measure => format!("NFR-{number:03}"),
            Owner::InterfaceCriterion => format!("interface_{number:03}"),
            _ => format!("FR-{number:03}"),
        }
    }

    fn id(self) -> String {
        let record = self.record();
        match self.owner {
            Owner::Constraint => format!("{record}-CON-1"),
            Owner::Measure => format!("{record}-M-1"),
            Owner::InterfaceCriterion => format!("{record}-AC-1"),
            _ => format!("TC-{:03}", self.number),
        }
    }

    /// The id as the mark writes it.
    fn mark(self) -> String {
        let id = self.id();
        match self.state {
            MarkState::OwnAddress => format!("ix://Example/Shop/{id}"),
            MarkState::OtherRepository => format!("ix://example/other/{id}"),
            MarkState::Misspelled => format!("{id}9"),
            _ => id,
        }
    }

    fn write(self, repo: &Path, at_head: bool) {
        let (number, id, name) = (self.number, self.id(), self.record());
        let is_removed = at_head && self.state == MarkState::RemovedAtHead;
        write(
            repo,
            &format!("tests/row{number}.rs"),
            &format!(
                "#[trace(\"{}\")]\n#[test]\nfn row{number}() {{\n    assert!({at_head});\n}}\n",
                self.mark()
            ),
        );
        let cell = if self.owner == Owner::CaseCell && !is_removed {
            format!("Test ({id})")
        } else {
            "Test".to_owned()
        };
        let mut text = requirement(
            &name,
            &format!("{name}-AC-1"),
            &format!("{name}-CON-1"),
            &cell,
        );
        match self.owner {
            Owner::InterfaceCriterion => text = text.replace("type: FR", "type: interface"),
            Owner::CaseRecord => {
                let target = match self.state {
                    MarkState::TargetMissing => format!("FR-{:03}", number + 500),
                    _ => format!("ix://example/shop/{name}"),
                };
                let verb = if self.state == MarkState::TargetNone {
                    "references"
                } else {
                    "verifies"
                };
                let case = format!(
                    "---\nid: {id}\ntitle: Row\ntype: TC\nrelationships:\n  \
                     - {{target: '{target}', type: {verb}}}\n---\n\n# {id}: Row\n"
                );
                let file = format!("spec/test/{id}.md");
                if is_removed {
                    std::fs::remove_file(repo.join(&file)).expect("remove the test case");
                } else {
                    write(repo, &file, &case);
                }
            }
            _ => {}
        }
        if is_removed {
            text = match self.owner {
                Owner::Constraint => text.replace("-CON-1", "-CON-2"),
                Owner::InterfaceCriterion => text.replace("-AC-1", "-AC-2"),
                Owner::Measure => text.replace("| Closing time | 10 ms | 20 ms | Test |\n", ""),
                _ => text,
            };
        }
        let folder = "spec/functional";
        write(repo, &format!("{folder}/{name}.md"), &text);
        if self.state == MarkState::TwoRecords {
            let copy = match self.owner {
                Owner::CaseRecord | Owner::CaseCell => record("TC", &id, "# Row\n"),
                Owner::CaseRow => return,
                _ => text,
            };
            write(repo, &format!("spec/copies/{number}-one.md"), &copy);
            write(repo, &format!("spec/copies/{number}-two.md"), &copy);
        }
    }

    /// The row of the Test Matrix `matrix`, if it has one.
    fn matrix_row(self, matrix: usize, at_head: bool) -> Option<String> {
        let target = match self.state {
            MarkState::TargetMissing => format!("FR-{:03}-AC-1", self.number + 500),
            MarkState::TargetNone => "-".to_owned(),
            _ => format!("{}-AC-1", self.record()),
        };
        let is_removed = at_head && self.state == MarkState::RemovedAtHead;
        (self.owner == Owner::CaseRow
            && !is_removed
            && (matrix == 1 || self.state == MarkState::TwoRecords))
            .then(|| format!("| {} | Row | Unit | P1 | {target} | ✅ |\n", self.id()))
    }

    /// Whether the mark leads to its record, and whether it is a gap.
    fn found(self, data: &Value, side: &str) -> (bool, bool) {
        let path = format!("tests/row{}.rs", self.number);
        let mark = self.mark();
        let leads = data["written"]
            .as_array()
            .expect("written")
            .iter()
            .any(|hit| {
                hit["id"] == format!("ix://example/shop/{}", self.record())
                    && hit["site"]["side"] == side
                    && hit["reason"].as_str().is_some_and(|reason| {
                        reason.starts_with(&path) && reason.contains(&format!("verifies {mark}"))
                    })
            });
        let gaps = data["gaps"].as_array().expect("gaps");
        let own: Vec<&str> = gaps
            .iter()
            .filter(|gap| gap["path"] == path.as_str() && gap["side"] == side)
            .filter_map(|gap| gap["detail"].as_str())
            .collect();
        let start = format!("unresolved trace id {mark}: ");
        assert!(
            own.iter().all(|detail| detail.starts_with(&start)),
            "{own:?}"
        );
        assert!(own.len() < 2, "one mark is one gap: {own:?}");
        (leads, !own.is_empty())
    }

    fn expected(self, side: &str) -> (bool, bool) {
        let leads = match self.state {
            MarkState::Present | MarkState::OwnAddress => true,
            MarkState::RemovedAtHead => side == "base",
            _ => false,
        };
        (leads, !leads)
    }
}

fn matrix(rows: &[Marked], number: usize, at_head: bool) -> String {
    let rows: String = rows
        .iter()
        .filter_map(|row| row.matrix_row(number, at_head))
        .collect();
    format!(
        "---\nid: TM-{number:03}\ntitle: Matrix\ntype: TestMatrix\n---\n\n\
         # TM-{number:03}: Matrix\n\n## Test Case Summary\n\n\
         | Test ID | Title | Type | Priority | Traces To | Status |\n\
         | --- | --- | --- | --- | --- | --- |\n{rows}"
    )
}

#[trace("FR-272-AC-14", "FR-272-AC-16")]
#[test]
fn a_mark_leads_to_the_record_that_owns_its_id_or_is_a_gap() {
    let (_scratch, ix_home) = default_modules();
    let repo = repository();
    let path = repo.path();
    let rows = Marked::all();
    let revision = |at_head: bool| {
        for row in &rows {
            row.write(path, at_head);
        }
        for number in [1, 2] {
            let text = matrix(&rows, number, at_head);
            write(path, &format!("spec/matrix-{number}.md"), &text);
        }
        commit(path)
    };
    let (base, head) = (revision(false), revision(true));
    let data = impact(&ix_home, path, "example/shop", &base, &head);
    let mut wrong = Vec::new();
    for row in rows {
        for side in SIDES {
            let found = row.found(&data, side);
            if found != row.expected(side) {
                wrong.push(format!("{side} {row:?} {}: {found:?}", row.mark()));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}\n{data}");
}

#[trace("FR-272-AC-16")]
#[test]
fn a_test_case_leads_to_everything_that_states_what_it_verifies() {
    let (_scratch, ix_home) = default_modules();
    let repo = repository();
    let path = repo.path();
    for id in ["FR-001", "FR-002", "FR-003"] {
        let cell = if id == "FR-003" {
            "Test (TC-001)"
        } else {
            "Test"
        };
        let text = requirement(id, &format!("{id}-AC-1"), &format!("{id}-CON-1"), cell);
        write(path, &format!("spec/functional/{id}.md"), &text);
    }
    write(
        path,
        "spec/test/pump.md",
        "---\nid: TC-001\ntitle: Row\ntype: TC\nrelationships:\n  \
         - {target: FR-001, type: verifies}\n  - {target: retention, type: verifies}\n  \
         - {target: FR-404, type: verifies}\n---\n\n# TC-001: Row\n",
    );
    write(
        path,
        "spec/retention.md",
        &record("control", "retention", "# Retention\n"),
    );
    write(
        path,
        "spec/matrix.md",
        "---\nid: TM-001\ntitle: Matrix\ntype: TestMatrix\n---\n\n# TM-001: Matrix\n\n\
         ## Test Case Summary\n\n\
         | Test ID | Title | Type | Priority | Traces To | Status |\n\
         | --- | --- | --- | --- | --- | --- |\n\
         | TC-001 | Row | Unit | P1 | FR-002-CON-1 | ✅ |\n",
    );
    let marks = [
        ("tests/by_id.rs", "TC-001"),
        (
            "tests/by_path.rs",
            "ix://Example/Shop/spec/test/pump.md#Setup",
        ),
    ];
    let revision = |value: u8| {
        for (file, mark) in marks {
            let test = format!(
                "#[trace(\"{mark}\")]\n#[test]\nfn holds() {{\n    assert_eq!({value}, {value});\n}}\n"
            );
            write(path, file, &test);
        }
        commit(path)
    };
    let (base, head) = (revision(1), revision(2));
    let data = impact(&ix_home, path, "example/shop", &base, &head);
    let reasons: BTreeSet<_> = data["written"]
        .as_array()
        .expect("written")
        .iter()
        .filter(|hit| hit["site"]["side"] == "head")
        .filter_map(|hit| Some((hit["id"].as_str()?, hit["reason"].as_str()?.to_owned())))
        .collect();
    let expected = marks
        .into_iter()
        .flat_map(|(file, mark)| {
            [
                ("ix://example/shop/FR-001", "FR-001"),
                ("ix://example/shop/FR-002", "FR-002-CON-1"),
                ("ix://example/shop/FR-003", "FR-003-AC-1"),
            ]
            .map(|(id, target)| {
                (
                    id,
                    format!("{file}:3 holds verifies {mark}, which verifies {target}"),
                )
            })
        })
        .collect();
    assert_eq!(reasons, expected, "{data}");
    let unresolved: Vec<&str> = data["gaps"]
        .as_array()
        .expect("gaps")
        .iter()
        .filter(|gap| gap["code"] == "trace_incomplete" && gap["side"] == "head")
        .filter_map(|gap| gap["detail"].as_str())
        .collect();
    let expected = marks.map(|(file, mark)| {
        format!(
            "unresolved trace id {mark}: {file}:3 holds verifies it, which verifies \
             FR-404, which no record of this revision holds as written"
        )
    });
    assert_eq!(unresolved, expected, "{data}");
}

#[trace("FR-272-AC-16")]
#[test]
fn a_control_cannot_supply_test_case_verification() {
    let (_scratch, ix_home) = default_modules();
    let repo = repository();
    let path = repo.path();
    write(
        path,
        "spec/functional/FR-001.md",
        &requirement("FR-001", "FR-001-AC-1", "FR-001-CON-1", "Test"),
    );
    write(
        path,
        "spec/matrix.md",
        "---\nid: TM-001\ntitle: Matrix\ntype: TestMatrix\n---\n\n# TM-001: Matrix\n\n\
         ## Test Case Summary\n\n\
         | Test ID | Title | Type | Priority | Traces To | Status |\n\
         | --- | --- | --- | --- | --- | --- |\n\
         | TC-001 | Row | Unit | P1 | FR-001-CON-1 | ✅ |\n",
    );
    for id in ["CON-001", "TC-001"] {
        write(
            path,
            "spec/control.md",
            &format!(
                "---\nid: {id}\ntype: control\nrelationships:\n  - {{target: FR-001, type: verifies}}\n---\n\n# Control\n"
            ),
        );
        let base = commit(path);
        write(
            path,
            "tests/control.rs",
            &format!("#[trace(\"{id}\")]\n#[test]\nfn control() {{}}\n"),
        );
        let head = commit(path);
        let data = impact(&ix_home, path, "example/shop", &base, &head);
        assert!(
            !data["written"]
                .as_array()
                .expect("written")
                .iter()
                .any(|hit| {
                    hit["reason"]
                        .as_str()
                        .is_some_and(|reason| reason.contains("tests/control.rs"))
                }),
            "{data}"
        );
        assert!(
            data["gaps"].as_array().expect("gaps").iter().any(|gap| {
                gap["path"] == "tests/control.rs"
                    && gap["detail"].as_str().is_some_and(|detail| {
                        detail.contains(if id == "TC-001" {
                            "spec/control.md and spec/matrix.md"
                        } else {
                            "record type control"
                        })
                    })
            }),
            "{data}"
        );
    }
}

#[trace("FR-272-AC-16")]
#[test]
fn a_repository_test_index_supplies_its_declared_test_cases() {
    let (_scratch, ix_home) = default_modules();
    let repo = repository();
    let path = repo.path();
    write(
        path,
        "spec/functional/FR-001.md",
        &requirement("FR-001", "FR-001-AC-1", "FR-001-CON-1", "Test"),
    );
    let index = |matrix, case| {
        format!(
            "---\nid: {matrix}\ntype: index\ntitle: Test Index\n---\n\n# Test Index\n\n\
         ## Test Case Summary\n\n\
         | Test ID | Title | Type | Priority | Traces To |\n\
         | --- | --- | --- | --- | --- |\n\
         | {case} | Row | Unit | P1 | FR-001-CON-1 |\n"
        )
    };
    write(path, "spec/tests.md", &index("TM-001", "TC-001"));
    write(path, "spec/other-index.md", &index("TM-002", "TC-002"));
    let base = commit(path);
    write(
        path,
        "tests/index.rs",
        "#[trace(\"TC-001\")]\n#[test]\nfn test_index() {}\n\n\
         #[trace(\"TC-002\")]\n#[test]\nfn unrelated_index() {}\n",
    );
    let head = commit(path);
    let data = impact(&ix_home, path, "example/shop", &base, &head);
    assert!(
        data["written"]
            .as_array()
            .expect("written")
            .iter()
            .any(|hit| {
                hit["id"] == "ix://example/shop/FR-001"
                    && hit["reason"].as_str().is_some_and(|reason| {
                        reason.contains("verifies TC-001, which verifies FR-001-CON-1")
                    })
            }),
        "{data}"
    );
    let gaps: Vec<_> = data["gaps"]
        .as_array()
        .expect("gaps")
        .iter()
        .filter(|gap| gap["path"] == "tests/index.rs")
        .filter_map(|gap| gap["detail"].as_str())
        .collect();
    assert_eq!(gaps.len(), 1, "{data}");
    assert!(
        gaps.first()
            .is_some_and(|gap| gap.contains("unresolved trace id TC-002")),
        "{data}"
    );
}

/// A `GoogleTest` fixture with two tests, and a value in the fixture alone.
fn fixture_source(limit: u8) -> String {
    format!(
        "#include <gtest/gtest.h>\n\nclass PumpTest : public ::testing::Test {{\n protected:\n  \
         int limit() const {{ return {limit}; }}\n}};\n\n\
         IX_TRACE(\"FR-001-AC-1\");\nTEST_F(PumpTest, Stops) {{\n  EXPECT_GT(limit(), 0);\n}}\n\n\
         IX_TRACE(\"TC-002\");\nTEST_F(PumpTest, Starts) {{\n  EXPECT_LT(limit(), 9);\n}}\n"
    )
}

#[trace("FR-272-AC-17")]
#[test]
fn a_changed_fixture_reports_the_requirements_of_its_tests() {
    let (_scratch, ix_home) = default_modules();
    let repo = repository();
    let path = repo.path();
    for (id, cell) in [("FR-001", "Test"), ("FR-002", "Test (TC-002)")] {
        let text = requirement(id, &format!("{id}-AC-1"), &format!("{id}-CON-1"), cell);
        write(path, &format!("spec/functional/{id}.md"), &text);
    }
    // A class of the same name in a file of its own is another fixture.
    write(
        path,
        "tests/valve_test.cpp",
        &fixture_source(7).replace("FR-001-AC-1", "FR-404-AC-1"),
    );
    write(path, "tests/pump_test.cpp", &fixture_source(1));
    let base = commit(path);
    write(path, "tests/pump_test.cpp", &fixture_source(2));
    let head = commit(path);
    let data = impact(&ix_home, path, "example/shop", &base, &head);
    for side in SIDES {
        let named: BTreeSet<&str> = data["written"]
            .as_array()
            .expect("written")
            .iter()
            .filter(|hit| hit["site"]["side"] == side)
            .filter(|hit| {
                hit["reason"].as_str().is_some_and(|reason| {
                    reason.ends_with("it runs the changed PumpTest of tests/pump_test.cpp")
                })
            })
            .filter_map(|hit| hit["id"].as_str())
            .collect();
        assert_eq!(
            named,
            BTreeSet::from(["ix://example/shop/FR-001", "ix://example/shop/FR-002"]),
            "{side}: {data}"
        );
    }
    let traces = |data: &Value| -> Vec<Value> {
        let gaps = data["gaps"].as_array().expect("gaps").iter();
        gaps.filter(|gap| gap["code"] == "trace_incomplete")
            .cloned()
            .collect()
    };
    assert_eq!(json!(traces(&data)), json!([]), "{data}");

    write(
        path,
        "tests/flow_test.cpp",
        "class FlowTest : public PumpTest {};\nTEST_F(FlowTest, Runs) {}\n",
    );
    let base = commit(path);
    write(path, "tests/pump_test.cpp", &fixture_source(3));
    let head = commit(path);
    let data = impact(&ix_home, path, "example/shop", &base, &head);
    let gaps = traces(&data);
    assert_eq!(gaps.len(), 2, "{data}");
    for gap in gaps {
        assert_eq!(gap["path"], "tests/pump_test.cpp");
        let detail = gap["detail"].as_str().expect("detail");
        assert!(detail.contains("PumpTest"), "{detail}");
        assert!(detail.contains(": tests/flow_test.cpp,"), "{detail}");
    }

    // A test that changed with its fixture has one gap for its mark, not two.
    std::fs::remove_file(path.join("tests/flow_test.cpp")).expect("remove the other user");
    let lost = |limit| fixture_source(limit).replace("FR-001-AC-1", "FR-404-AC-1");
    write(path, "tests/pump_test.cpp", &lost(4));
    let base = commit(path);
    let text = lost(5).replace("limit(), 0", "limit(), 1");
    write(path, "tests/pump_test.cpp", &text);
    let head = commit(path);
    let data = impact(&ix_home, path, "example/shop", &base, &head);
    let gaps = traces(&data);
    assert_eq!(gaps.len(), 2, "{gaps:?}");
    for gap in gaps {
        let detail = gap["detail"].as_str().expect("detail");
        assert!(
            detail.starts_with("unresolved trace id FR-404-AC-1: "),
            "{detail}"
        );
    }
}

#[trace("FR-272-AC-17")]
#[test]
fn fixture_users_follow_the_revision_and_include_forward_declarations() {
    let (_scratch, ix_home) = default_modules();
    let repo = repository();
    let path = repo.path();
    for id in ["FR-001", "FR-003", "FR-004"] {
        let text = requirement(id, &format!("{id}-AC-1"), &format!("{id}-CON-1"), "Test");
        write(path, &format!("spec/functional/{id}.md"), &text);
    }
    let for_revision = |limit, before| {
        let parent = if before {
            "PumpTest"
        } else {
            "::testing::Test"
        };
        let removed = if before {
            "IX_TRACE(\"FR-004-AC-1\");\nTEST_F(PumpTest, Removed) {}\n"
        } else {
            ""
        };
        let source = format!(
            "{}\nclass ZIntermediate : public {parent} {{}};\n\
             IX_TRACE(\"FR-003-AC-1\");\nTEST_F(ZIntermediate, Runs) {{}}\n{removed}",
            fixture_source(limit).replace("TC-002", "FR-001-AC-1")
        );
        write(path, "tests/pump_test.cpp", &source);
        write(
            path,
            "tests/header_fixture.hpp",
            &format!(
                "#include <gtest/gtest.h>\nusing testing::Test;\nclass HeaderFixture : public Test {{\n    int value = {limit};\n}};\n"
            ),
        );
        write(
            path,
            "tests/header_test.cpp",
            "#include <gtest/gtest.h>\n#include \"header_fixture.hpp\"\nclass HeaderFixture;\nTEST_F(HeaderFixture, Runs) {}\n",
        );
        write(
            path,
            "tests/header_transitive_test.cpp",
            "#include \"header_fixture.hpp\"\nTEST_F(\n    HeaderFixture, RunsTransitively) {}\n",
        );
        commit(path)
    };
    let (base, head) = (for_revision(1, true), for_revision(2, false));
    let data = impact(&ix_home, path, "example/shop", &base, &head);
    let written = data["written"].as_array().expect("written");
    let uses_pump = |side| {
        written.iter().any(|hit| {
            hit["site"]["side"] == side
                && hit["id"] == "ix://example/shop/FR-003"
                && hit["reason"].as_str().is_some_and(|reason| {
                    reason.ends_with("it runs the changed PumpTest of tests/pump_test.cpp")
                })
        })
    };
    assert!(uses_pump("base"), "{data}");
    assert!(!uses_pump("head"), "{data}");
    assert!(
        written.iter().any(|hit| {
            hit["site"]["side"] == "base" && hit["id"] == "ix://example/shop/FR-004"
        }),
        "{data}"
    );
    for side in SIDES {
        assert!(
            data["gaps"].as_array().expect("gaps").iter().any(|gap| {
                gap["side"] == side
                    && gap["path"] == "tests/header_fixture.hpp"
                    && gap["detail"].as_str().is_some_and(|detail| {
                        detail.contains("tests/header_test.cpp")
                            && detail.contains("tests/header_transitive_test.cpp")
                    })
            }),
            "{side}: {data}"
        );
    }
}
