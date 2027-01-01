// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Form external baselines from exports of an outside system and compare them.

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "each failed fixture operation needs to identify the missing premise"
)]

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

use ix_trace_rs::trace;
use quoin_change_assurance::external::{BaselineComparison, BaselineManifest, Moment};
use serde_json::{Value, json};

const FIRST: &str = "\
Setting,Value,Version,Changed by,Approved by,Changed at,Note
posting.limit,1000,4,ana,ben,2026-01-10T08:00:00Z,x
posting.approver,\"Finance, EU\",4,ana,ben,2026-01-10T08:00:00Z,x
session.timeout,30,4,ana,,2026-01-10T08:00:00Z,x
";
const SECOND: &str = "\
Setting,Value,Version,Changed by,Approved by,Changed at,Note
posting.approver,\"Finance, EU\",4,ana,ben,2026-01-10T08:00:00Z,x
session.timeout,60,4,eve,,2026-02-20T08:00:00Z,x
password.length,14,4,eve,ben,2026-02-21T08:00:00Z,x
";

fn mapping(format: &str) -> Value {
    json!({
        "schema_version": 1, "format": format,
        "baseline_id": "client:finance", "coverage_scope_id": "client:finance-production",
        "system": "erp", "environment": "tenant 100, production",
        "columns": {
            "setting": ["Setting"], "value": "Value", "version": "Version",
            "changed_by": "Changed by", "approved_by": "Approved by", "changed_at": "Changed at",
        },
    })
}

struct Fixture(tempfile::TempDir);

