// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! OSV-Scanner: one finding for each vulnerability of each package, and each
//! package of the report is in `evaluated`, or the run is refused (FR-034-AC-32,
//! FR-149-AC-1, AC-2, AC-3, AC-4, AC-5, AC-7, AC-12, AC-14, AC-15, AC-16).

use quoin_evidence::adapters::parse_osv_scanner;
use serde_json::{Value, json};

use super::choices::{Checked, Choices};

const PROTOCOL: &str = "engineering-assurance.producer-execution-result/v1";

struct Package {
    purl: Option<&'static str>,
    name: &'static str,
    version: &'static str,
    vulnerabilities: Vec<(String, Option<&'static str>)>,
    /// The `vulnerabilities` member is left out, as `--all-packages` does.
    without_list: bool,
    severity: Option<&'static str>,
    violations: Vec<&'static str>,
}

impl Package {
    fn path(&self) -> String {
        self.purl
            .map_or_else(|| format!("{}@{}", self.name, self.version), str::to_owned)
    }

    fn json(&self) -> Value {
        let mut package = match self.purl {
            Some(purl) => json!({"purl": purl, "ecosystem": "npm"}),
            None => json!({"name": self.name, "version": self.version}),
        };
        package["extra"] = json!(1);
        let mut item = json!({"package": package});
        if !self.without_list || !self.vulnerabilities.is_empty() {
            let listed: Vec<Value> = self
                .vulnerabilities
                .iter()
                .map(|(id, summary)| {
                    let mut vulnerability = json!({"id": id, "modified": "2026-01-01"});
                    if let Some(summary) = summary {
                        vulnerability["summary"] = json!(summary);
                    }
                    vulnerability
                })
                .collect();
            item["vulnerabilities"] = json!(listed);
        }
        if let Some(severity) = self.severity {
            let ids: Vec<&String> = self.vulnerabilities.iter().map(|(id, _)| id).collect();
            item["groups"] = json!([{"ids": ids, "max_severity": severity}]);
        }
        if !self.violations.is_empty() {
            item["license_violations"] = json!(self.violations);
        }
        item
    }
}

type Listed = (String, Option<String>, String, Option<String>);
type Read = (Vec<Listed>, Vec<String>);

#[allow(clippy::too_many_lines, reason = "one document and what it says")]
pub(crate) fn check(bytes: &[u8]) -> Checked {
    let mut choices = Choices::new(bytes);
    let mut checked = Checked::default();
    let mut sources: Vec<Vec<Package>> = Vec::new();
    let mut number = 0;
    for _ in 0..choices.below(3) {
        let mut packages = Vec::new();
        for _ in 0..choices.below(4) {
            let (purl, name) = choices.pick(&[
                (Some("pkg:npm/%40scope/lodash@4.17.21"), "lodash"),
                (Some("pkg:cargo/serde@1.0.0"), "serde"),
                (None, "é"),
                (None, "日本"),
            ]);
            let vulnerabilities = (0..choices.below(3))
                .map(|_| {
                    number += 1;
                    let summary = choices.pick(&[None, Some("a flaw"), Some("")]);
                    (format!("GHSA-{number}"), summary)
                })
                .collect();
            packages.push(Package {
                purl,
                name,
                version: "1.2.3",
                vulnerabilities,
                without_list: choices.one_in(2),
                severity: choices.pick(&[None, Some("7.5"), Some("HIGH")]),
                violations: ["GPL-3.0", "AGPL-3.0"]
                    .into_iter()
                    .take(choices.below(3))
                    .collect(),
            });
        }
        sources.push(packages);
    }
    // A package named in two sources is listed once.
    if choices.one_in(6) && sources.len() == 2 && !sources[0].is_empty() {
        let (purl, name) = (sources[0][0].purl, sources[0][0].name);
        sources[1].push(Package {
            purl,
            name,
            version: "1.2.3",
            vulnerabilities: Vec::new(),
            without_list: true,
            severity: None,
            violations: Vec::new(),
        });
        checked.has("package in two sources");
    }
    let mut must_refuse = false;
    let mut exit = i64::from(choices.below(2) == 1);
    let (mut state, mut producer, mut path) = ("completed", "osv-scanner", "out/report.json");
    let mut length_off = 0;
    let mut cut = false;
    let first = sources.iter().position(|packages| !packages.is_empty());
    let first_vulnerable = sources.iter().position(|packages| {
        packages
            .iter()
            .any(|package| !package.vulnerabilities.is_empty())
    });
    let mut results: Value = Value::Null;
    let mut broken_package = None;
    match choices.below(18) {
        6 if first_vulnerable.is_some() => {
            checked.has("vulnerability without an id");
            broken_package = Some("no id");
        }
        7 if first.is_some() => {
            checked.has("source without packages");
            broken_package = Some("no packages");
        }
        8 => {
            checked.has("empty results");
            sources.clear();
        }
        9 if first.is_some() => {
            checked.has("package without identity");
            broken_package =
                Some(choices.pick(&["no package", "empty name", "bad purl", "no version"]));
        }
        10 if first.is_some() => {
            checked.has("vulnerabilities not a list");
            broken_package = Some("not a list");
        }
        11 => {
            checked.has("cut off");
            cut = true;
        }
        12 => {
            checked.has("another length");
            length_off = 1;
            must_refuse = true;
        }
        13 => {
            checked.has("run did not complete");
            state = choices.pick(&["failed", "timed_out"]);
            must_refuse = true;
        }
        14 => {
            checked.has("another producer");
            producer = "another";
            must_refuse = true;
        }
        15 => {
            checked.has("path that is not relative");
            path = choices.pick(&["/abs/report.json", "../report.json", ""]);
            must_refuse = true;
        }
        16 => {
            checked.has("another exit status");
            exit = 2;
            must_refuse = true;
        }
        _ => {}
    }
    if broken_package.is_some() || cut {
        must_refuse = true;
    }
    let mut listed_sources: Vec<Value> = sources
        .iter()
        .map(|packages| json!({"source": {"path": "/lock", "type": "lockfile"}, "packages": packages.iter().map(Package::json).collect::<Vec<_>>()}))
        .collect();
    // Only a source with a vulnerability can lose the id of one.
    let broken_at = match broken_package {
        Some("no id") => first_vulnerable,
        _ => first,
    };
    if let (Some(kind), Some(at)) = (broken_package, broken_at) {
        let source = &mut listed_sources[at];
        match kind {
            "no packages" => drop(source.as_object_mut().and_then(|it| it.remove("packages"))),
            "no id" => {
                for item in source["packages"].as_array_mut().into_iter().flatten() {
                    for vulnerability in
                        item["vulnerabilities"].as_array_mut().into_iter().flatten()
                    {
                        drop(vulnerability.as_object_mut().and_then(|it| it.remove("id")));
                    }
                }
            }
            "not a list" => source["packages"][0]["vulnerabilities"] = json!("none"),
            "no package" => drop(
                source["packages"][0]
                    .as_object_mut()
                    .and_then(|it| it.remove("package")),
            ),
            "empty name" => source["packages"][0]["package"] = json!({"name": "", "version": "1"}),
            "bad purl" => source["packages"][0]["package"] = json!({"purl": "not a purl"}),
            _ => source["packages"][0]["package"] = json!({"name": "x", "version": ""}),
        }
    }
    if !listed_sources.is_empty() || choices.one_in(2) {
        results = json!(listed_sources);
    }
    let mut report = if choices.one_in(2) || results.is_null() {
        json!({"results": results})
    } else {
        json!({"results": results, "experimental_config": {}})
    };
    if results.is_null() {
        report = json!({});
    }
    let mut report_text = report.to_string();
    if cut {
        let mut at = choices.place(report_text.len());
        while !report_text.is_char_boundary(at) {
            at -= 1;
        }
        report_text.truncate(at);
    }
    let length = u64::try_from(report_text.len()).unwrap_or(0) + length_off;
    let result = json!({
        "protocol": PROTOCOL,
        "producer": {"name": producer},
        "state": {"kind": state, "observation": {"exitCode": exit}},
        "artifacts": [
            {"role": "log", "path": "out/log.txt", "byteLength": 3},
            {"role": "advisory-report", "path": path, "byteLength": length},
        ],
    })
    .to_string();
    let mut findings = Vec::new();
    let mut evaluated: Vec<String> = Vec::new();
    for package in sources.iter().flatten() {
        let path = package.path();
        if !evaluated.contains(&path) {
            evaluated.push(path.clone());
        }
        for (id, summary) in &package.vulnerabilities {
            let message = summary.filter(|text| !text.is_empty()).unwrap_or(id);
            let severity = package.severity.map(str::to_owned);
            findings.push((id.clone(), severity, message.to_owned(), Some(path.clone())));
        }
        for violation in &package.violations {
            findings.push((
                "unclassified".to_owned(),
                Some("license_violation".to_owned()),
                (*violation).to_owned(),
                Some(path.clone()),
            ));
        }
    }
    // A run that found something and a report that lists nothing, and a report
    // without a package, say nothing.
    if sources.is_empty() || sources.iter().any(Vec::is_empty) || (exit == 1 && findings.is_empty())
    {
        must_refuse = true;
        checked.has("nothing to count");
    }
    let want: Read = (findings, evaluated);
    let read = parse_osv_scanner(&result, Some(&report_text)).map_err(|error| error.to_string());
    let read = read.map(|found| {
        let findings = found
            .findings
            .into_iter()
            .map(|finding| {
                (
                    finding.rule_id,
                    finding.severity,
                    finding.message.unwrap_or_default(),
                    finding.path,
                )
            })
            .collect();
        (findings, found.evaluated.unwrap_or_default())
    });
    let document = format!("{result}\n{report_text}");
    checked.compare(&document, &read, (!must_refuse).then_some(&want));
    checked
}
