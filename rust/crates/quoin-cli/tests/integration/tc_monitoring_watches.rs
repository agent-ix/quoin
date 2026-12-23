// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! A rule file that does not say what its clause has to check is refused, with the way
//! to a line that does (FR-280).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::fs;
use std::path::{Path, PathBuf};

use agent_ix_monitoring_contracts::{RULE, SinkExample};
use ix_trace_rs::trace;
use quoin_modules::{GitResolver, GixResolver, MarketplaceManifest, Revision, Source};

use crate::monitoring_support::{HOLDS, SINKS, Site, example, sink_example, steps};
use crate::tc_monitor_command::assert_refused;

/// The access rule of the released spec-objects-security 0.30.0.
const PUBLISHED: &str = include_str!("../fixtures/access-logging-0.30.0.fsl");
const UPDATE: &str = "update spec-objects-security to a release after 0.30.0";
const GENERATE: &str = "write the rule again with quoin evidence monitor-rule";
const ACCESS: &str = "// watches AccessIsAudited: categories health\n";
const DEFAULT_MODULES: &str = include_str!("../../../../../default-modules.yaml");

/// A site with one rule file, which each case changes.
struct Rules {
    site: Site,
    file: &'static str,
    input: String,
    arguments: &'static [(&'static str, &'static str)],
}

impl Rules {
    fn new(
        site: Site,
        file: &'static str,
        stream: &str,
        arguments: &'static [(&'static str, &'static str)],
    ) -> Self {
        let input = site.home.path().join("events.jsonl");
        fs::write(&input, stream).unwrap();
        Self {
            input: input.to_str().unwrap().to_owned(),
            site,
            file,
            arguments,
        }
    }

    fn of_accesses() -> Self {
        let stream = example("complete").stream;
        Self::new(Site::new(), "access_logging.fsl", stream, &[])
    }

    fn of_writes(sink: &SinkExample) -> Self {
        let stream = sink.example.stream;
        Self::new(Site::for_sinks(sink), "rule.fsl", stream, &SINKS)
    }

    /// The session is refused before the monitor runs, the store stays as it was, and
    /// the message has every one of `words` and none of `never`.
    #[track_caller]
    fn assert_refused(&self, rule: &str, words: &[&str], never: &[&str]) {
        fs::write(self.site.tool(self.file), rule).unwrap();
        let input = [("--input", self.input.as_str())];
        let extra = [&input[..], self.arguments].concat();
        let mut error = String::new();
        for word in words {
            error = assert_refused(&self.site, &extra, word);
        }
        for word in never {
            assert!(!error.contains(word), "{word} is in {error}");
        }
    }
}

/// The text with one line taken out or replaced.
fn with(rule: &str, line: &str, other: &str) -> String {
    assert_eq!(rule.matches(line).count(), 1, "{line}");
    rule.replace(line, other)
}

#[trace("FR-280-AC-50")]
#[test]
fn tc_2613_020_an_access_rule_without_a_good_line_is_refused_with_the_way_to_one() {
    let rules = Rules::of_accesses();
    let add = "add the line \"// watches AccessIsAudited: categories health|personal|financial|physical_operation\"";
    let any = "or \"// watches AccessIsAudited: any category\"";
    let missing = "no `watches` line says what the clause AccessIsAudited has to check";

    // As it was published, and as somebody adapted it. An update would take the
    // categories of the second one back.
    rules.assert_refused(PUBLISHED, &[missing, UPDATE], &["add the line"]);
    let adapted = with(PUBLISHED, "\"health\"", "\"personal\"");
    rules.assert_refused(&adapted, &[missing, add, any], &[UPDATE, GENERATE]);

    let without = with(RULE, ACCESS, "");
    rules.assert_refused(&without, &[missing, add, any], &[UPDATE, GENERATE]);
    let of_another = ACCESS.replace("AccessIsAudited", "AccessIsLogged");
    let other_clause = with(RULE, ACCESS, &of_another);
    rules.assert_refused(&other_clause, &[missing, add, any], &[UPDATE, GENERATE]);
    for damaged in [
        "// watches AccessIsAudited: categories helth",
        "// watches AccessIsAudited categories health",
        "//watches AccessIsAudited: categories health",
    ] {
        let rule = with(RULE, ACCESS, &format!("{damaged}\n"));
        let shown = format!("{damaged:?}, is no watches line");
        rules.assert_refused(&rule, &[&shown, "correct that line"], &[UPDATE, GENERATE]);
    }

    // The control: with its line the same rule is taken.
    let complete = example("complete");
    fs::write(rules.site.tool(rules.file), RULE).unwrap();
    rules.site.tell(&[HOLDS, HOLDS]);
    rules
        .site
        .session(complete.stream, &[])
        .assert_found("pass", &[]);
}