impl Fixture {
    fn new() -> Self {
        Self(tempfile::tempdir().expect("fixture directory"))
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    fn write(&self, name: &str, content: impl AsRef<[u8]>) {
        fs::write(self.path(name), content).expect("fixture file");
    }

    /// Run the import in the fixture directory, with `further` arguments.
    fn import(&self, export: &str, out: &str, further: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_quoin"))
            .current_dir(self.0.path())
            .args([
                "change-assurance",
                "import-baseline",
                "--mapping",
                "mapping.json",
            ])
            .args(["--export", export, "--out", out, "--json"])
            .args(further)
            .output()
            .expect("quoin runs")
    }
}

fn payload(output: &Output) -> Value {
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("JSON output")
}

const JANUARY: [&str; 8] = [
    "--revision",
    "1",
    "--captured-at",
    "2026-01-31T10:00:00Z",
    "--fresh-until",
    "2026-02-28T10:00:00Z",
    "--completeness",
    "complete",
];

const FEBRUARY: [&str; 8] = [
    "--revision",
    "2",
    "--captured-at",
    "2026-02-28T09:00:00Z",
    "--fresh-until",
    "2026-03-31T00:00:00Z",
    "--completeness",
    "complete",
];

/// `(kind of difference, setting)` between `1.json` and `2.json`, by name.
fn differences(fixture: &Fixture) -> Vec<(&'static str, String)> {
    let [prior, candidate] = ["1.json", "2.json"].map(|name| {
        BaselineManifest::from_bytes(&fs::read(fixture.path(name)).expect("a written manifest"))
            .expect("a canonical manifest")
    });
    let as_of = Moment::parse("2026-03-01T00:00:00Z").expect("an instant");
    let comparison = BaselineComparison::new(&prior, &candidate, &as_of).expect("one baseline");
    assert_eq!(comparison.limits(), []);
    let mut found: Vec<_> = comparison
        .differences()
        .iter()
        .map(|difference| {
            let item = difference
                .after()
                .or(difference.before())
                .expect("one side");
            let name = item.setting().expect("a setting").name();
            (difference.as_str(), name.to_owned())
        })
        .collect();
    found.sort_by(|left, right| left.1.cmp(&right.1));
    found
}

/// The item of `setting` in a written manifest, without its derived members.
fn written(fixture: &Fixture, manifest: &str, setting: &str) -> Value {
    let manifest: Value =
        serde_json::from_slice(&fs::read(fixture.path(manifest)).expect("a written manifest"))
            .expect("JSON");
    let mut item = manifest["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["setting"] == setting)
        .expect("the setting is in the manifest")
        .clone();
    let members = item.as_object_mut().expect("an item");
    members.remove("item_id");
    members.remove("digest");
    item
}

#[trace("FR-294-AC-3")]
#[test]
fn a_csv_export_becomes_a_baseline_and_two_give_the_difference() {
    let fixture = Fixture::new();
    fixture.write("mapping.json", mapping("csv").to_string());
    fixture.write("january.csv", FIRST);
    fixture.write("february.csv", SECOND);
    let first = payload(&fixture.import("january.csv", "1.json", &JANUARY));
    assert_eq!(first["items"], 3);
    assert_eq!(first["completeness"], "complete");
    assert_eq!(first["not_stated"], json!([]));
    assert_eq!(first["unread_columns"], json!(["Note"]));
    assert_eq!(
        first["digest"],
        format!(
            "sha256:{}",
            quoin_store::attachment::sha256_hex(
                &fs::read(fixture.path("1.json")).expect("a written manifest")
            )
        )
    );
    assert_eq!(
        written(&fixture, "1.json", "posting.approver"),
        json!({
            "kind": "system_setting", "setting": "posting.approver",
            "state": {"value": "Finance, EU", "version": "4"},
            "changed_by": "ana", "approved_by": "ben", "changed_at": "2026-01-10T08:00:00Z",
        })
    );
    // An empty optional cell is an absent member.
    assert_eq!(
        written(&fixture, "1.json", "session.timeout").get("approved_by"),
        None
    );

    payload(&fixture.import("february.csv", "2.json", &FEBRUARY));
    assert_eq!(
        differences(&fixture),
        [
            ("added", "password.length".to_owned()),
            ("removed", "posting.limit".to_owned()),
            ("changed", "session.timeout".to_owned()),
        ]
    );
}

#[trace("FR-294-AC-3", "FR-294-AC-9")]
#[test]
fn a_json_export_becomes_a_baseline_and_two_give_the_difference() {
    let fixture = Fixture::new();
    fixture.write(
        "mapping.json",
        json!({
            "schema_version": 1, "format": "json", "rows": ["value"],
            "baseline_id": "client:crm", "coverage_scope_id": "client:crm-live",
            "system": "crm", "environment": "live",
            "columns": {
                "setting": ["object", "name"], "value": "value", "export_digest": "file",
            },
        })
        .to_string(),
    );
    let digest = |digit: &str| format!("sha256:{}", digit.repeat(64));
    let export = |limit: &str, flag: &str, file: &str| {
        format!(
            r#"{{"value": [
                {{"object": "account", "name": "limit", "value": {limit}}},
                {{"object": "account", "name": "locked", "value": {flag}}},
                {{"object": "lead", "name": "limit", "value": 5}},
                {{"object": "lead", "name": "form", "value": null, "file": "{file}"}}
            ]}}"#
        )
    };
    // Two numbers that one double cannot tell apart, and a string that has the
    // text of the boolean.
    fixture.write("1.export", export("9007199254740992", "true", &digest("1")));
    fixture.write(
        "2.export",
        export("9007199254740993", "\"true\"", &digest("2")),
    );
    payload(&fixture.import("1.export", "1.json", &JANUARY));
    payload(&fixture.import("2.export", "2.json", &FEBRUARY));
    assert_eq!(
        differences(&fixture),
        [
            ("changed", "account / limit".to_owned()),
            ("changed", "account / locked".to_owned()),
            ("changed", "lead / form".to_owned()),
        ]
    );
    assert_eq!(
        written(&fixture, "2.json", "account / limit")["state"],
        json!({"value": "9007199254740993", "value_format": "json"})
    );
    assert_eq!(
        written(&fixture, "2.json", "lead / form")["state"],
        json!({"export_digest": digest("2")})
    );
}

#[trace("FR-294-AC-8")]
#[test]
fn an_import_without_a_statement_about_the_export_is_partial_and_says_why() {
    let fixture = Fixture::new();
    fixture.write("mapping.json", mapping("csv").to_string());
    fixture.write("january.csv", FIRST);
    let (revision, fresh) = (&JANUARY[..4], &JANUARY[4..6]);
    let complete = &JANUARY[6..];
    for (name, further, not_stated) in [
        ("fresh.json", [revision, fresh].concat(), "completeness"),
        (
            "complete.json",
            [revision, complete].concat(),
            "fresh_until",
        ),
    ] {
        let report = payload(&fixture.import("january.csv", name, &further));
        assert_eq!(report["completeness"], "partial");
        assert_eq!(report["not_stated"], json!([not_stated]));
        let manifest: Value =
            serde_json::from_slice(&fs::read(fixture.path(name)).expect("a written manifest"))
                .expect("JSON");
        assert_eq!(manifest["source"]["completeness"], "partial");
    }

    let output = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .current_dir(fixture.0.path())
        .args(["change-assurance", "import-baseline"])
        .args(["--mapping", "mapping.json", "--export", "january.csv"])
        .args(["--out", "text.json"])
        .args(revision)
        .output()
        .expect("quoin runs");
    let text = String::from_utf8(output.stdout).expect("UTF-8 output");
    for line in [
        "wrote client:finance revision 1",
        "partial, because --completeness is not given",
        "partial, because --fresh-until is not given",
        "columns not read: Note",
    ] {
        assert!(text.contains(line), "{text}");
    }
}

