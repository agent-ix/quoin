// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `mutmut results --all true` → one entry per mutated function.
//!
//! mutmut 3 writes no report file with a result for each mutant. Its JSON export
//! holds the totals of the run alone, so the listing of the command is the one
//! output that says which mutant survived. The listing states no total: a text
//! cut at the end of a line reads as a complete one.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;

use super::AdapterResult;
use super::mutation::{MutantStatus, Tally, Unit};
use crate::error::EvidenceError;
use crate::types::Survivor;

const ADAPTER: &str = "mutmut";

/// What a listing without `--all true` looks like, for a refusal.
const KILLED_LEFT_OUT: &str = "`mutmut results` leaves killed mutants out unless it is run as \
                               `mutmut results --all true`";

/// The letter that mutmut puts around the class in the name of a method.
const CLASS_MARK: char = '\u{1c1}';

fn refuse(message: impl Into<String>) -> EvidenceError {
    EvidenceError::adapter(ADAPTER, message)
}

/// mutmut counts a timeout as detected. Here it is a mutant that no test
/// killed, as for every mutation adapter.
fn status_of(written: &str) -> Option<MutantStatus> {
    Some(match written {
        "killed" => MutantStatus::Killed,
        "survived" | "no tests" | "timeout" | "suspicious" | "segfault" => MutantStatus::Survived,
        "skipped" | "caught by type check" => MutantStatus::Outside,
        "not checked" | "check was interrupted by user" => MutantStatus::Unfinished,
        _ => return None,
    })
}

/// The function that a mutant name states and the number of the mutant in it:
/// `m.x_f__mutmut_1` is mutant 1 of `m.f`, `m.xǁCǁf__mutmut_2` mutant 2 of
/// `m.C.f`.
fn function_of(name: &str) -> Option<(String, u64)> {
    let (mangled, number) = name.rsplit_once("__mutmut_")?;
    let is_number = !number.starts_with('0') && number.bytes().all(|byte| byte.is_ascii_digit());
    let number: u64 = number.parse().ok().filter(|_| is_number)?;

    let (module, qualified) = match mangled.split_once(CLASS_MARK) {
        Some((before, method)) => {
            let (class, method) = method.split_once(CLASS_MARK)?;
            let parts = [class, method];
            if parts.iter().any(|part| !is_identifier(part)) {
                return None;
            }
            (before.strip_suffix(".x")?, format!("{class}.{method}"))
        }
        None => {
            let (module, function) = mangled.rsplit_once('.')?;
            let function = function.strip_prefix("x_")?;
            if !is_identifier(function) {
                return None;
            }
            (module, function.to_owned())
        }
    };
    // A module is named after its file, so its parts need not be identifiers.
    module
        .split('.')
        .all(|part| !part.is_empty() && part.trim() == part)
        .then(|| (format!("{module}.{qualified}"), number))
}

fn is_identifier(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|c| c == '_' || (c != CLASS_MARK && c.is_alphanumeric()))
}