#[trace("FR-280-AC-50")]
#[test]
fn tc_2613_021_a_generated_rule_without_a_good_line_is_refused_with_the_way_to_one() {
    let sink = sink_example("covered-write");
    let rules = Rules::of_writes(sink);
    let line = sink
        .rule
        .lines()
        .find(|line| line.starts_with("// watches "))
        .expect("a line of the generator");
    let (clause, _) = line["// watches ".len()..].split_once(": ").unwrap();
    let missing = format!("no `watches` line says what the clause {clause} has to check");
    // Writing it again would take back what somebody changed by hand.
    let add =
        format!("when you changed it by hand, add the line \"// watches {clause}: categories ");

    let without = with(sink.rule, line, "");
    rules.assert_refused(&without, &[&missing, GENERATE, &add], &[UPDATE]);
    let other_clause = with(
        sink.rule,
        line,
        "// watches SomeOther_kinds_5: any category",
    );
    rules.assert_refused(&other_clause, &[&missing, GENERATE, &add], &[UPDATE]);
    let damaged = format!("{line}|");
    let rule = with(sink.rule, line, &damaged);
    let shown = format!("{damaged:?}, is no watches line");
    rules.assert_refused(&rule, &[&shown, "correct that line"], &[UPDATE, GENERATE]);

    // The control: with its line the same rule is taken.
    fs::write(rules.site.tool(rules.file), sink.rule).unwrap();
    rules.site.tell(&steps(&sink.example));
    rules
        .site
        .session(sink.example.stream, &SINKS)
        .assert_found(sink.example.expected.outcome, sink.example.expected.reasons);
}

/// The folder of the security module as `quoin module ensure-defaults` installs
/// it, at the ref of the default manifest. The checkout stands for the remote,
/// because a test has no network.
pub(crate) fn pinned_security_module(cache: &Path) -> PathBuf {
    let manifest = MarketplaceManifest::from_yaml(DEFAULT_MODULES).unwrap();
    let entry = manifest
        .entries
        .iter()
        .find(|entry| entry.name.as_str() == "spec-objects-security")
        .expect("a default module");
    let Source::GitSubdir {
        path,
        r#ref: Some(pin),
        ..
    } = &entry.source
    else {
        panic!("a pinned folder of a repository: {:?}", entry.source);
    };
    let checkout = std::env::var_os("SPEC_OBJECTS_SECURITY_DIR").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../spec-objects-security"),
        PathBuf::from,
    );
    GixResolver::new(cache)
        .resolve(
            checkout.to_str().unwrap(),
            Revision::Ref(pin),
            Some(path.as_str()),
        )
        .expect("the security checkout has the pinned ref")
        .dir
}

fn default_access_rule() -> String {
    let cache = tempfile::tempdir().unwrap();
    let module = pinned_security_module(cache.path());
    fs::read_to_string(module.join("monitors/access_logging.fsl")).unwrap()
}

#[trace("FR-280-AC-72")]
#[test]
fn tc_2613_022_the_access_rule_of_a_default_install_is_accepted() {
    let site = Site::new();
    fs::write(site.tool("access_logging.fsl"), default_access_rule()).unwrap();
    site.tell(&[HOLDS, HOLDS]);
    site.session(example("complete").stream, &[])
        .assert_found("pass", &[]);
}