#[trace("FR-294-AC-7")]
#[test]
fn a_refused_import_names_the_cause_and_writes_nothing() {
    let fixture = Fixture::new();
    fixture.write("mapping.json", mapping("csv").to_string());
    let mut digests = mapping("csv");
    digests["columns"] = json!({"setting": ["S"], "value": "V", "export_digest": "D"});
    fixture.write("digests.json", digests.to_string());
    let mut joined = mapping("csv");
    joined["columns"] = json!({"setting": ["S", "T"], "value": "V"});
    fixture.write("joined.json", joined.to_string());
    let header = FIRST.lines().next().expect("a header");
    let row = |content: &str| format!("{header}\na,1,,,,,\n{content}\n");
    let hash = format!("sha256:{}", "1".repeat(64));
    for (mapping, export, cause) in [
        ("mapping.json", row("b,1,,"), "row 2: 4 fields"),
        (
            "mapping.json",
            row("b,\"1,,,,,"),
            "row 2: a quote is not closed",
        ),
        (
            "mapping.json",
            row(",1,,,,,"),
            "row 2: the row has no setting",
        ),
        (
            "mapping.json",
            row("a,2,,,,,"),
            "row 2: setting \"a\" is already in row 1",
        ),
        (
            "mapping.json",
            row("b,1,,,,10.01.2026,"),
            "row 2: \"10.01.2026\" is not a time",
        ),
        (
            "mapping.json",
            row("b,1,,,,2026-02-01T00:00:00Z,"),
            "row 2: the setting was changed after",
        ),
        (
            "joined.json",
            "S,T,V\na,b / c,1\n".to_owned(),
            "row 1: a setting column contains or completes \" / \"",
        ),
        (
            "joined.json",
            "S,T,V\na /,b,1\n".to_owned(),
            "row 1: a setting column contains or completes \" / \"",
        ),
        ("mapping.json", format!("{header}\n"), "no rows"),
        ("mapping.json", String::new(), "no rows"),
        (
            "mapping.json",
            "Setting,Value\na,1\n".to_owned(),
            "no column \"Version\"",
        ),
        (
            "digests.json",
            "S,V,D,V\na,1,,2\n".to_owned(),
            "\"V\" is repeated",
        ),
        (
            "digests.json",
            "S,V,D\na,,\n".to_owned(),
            "row 1: the row has no value",
        ),
        (
            "digests.json",
            format!("S,V,D\na,1,{hash}\n"),
            "row 1: the row has a value and an export digest",
        ),
        (
            "digests.json",
            "S,V,D\na,,1111\n".to_owned(),
            "row 1: \"1111\" is not a sha256: digest",
        ),
    ] {
        fixture.write("export.csv", &export);
        let output = Command::new(env!("CARGO_BIN_EXE_quoin"))
            .current_dir(fixture.0.path())
            .args(["change-assurance", "import-baseline"])
            .args(["--mapping", mapping, "--export", "export.csv"])
            .args(["--out", "out.json"])
            .args(JANUARY)
            .output()
            .expect("quoin runs");
        let message = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{cause}: {message}");
        assert!(message.contains(cause), "{cause}: {message}");
        assert!(!fixture.path("out.json").exists(), "{cause}");
    }
}

/// The first export is over the size that is read. The second is under it, and
/// its manifest is over the size that a receipt accepts.
#[trace("FR-294-AC-7")]
#[test]
fn an_export_or_a_manifest_over_its_size_is_refused() {
    let fixture = Fixture::new();
    let mut plain = mapping("csv");
    plain["columns"] = json!({"setting": ["S"], "value": "V"});
    fixture.write("mapping.json", plain.to_string());
    let value = "v".repeat(1024);
    let export = |rows: usize| {
        let rows: Vec<String> = (0..rows).map(|row| format!("{row},{value}\n")).collect();
        format!("S,V\n{}", rows.concat())
    };
    for (rows, cause) in [
        (14 * 1024, "exceeds 14680064 bytes"),
        (4 * 1024, "one baseline per coverage scope"),
    ] {
        fixture.write("large.csv", export(rows));
        let output = fixture.import("large.csv", "out.json", &JANUARY);
        let message = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{message}");
        // The shell wraps a long message, so the words are compared.
        let words: Vec<&str> = message
            .split_whitespace()
            .filter(|word| *word != "›")
            .collect();
        assert!(words.join(" ").contains(cause), "{message}");
        assert!(!fixture.path("out.json").exists());
    }
}

