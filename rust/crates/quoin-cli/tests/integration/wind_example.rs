// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The published wind farm example, whole and damaged (FR-268, FR-269).

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "fixture and result assertions"
)]

use std::{
    fs,
    path::{Path, PathBuf},
};

use ix_trace_rs::trace;
use quoin_core::effective_access::{AccessReport, Decision, evaluate};
use quoin_core::field_lineage::{DeclarationStatus, LineageReport, trace as lineage};
use quoin_quire::paths::{Address, Corpus, GapCode, PathGap, ReportStatus, SnapshotRoot};
use quoin_quire::{ModuleRoot, ModuleSelection, ScopeRoot};
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::{access_modules, field_lineage::FAMILIES};

const GRANT: &str = "inputs/access-open/spec/G-T7.md";
const GROUP: &str = "inputs/access-open/spec/DIAGNOSTICS.md";
const MAPPING: &str = "inputs/flow/spec/MAP-SUPPLIER.md";

/// A copy of the example that a test can damage.
struct Wind {
    scratch: tempfile::TempDir,
    request: Value,
}

impl Wind {
    fn new(request: &str) -> Self {
        let example = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../docs/examples/wind-farm-maintenance-window");
        let text = fs::read_to_string(example.join("requests").join(request)).expect("request");
        let request: Value = serde_json::from_str(&text).expect("request JSON");
        let scratch = tempfile::tempdir().expect("copy of the example");
        for member in request["members"].as_array().expect("members") {
            let root = inputs(member).join("spec");
            fs::create_dir_all(scratch.path().join(&root)).expect("member directory");
            for entry in fs::read_dir(example.join(&root)).expect("member records") {
                let name = entry.expect("member record").file_name();
                fs::copy(
                    example.join(&root).join(&name),
                    scratch.path().join(&root).join(&name),
                )
                .expect("copy a record");
            }
        }
        Self { scratch, request }
    }

    fn path(&self, file: &str) -> PathBuf {
        self.scratch.path().join(file)
    }

    fn replace(&self, file: &str, before: &str, after: &str) {
        let text = fs::read_to_string(self.path(file)).expect("record");
        assert!(text.contains(before), "cannot alter {file}: {before}");
        fs::write(self.path(file), text.replacen(before, after, 1)).expect("altered record");
    }

    /// Cut the file off inside its frontmatter.
    fn cut(&self, file: &str) {
        let text = fs::read_to_string(self.path(file)).expect("record");
        let end = text.find("relationships:").expect("relations");
        fs::write(self.path(file), text.get(..end).expect("head")).expect("cut record");
    }

    fn omit(&mut self, repo: &str) {
        self.request["members"]
            .as_array_mut()
            .expect("members")
            .retain(|member| member["snapshot"]["repo"] != repo);
    }

    fn evaluation<T: DeserializeOwned>(&self) -> T {
        serde_json::from_value(self.request["evaluation"].clone()).expect("evaluation")
    }

    fn corpus(&self) -> Corpus {
        let staged = self.path("modules");
        let roots = access_modules::roots(&staged, FAMILIES);
        access_modules::strict(&roots);
        let modules = roots
            .iter()
            .map(ModuleRoot::open)
            .collect::<Result<Vec<_>, _>>()
            .expect("module roots");
        let members = self.request["members"]
            .as_array()
            .expect("members")
            .iter()
            .map(|member| SnapshotRoot {
                snapshot: serde_json::from_value(member["snapshot"].clone()).expect("snapshot"),
                observation: serde_json::from_value(member["observation"].clone())
                    .expect("observation"),
                root: Some(self.scratch.path().join(inputs(member))),
            })
            .collect();
        let scope = ScopeRoot::open(self.scratch.path()).expect("scope");
        Corpus::open(&ModuleSelection::Closed(modules), &scope, members).expect("example corpus")
    }

    fn access(&self) -> AccessReport {
        evaluate(&self.corpus(), &self.evaluation()).expect("access of the vendor")
    }