/// Parse the listing of `mutmut results --all true`.
///
/// # Errors
///
/// Refuses a text without a final line end, a line that lists no mutant, a
/// repeated mutant, a function whose mutant numbers do not run from 1 without a
/// gap, a mutant without a result, and a listing without a killed mutant.
#[implements("FR-033-AC-31", "FR-033-AC-32", "FR-033-AC-34")]
pub fn parse_mutmut(raw: &str) -> Result<AdapterResult, EvidenceError> {
    if raw.trim().is_empty() {
        return Err(refuse("the text is empty — nothing was measured"));
    }
    if !raw.ends_with('\n') {
        return Err(refuse("the last line has no line end — the text was cut"));
    }
    let mut tally = Tally::new(ADAPTER);
    let mut numbers: BTreeMap<String, BTreeSet<u64>> = BTreeMap::new();
    for (index, line) in raw.lines().enumerate() {
        let at = || format!("line {}", index.saturating_add(1));
        let listed = line
            .strip_prefix("    ")
            .and_then(|line| line.split_once(": "))
            .and_then(|(name, status)| Some((name, status, function_of(name)?)));
        let Some((name, status, (function, number))) = listed else {
            return Err(refuse(format!(
                "{}: expected `    <mutant name>: <status>` as `mutmut results --all true` writes it",
                at()
            )));
        };
        if !numbers.entry(function.clone()).or_default().insert(number) {
            return Err(refuse(format!("{}: {name} is listed twice", at())));
        }
        tally.add(
            Unit {
                symbol: &function,
                path: None,
            },
            status,
            status_of(status),
            || format!("{}: {name}", at()),
            || Survivor::new(None, &format!("{name} ({status})")),
        )?;
    }
    for (function, numbers) in &numbers {
        // The numbers are distinct, so they run from 1 without a gap exactly
        // when each one is the number that follows the one before.
        if let Some(missing) = (1..)
            .zip(numbers)
            .find_map(|(expected, number)| (expected != *number).then_some(expected))
        {
            return Err(refuse(format!(
                "mutant {missing} of {function} is missing — the text is not complete, or {KILLED_LEFT_OUT}"
            )));
        }
    }
    if tally.is_without_kill() {
        let nothing_in_the_ratio = tally.into_result().err();
        return Err(nothing_in_the_ratio.unwrap_or_else(|| {
            refuse(format!(
                "no mutant was killed — either {KILLED_LEFT_OUT}, or the tests killed nothing and there is no score to record"
            ))
        }));
    }
    tally.into_result()
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use ix_trace_rs::trace;

    use super::{function_of, parse_mutmut};
    use crate::types::{MUTATION_SCORE_METRIC, Outcome};

    /// Written by mutmut 3.10.0 with `--all true`.
    const ALL: &str = include_str!("../../tests/fixtures/mutmut-3.10.0-all.txt");
    /// The same run listed without `--all true`.
    const WITHOUT_ALL: &str = include_str!("../../tests/fixtures/mutmut-3.10.0-without-all.txt");
    /// A run of one module only: the mutants of the other were not checked.
    const PARTIAL: &str = include_str!("../../tests/fixtures/mutmut-3.10.0-partial.txt");

    fn refusal(raw: &str) -> String {
        parse_mutmut(raw)
            .expect_err("the text must be refused")
            .to_string()
    }

    #[trace("FR-033-AC-31", "FR-033-AC-36")]
    #[test]
    fn a_real_listing_gives_one_scored_entry_per_function() {
        let result = parse_mutmut(ALL).unwrap();
        let read: Vec<(&str, Option<f64>, Outcome)> = result
            .entries
            .iter()
            .map(|entry| (entry.symbol.as_str(), entry.score, entry.outcome))
            .collect();
        assert_eq!(
            read,
            [
                ("dosing.calc.Dose.__init__", Some(1.0), Outcome::Pass),
                ("dosing.calc.Dose.total", Some(1.0 / 6.0), Outcome::Fail),
                ("dosing.calc.clamp", Some(0.0), Outcome::Fail),
                ("dosing.calc.untested", Some(0.0), Outcome::Fail),
                ("dosing.flat.double", Some(1.0), Outcome::Pass),
            ]
        );
        for entry in &result.entries {
            assert_eq!(entry.metric.as_deref(), Some(MUTATION_SCORE_METRIC));
            assert_eq!(entry.path, None, "mutmut names a module and no file");
            assert_eq!(entry.trace_ids, None);
        }
        let untested = result.entries[3].survivors.as_deref().unwrap();
        assert_eq!(untested.len(), 1);
        assert_eq!(untested[0].line, None);
        assert_eq!(
            untested[0].mutation,
            "dosing.calc.x_untested__mutmut_1 (no tests)"
        );
    }

    #[trace("FR-033-AC-31")]
    #[test]
    fn each_status_counts_as_the_table_says() {
        for (status, score) in [
            ("killed", 1.0),
            ("survived", 0.5),
            ("no tests", 0.5),
            ("timeout", 0.5),
            ("suspicious", 0.5),
            ("segfault", 0.5),
            ("skipped", 1.0),
            ("caught by type check", 1.0),
        ] {
            let text = format!("    m.x_f__mutmut_1: killed\n    m.x_f__mutmut_2: {status}\n");
            let result = parse_mutmut(&text).unwrap();
            assert_eq!(result.entries[0].score, Some(score), "{status}");
        }
    }

    #[trace("FR-033-AC-32")]
    #[test]
    fn a_status_without_a_result_or_meaning_refuses_the_text() {
        let message = refusal(PARTIAL);
        assert!(message.contains("the run is not complete"), "{message}");
        for (status, reason) in [
            ("check was interrupted by user", "the run is not complete"),
            ("escaped", "unknown status \"escaped\""),
            ("Killed", "unknown status \"Killed\""),
        ] {
            let text = format!("    m.x_f__mutmut_1: killed\n    m.x_f__mutmut_2: {status}\n");
            let message = refusal(&text);
            assert!(message.contains(reason), "{status}: {message}");
            assert!(message.contains("line 2"), "{status}: {message}");
        }
        let message = refusal("    m.x_f__mutmut_1: skipped\n");
        assert!(message.contains("nothing was measured"), "{message}");
    }

    #[trace("FR-033-AC-34")]
    #[test]
    fn a_listing_without_the_killed_mutants_names_the_option_and_the_other_cause() {
        for raw in [WITHOUT_ALL, "    m.x_f__mutmut_1: survived\n"] {
            let message = refusal(raw);
            assert!(message.contains("--all true"), "{message}");
            assert!(message.contains("killed nothing"), "{message}");
        }
    }

    #[trace("FR-033-AC-34")]
    #[test]
    fn a_text_cut_inside_a_line_is_refused() {
        for (cut, _) in ALL.char_indices() {
            if !ALL[..cut].ends_with('\n') {
                assert!(parse_mutmut(&ALL[..cut]).is_err(), "cut at byte {cut}");
            }
        }
    }

    #[trace("FR-033-AC-34")]
    #[test]
    fn a_text_of_another_form_is_refused_with_the_reason() {
        let killed = |name: &str| format!("    {name}: killed\n");
        let (one, two) = (killed("m.x_f__mutmut_1"), killed("m.x_f__mutmut_2"));
        let three = killed("m.x_f__mutmut_3");
        for (text, reason) in [
            (String::new(), "empty"),
            ("\n".to_owned(), "empty"),
            (
                format!("{one}{one}"),
                "line 2: m.x_f__mutmut_1 is listed twice",
            ),
            (format!("{one}{three}"), "mutant 2 of m.f is missing"),
            (format!("{two}{three}"), "mutant 1 of m.f is missing"),
            (format!("{one}\n{two}"), "line 2: expected"),
            (format!("{one}{}", two.trim_start()), "line 2: expected"),
            (format!("{one}To apply a mutant:\n"), "line 2: expected"),
        ] {
            let message = refusal(&text);
            assert!(message.contains(reason), "{text:?}: {message}");
        }
    }

    #[trace("FR-033-AC-31", "FR-033-AC-34")]
    #[test]
    fn a_mutant_name_states_its_function() {
        for (name, function) in [
            ("m.x_f__mutmut_1", Some(("m.f", 1))),
            ("a.b.x__private__mutmut_12", Some(("a.b._private", 12))),
            ("m.x_x_f__mutmut_1", Some(("m.x_f", 1))),
            ("m.xǁCǁ__init____mutmut_2", Some(("m.C.__init__", 2))),
            ("m.x.xǁCǁf__mutmut_2", Some(("m.x.C.f", 2))),
            ("m.x_f__mutmut_0", None),
            ("m.x_f__mutmut_01", None),
            ("m.x_f__mutmut_+1", None),
            ("m.x_f__mutmut_", None),
            ("m.x_f__mutmut_99999999999999999999", None),
            ("m.x_f", None),
            ("m.f__mutmut_1", None),
            ("x_f__mutmut_1", None),
            (".x_f__mutmut_1", None),
            ("m.x___mutmut_1", None),
            ("m.xǁCf__mutmut_1", None),
            ("m.xǁǁf__mutmut_1", None),
            ("m.xǁCǁfǁg__mutmut_1", None),
            ("tools.my-tool.x_f__mutmut_1", Some(("tools.my-tool.f", 1))),
        ] {
            let expected = function.map(|(function, number)| (function.to_owned(), number));
            assert_eq!(function_of(name), expected, "{name}");
        }
    }
}