#[trace("FR-294-AC-7")]
#[test]
fn an_existing_output_is_kept() {
    let fixture = Fixture::new();
    fixture.write("mapping.json", mapping("csv").to_string());
    fixture.write("january.csv", FIRST);
    let first = payload(&fixture.import("january.csv", "1.json", &JANUARY));
    // The same import again is no error.
    assert_eq!(
        payload(&fixture.import("january.csv", "1.json", &JANUARY)),
        first
    );
    let before = fs::read(fixture.path("1.json")).expect("a written manifest");
    let mut later = JANUARY;
    later[1] = "2";
    let refused = fixture.import("january.csv", "1.json", &later);
    assert_eq!(refused.status.code(), Some(2));
    let message = String::from_utf8_lossy(&refused.stderr);
    assert!(message.contains("exists with other content"), "{message}");
    assert_eq!(
        fs::read(fixture.path("1.json")).expect("a written manifest"),
        before
    );
}

/// Tracked by PLAT-3552: a file cut in its last value was `complete` without a word.
#[trace("FR-294-AC-13")]
#[test]
fn an_export_that_may_be_cut_or_damaged_is_named_and_still_read() {
    let fixture = Fixture::new();
    let mut two_columns = mapping("csv");
    two_columns["columns"] = json!({"setting": ["Module", "Name"], "value": "Value"});
    fixture.write("mapping.json", two_columns.to_string());
    let whole = "Module,Name,Value\nPurchasing,limit,5000\nSales,limit,15000\n";
    fixture.write("whole.csv", whole);
    let said = payload(&fixture.import("whole.csv", "whole.json", &JANUARY));
    assert_eq!(said["doubts"], json!([]));

    fixture.write("cut.csv", &whole[..whole.len() - 3]);
    let said = payload(&fixture.import("cut.csv", "cut.json", &JANUARY));
    assert_eq!(
        said["doubts"],
        json!(["the last row has no line end, so the file may be cut"])
    );

    fixture.write(
        "odd.csv",
        format!("{whole},limit,1\n,other,1\nPURCHASING, limit,9\n"),
    );
    let said = payload(&fixture.import("odd.csv", "odd.json", &JANUARY));
    assert_eq!(said["items"], 5);
    assert_eq!(
        said["doubts"],
        json!([
            "row 3 has no \"Module\", and 1 more such cases",
            "the settings of rows 1 and 5 differ only in capitals, spaces, hidden signs or how a letter is coded",
        ])
    );
}

/// Tracked by PLAT-3552: a value cut away before its line end, a sign that nobody
/// sees in a name and one letter in two codings went without a word.
#[trace("FR-294-AC-14")]
#[test]
fn an_empty_value_and_names_that_look_the_same_are_named() {
    let fixture = Fixture::new();
    let mut names = mapping("csv");
    names["columns"] = json!({"setting": ["Name"], "value": "Value"});
    fixture.write("mapping.json", names.to_string());
    let whole = "Name,Value\nlimit,5000\ncaf\u{e9},1\n";
    let said = |name: &str, more: &str| {
        fixture.write(&format!("{name}.csv"), format!("{whole}{more}"));
        let output = fixture.import(&format!("{name}.csv"), &format!("{name}.json"), &JANUARY);
        payload(&output)["doubts"].clone()
    };
    assert_eq!(said("clean", ""), json!([]));
    assert_eq!(
        said("empty", "other,\nmore,\n"),
        json!(["the value of row 3 is empty, and 1 more such cases"])
    );
    for (name, more, first) in [
        ("hidden", "li\u{200b}mit,9\n", 1),
        ("coding", "cafe\u{301},2\n", 2),
        ("wide", "\u{ff4c}imit,9\n", 1),
    ] {
        let expected = format!(
            "the settings of rows {first} and 3 differ only in capitals, spaces, hidden signs or \
             how a letter is coded"
        );
        assert_eq!(said(name, more), json!([expected]), "{name}");
    }
}