    fn lineage(&self) -> LineageReport {
        lineage(&self.corpus(), &self.evaluation()).expect("lineage of the vibration field")
    }
}

/// The folder of a member, from the root of the example.
fn inputs(member: &Value) -> PathBuf {
    let root = member["root"].as_str().expect("member root");
    PathBuf::from(root.strip_prefix("../").expect("root beside the requests"))
}

fn allowed(report: &AccessReport) -> usize {
    report
        .decisions
        .iter()
        .filter(|entry| entry.decision == Decision::Allow)
        .count()
}

fn names<'a>(
    gaps: impl IntoIterator<Item = &'a PathGap>,
    code: GapCode,
    reference: Option<&str>,
) -> bool {
    gaps.into_iter().any(|gap| {
        gap.code == code && (reference.is_none() || gap.reference.as_deref() == reference)
    })
}

fn declaration(report: &LineageReport, sink: &str) -> DeclarationStatus {
    let address = Address::new("example/wind-flow", sink).expect("sink address");
    report.destinations[&address].declaration
}

#[test]
#[trace("FR-268-AC-18")]
fn the_wind_example_allows_one_action_while_every_source_is_whole() {
    let report = Wind::new("access-open.json").access();
    assert_eq!(report.status, ReportStatus::Complete, "{:#?}", report.gaps);
    assert_eq!(report.gaps, []);
    assert_eq!(report.absence, Decision::Deny);
    assert_eq!(allowed(&report), 1);
}

#[test]
#[trace("FR-268-AC-18")]
fn the_wind_example_gives_no_complete_answer_from_a_damaged_source() {
    type Damage = fn(&mut Wind);
    let damages: [(&str, Damage, GapCode, Option<&str>); 8] = [
        (
            "no facility repository",
            |wind| wind.omit("example/wind-facility"),
            GapCode::MissingMember,
            None,
        ),
        (
            "cut grant",
            |wind| wind.cut(GRANT),
            GapCode::PartialSource,
            Some("spec/G-T7.md"),
        ),
        (
            "misspelled key",
            |wind| wind.replace(GRANT, "decision:", "conditions: ticket\ndecision:"),
            GapCode::InvalidDeclaration,
            Some("spec/G-T7.md: conditions"),
        ),
        (
            "misspelled relation of the grant",
            |wind| wind.replace(GRANT, "{type: granted_to", "{typ: granted_to"),
            GapCode::InvalidDeclaration,
            Some("spec/G-T7.md: relationships[0].typ"),
        ),
        (
            "misspelled relation of the group",
            |wind| wind.replace(GROUP, "has_member,", "has_members,"),
            GapCode::InvalidDeclaration,
            Some("spec/DIAGNOSTICS.md: relationships: has_members"),
        ),
        (
            "no recipient",
            |wind| {
                wind.replace(
                    GRANT,
                    "  - {type: granted_to, target: 'ix://example/wind-access/DIAGNOSTICS'}\n",
                    "",
                );
            },
            GapCode::InvalidDeclaration,
            Some("spec/G-T7.md: relationships: granted_to"),
        ),
        (
            "no permission",
            |wind| {
                wind.replace(
                    GRANT,
                    "  - {type: confers_permission, target: 'ix://example/wind-facility/PERM-read-vibration'}\n",
                    "",
                );
            },
            GapCode::InvalidDeclaration,
            Some("spec/G-T7.md: relationships: confers_permission"),
        ),
        (
            "other extension",
            |wind| {
                let renamed = wind.path(GRANT).with_extension("markdown");
                fs::rename(wind.path(GRANT), renamed).expect("rename the grant");
            },
            GapCode::PartialSource,
            Some("spec/G-T7.markdown"),
        ),
    ];
    for (name, damage, code, reference) in damages {
        let mut wind = Wind::new("access-open.json");
        damage(&mut wind);
        let report = wind.access();
        assert_eq!(report.status, ReportStatus::Partial, "{name}");
        assert_eq!(report.absence, Decision::Unknown, "{name}");
        assert_eq!(allowed(&report), 0, "{name}");
        assert!(
            names(&report.gaps, code, reference),
            "{name}: {:#?}",
            report.gaps
        );
    }
}

#[test]
#[trace("FR-269-AC-11")]
fn the_wind_example_declares_both_destinations_unless_the_mapping_is_damaged() {
    type Damage = fn(&Wind);
    let whole = Wind::new("lineage-open.json").lineage();
    assert!(whole.path_gaps.is_empty(), "{:#?}", whole.path_gaps);
    assert_eq!(whole.status, ReportStatus::Complete, "{:#?}", whole.gaps);
    for sink in ["HISTORIAN", "SUPPLIER-ANALYTICS"] {
        assert_eq!(declaration(&whole, sink), DeclarationStatus::Declared);
    }

    let damages: [(Damage, GapCode, &str); 2] = [
        (
            |wind| wind.cut(MAPPING),
            GapCode::PartialSource,
            "spec/MAP-SUPPLIER.md",
        ),
        (
            |wind| wind.replace(MAPPING, "maps_from", "maps_form"),
            GapCode::InvalidDeclaration,
            "spec/MAP-SUPPLIER.md: relationships: maps_form",
        ),
    ];
    for (damage, code, reference) in damages {
        let wind = Wind::new("lineage-open.json");
        damage(&wind);
        let report = wind.lineage();
        assert_eq!(report.status, ReportStatus::Partial, "{reference}");
        assert_eq!(
            declaration(&report, "HISTORIAN"),
            DeclarationStatus::Declared,
            "{reference}"
        );
        assert_eq!(
            declaration(&report, "SUPPLIER-ANALYTICS"),
            DeclarationStatus::Unknown,
            "{reference}"
        );
        assert!(
            names(&report.path_gaps, code, Some(reference)),
            "{reference}: {:#?}",
            report.path_gaps
        );
    }
}

/// The open window ends at 10:30, when the residual grant starts, and its records
/// say nothing about a later time.
#[test]
#[trace("FR-268-AC-25", "FR-269-AC-12")]
fn the_records_of_the_open_window_give_no_answer_for_a_later_time() {
    let gap = "ACCESS-T7-OPEN: observed at 2026-02-10T09:00:00Z, fresh until \
               2026-02-10T10:30:00Z, asked for 2026-02-10T11:05:00Z";
    let late = Wind::new("access-open-late.json");
    assert_eq!(late.request["evaluation"]["as_of"], "2026-02-10T11:05:00Z");
    let report = late.access();
    assert_eq!(report.status, ReportStatus::Partial);
    assert_eq!(report.absence, Decision::Unknown);
    let read = report.decisions.first().expect("the grant of the window");
    assert_eq!(read.decision, Decision::Unknown);
    assert!(
        names(&report.gaps, GapCode::StaleSource, Some(gap)),
        "{:#?}",
        report.gaps
    );

    let mut between = Wind::new("access-open.json");
    between.request["evaluation"]["as_of"] = Value::from("2026-02-10T10:45:00Z");
    let report = between.access();
    assert_eq!(report.status, ReportStatus::Partial);
    assert_eq!(report.absence, Decision::Unknown);
    let read = report.decisions.first().expect("the grant of the window");
    assert_eq!(read.decision, Decision::Unknown);

    let mut wind = Wind::new("lineage-open.json");
    wind.request["evaluation"]["as_of"] = Value::from("2026-02-10T11:05:00Z");
    let report = wind.lineage();
    assert_eq!(report.status, ReportStatus::Partial);
    for sink in ["HISTORIAN", "SUPPLIER-ANALYTICS"] {
        assert_eq!(declaration(&report, sink), DeclarationStatus::Unknown);
    }
    assert!(
        names(&report.path_gaps, GapCode::StaleSource, Some(gap)),
        "{:#?}",
        report.path_gaps
    );
}
