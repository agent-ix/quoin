// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! The four mutation reports (cargo-mutants, Stryker, mutmut, Gremlins): each
//! unit with a mutant in the ratio has one entry with the score
//! killed / (killed + survived), or the report is refused (FR-033-AC-30,
//! AC-31, AC-32, AC-40, AC-41). The first byte picks the format.

use std::collections::BTreeMap;

use quoin_evidence::adapters::{parse_cargo_mutants, parse_gremlins, parse_mutmut, parse_stryker};
use quoin_evidence::types::{MAX_SURVIVORS_PER_ENTRY, Outcome};
use serde_json::{Value, json};

use super::choices::{Checked, Choices};

/// What a status word says about the mutant, by the table of FR-033.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Killed,
    Survived,
    Outside,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Format {
    CargoMutants,
    Stryker,
    Mutmut,
    Gremlins,
}

impl Format {
    /// The words of the tool for a class, from the table of FR-033.
    fn words(self, class: Class) -> &'static [&'static str] {
        match (self, class) {
            (Self::CargoMutants, Class::Killed) => &["CaughtMutant"],
            (Self::CargoMutants, Class::Survived) => &["MissedMutant", "Timeout"],
            (Self::CargoMutants, Class::Outside) => &["Unviable"],
            (Self::Stryker, Class::Killed) => &["Killed"],
            (Self::Stryker, Class::Survived) => &["Survived", "NoCoverage", "Timeout"],
            (Self::Stryker, Class::Outside) => &["CompileError", "RuntimeError", "Ignored"],
            (Self::Mutmut, Class::Killed) => &["killed"],
            (Self::Mutmut, Class::Survived) => {
                &["survived", "no tests", "timeout", "suspicious", "segfault"]
            }
            (Self::Mutmut, Class::Outside) => &["skipped", "caught by type check"],
            (Self::Gremlins, Class::Killed) => &["KILLED"],
            (Self::Gremlins, Class::Survived) => &["LIVED", "TIMED OUT", "NOT COVERED", "FLAKY"],
            (Self::Gremlins, Class::Outside) => &["NOT VIABLE", "SKIPPED"],
        }
    }

    /// A word of the tool that says that the run is not complete.
    fn unfinished(self) -> Option<&'static str> {
        match self {
            Self::CargoMutants => None,
            Self::Stryker => Some("Pending"),
            Self::Mutmut => Some("not checked"),
            Self::Gremlins => Some("RUNNABLE"),
        }
    }
}

#[derive(Clone, Copy)]
struct Mutant {
    unit: usize,
    /// The number in its unit, from 1.
    number: usize,
    /// The number in the report.
    id: usize,
    class: Class,
    word: &'static str,
}

/// What an entry says: symbol, path, outcome, score, survivors kept, and
/// whether survivors were left out.
type Row = (String, Option<String>, Outcome, f64, usize, bool);

const NAMES: [&str; 4] = ["alpha", "b_c", "é", "日本"];
const LINES: [u64; 3] = [1, 4_000_000_000, u64::MAX];

fn symbol_parts(format: Format, name: &str, with_class: bool) -> (String, Option<String>) {
    match format {
        Format::Stryker => {
            let path = format!("src/{name}.ts");
            (path.clone(), Some(path))
        }
        Format::CargoMutants => {
            let file = format!("src/{name}.rs");
            let symbol = if with_class {
                format!("{file}::{name}")
            } else {
                file.clone()
            };
            (symbol, Some(file))
        }
        Format::Mutmut => {
            let class = if with_class { "C." } else { "" };
            (format!("pkg.{name}.{class}f"), None)
        }
        Format::Gremlins => {
            let file = format!("pkg/{name}.go");
            (format!("{file}::{name}"), Some(file))
        }
    }
}

/// The entries that the requirement gives for the mutants, in symbol order,
/// or `None` for a report that has nothing to score.
fn expected(format: Format, units: &[bool], mutants: &[Mutant]) -> Option<Vec<Row>> {
    let mut rows: BTreeMap<String, (Option<String>, u64, u64)> = BTreeMap::new();
    for mutant in mutants {
        let (symbol, path) = symbol_parts(format, NAMES[mutant.unit], units[mutant.unit]);
        let row = rows.entry(symbol).or_insert((path, 0, 0));
        match mutant.class {
            Class::Killed => row.1 += 1,
            Class::Survived => row.2 += 1,
            Class::Outside => {}
        }
    }
    let rows: Vec<Row> = rows
        .into_iter()
        .filter(|(_, (_, killed, survived))| killed + survived > 0)
        .map(|(symbol, (path, killed, survived))| {
            let outcome = if survived == 0 {
                Outcome::Pass
            } else {
                Outcome::Fail
            };
            let kept = usize::try_from(survived).unwrap_or(usize::MAX);
            #[allow(clippy::cast_precision_loss, reason = "the counts are small")]
            let score = killed as f64 / (killed + survived) as f64;
            let left_out = kept > MAX_SURVIVORS_PER_ENTRY;
            (
                symbol,
                path,
                outcome,
                score,
                kept.min(MAX_SURVIVORS_PER_ENTRY),
                left_out,
            )
        })
        .collect();
    let has_kill = rows.iter().any(|row| row.3 > 0.0);
    // mutmut lists only survivors without `--all true`, which says nothing.
    let refused = rows.is_empty() || (format == Format::Mutmut && !has_kill);
    (!refused).then_some(rows)
}

fn count(mutants: &[Mutant], word: &str) -> usize {
    mutants.iter().filter(|mutant| mutant.word == word).count()
}

fn cargo_mutants(
    units: &[bool],
    mutants: &[Mutant],
    disagree: bool,
    choices: &mut Choices,
) -> String {
    let outcomes: Vec<Value> =
        std::iter::once(json!({"scenario": "Baseline", "summary": "Success"}))
            .chain(mutants.iter().map(|mutant| {
                let (_, file) =
                    symbol_parts(Format::CargoMutants, NAMES[mutant.unit], units[mutant.unit]);
                let file = file.unwrap_or_default();
                let line = LINES[mutant.id % LINES.len()];
                let mut scenario = json!({
                    "file": file,
                    "name": format!("{file}:{line}:5: replace with {}", mutant.id),
                    "span": {"start": {"line": line, "column": 5}},
                });
                if units[mutant.unit] {
                    scenario["function"] = json!({"function_name": NAMES[mutant.unit]});
                }
                json!({"scenario": {"Mutant": scenario}, "summary": mutant.word})
            }))
            .collect();
    let mut report = json!({
        "outcomes": outcomes,
        "caught": count(mutants, "CaughtMutant") + usize::from(disagree),
        "missed": count(mutants, "MissedMutant"),
        "timeout": count(mutants, "Timeout"),
        "unviable": count(mutants, "Unviable"),
        "total_mutants": mutants.len(),
    });
    if choices.one_in(2) {
        report["end_time"] = json!("2026-01-01T00:00:00Z");
    }
    if choices.one_in(3) {
        report["version"] = json!("25.0.0");
    }
    report.to_string()
}

fn stryker(units: &[bool], mutants: &[Mutant], choices: &mut Choices) -> String {
    let mut files = serde_json::Map::new();
    for (unit, with_class) in units.iter().enumerate() {
        let (path, _) = symbol_parts(Format::Stryker, NAMES[unit], *with_class);
        let listed: Vec<Value> = mutants
            .iter()
            .filter(|mutant| mutant.unit == unit)
            .map(|mutant| {
                let line = LINES[mutant.id % LINES.len()];
                json!({
                    "id": mutant.id.to_string(),
                    "mutatorName": "ArithmeticOperator",
                    "replacement": "-",
                    "status": mutant.word,
                    "location": {
                        "start": {"line": line, "column": 1},
                        "end": {"line": line, "column": 4},
                    },
                })
            })
            .collect();
        files.insert(path, json!({"language": "typescript", "mutants": listed}));
    }
    let mut report = json!({
        "schemaVersion": choices.pick(&["1", "2", "2.0"]),
        "files": files,
    });
    if choices.one_in(2) {
        report["thresholds"] = json!({"high": 80, "low": 60});
    }
    report.to_string()
}

fn mutmut(units: &[bool], mutants: &[Mutant]) -> String {
    mutants
        .iter()
        .map(|mutant| {
            let name = NAMES[mutant.unit];
            let mangled = if units[mutant.unit] {
                format!("pkg.{name}.x\u{1c1}C\u{1c1}f__mutmut_{}", mutant.number)
            } else {
                format!("pkg.{name}.x_f__mutmut_{}", mutant.number)
            };
            format!("    {mangled}: {}\n", mutant.word)
        })
        .collect()
}

fn gremlins(units: &[bool], mutants: &[Mutant], disagree: bool, choices: &mut Choices) -> String {
    let mut files = Vec::new();
    for (unit, with_class) in units.iter().enumerate() {
        let (_, file) = symbol_parts(Format::Gremlins, NAMES[unit], *with_class);
        let file = file.unwrap_or_default();
        let listed: Vec<Value> = mutants
            .iter()
            .filter(|mutant| mutant.unit == unit)
            .map(|mutant| {
                json!({
                    "id": format!("{file}:{}.1", mutant.id),
                    "function": NAMES[unit],
                    "type": "CONDITIONALS_NEGATION",
                    "status": mutant.word,
                    "line": LINES[mutant.id % LINES.len()],
                })
            })
            .collect();
        files.push(json!({"file_name": file, "mutations": listed}));
    }
    let mut report = json!({
        "schema_version": 1,
        "go_module": "example.com/m",
        "baseline_verified": true,
        "files": files,
    });
    if choices.one_in(4) {
        report["elapsed_seconds"] = json!(1.5);
    }
    if disagree || !choices.one_in(4) {
        for (total, word) in [
            ("mutants_killed", "KILLED"),
            ("mutants_lived", "LIVED"),
            ("mutants_not_viable", "NOT VIABLE"),
            ("mutants_not_covered", "NOT COVERED"),
            ("mutants_timed_out", "TIMED OUT"),
            ("mutants_flaky", "FLAKY"),
            ("mutants_skipped", "SKIPPED"),
        ] {
            report[total] = json!(count(mutants, word));
        }
        report["mutants_total"] = json!(mutants.len() + usize::from(disagree));
    }
    report.to_string()
}

#[allow(clippy::too_many_lines, reason = "one document and what it says")]
pub(crate) fn check(bytes: &[u8]) -> Checked {
    let mut choices = Choices::new(bytes);
    let mut checked = Checked::default();
    let format = choices.pick(&[
        Format::CargoMutants,
        Format::Stryker,
        Format::Mutmut,
        Format::Gremlins,
    ]);
    let units: Vec<bool> = (0..choices.below(4)).map(|_| choices.one_in(2)).collect();
    let mut mutants = Vec::new();
    for unit in 0..units.len() {
        let many = unit == 0 && choices.one_in(8);
        let total = if many {
            28 + choices.below(4)
        } else {
            choices.below(5)
        };
        for number in 1..=total {
            let class = if many {
                Class::Survived
            } else {
                choices.pick(&[
                    Class::Killed,
                    Class::Killed,
                    Class::Killed,
                    Class::Survived,
                    Class::Survived,
                    Class::Outside,
                ])
            };
            let word = choices.pick(format.words(class));
            let id = mutants.len() + 1;
            mutants.push(Mutant {
                unit,
                number,
                id,
                class,
                word,
            });
        }
    }
    if mutants
        .iter()
        .any(|mutant| mutant.number > MAX_SURVIVORS_PER_ENTRY)
    {
        checked.has("more survivors than an entry keeps");
    }
    let want = expected(format, &units, &mutants);
    let mut must_refuse = want.is_none();
    if must_refuse {
        checked.has("nothing in the ratio");
    }
    let (mut disagree, mut cut) = (false, false);
    let fault = choices.below(14);
    if !mutants.is_empty() {
        match fault {
            8 => {
                checked.has("unknown status word");
                mutants[0].word = "weird";
                must_refuse = true;
            }
            9 if format.unfinished().is_some() => {
                checked.has("run not complete");
                mutants[0].word = format.unfinished().unwrap_or_default();
                must_refuse = true;
            }
            10 if format != Format::CargoMutants => {
                checked.has("mutant listed twice");
                let again = Mutant {
                    word: mutants[0].word,
                    class: mutants[0].class,
                    ..mutants[0]
                };
                mutants.insert(1, again);
                must_refuse = true;
            }
            11 if matches!(format, Format::CargoMutants | Format::Gremlins) => {
                checked.has("count above the list");
                disagree = true;
                must_refuse = true;
            }
            12 => {
                checked.has("cut off");
                cut = true;
                must_refuse = true;
            }
            13 if format == Format::Mutmut => {
                // The first mutant of a function that has another is lost.
                if let Some(at) = mutants.iter().position(|mutant| {
                    mutant.number == 1
                        && mutants
                            .iter()
                            .any(|other| other.unit == mutant.unit && other.number == 2)
                }) {
                    checked.has("mutant number missing");
                    mutants.remove(at);
                    must_refuse = true;
                }
            }
            _ => {}
        }
    }
    let mut text = match format {
        Format::CargoMutants => cargo_mutants(&units, &mutants, disagree, &mut choices),
        Format::Stryker => stryker(&units, &mutants, &mut choices),
        Format::Mutmut => mutmut(&units, &mutants),
        Format::Gremlins => gremlins(&units, &mutants, disagree, &mut choices),
    };
    if format == Format::CargoMutants && choices.one_in(8) {
        // `outcomes` named twice: a reader that keeps the last loses the first list.
        checked.has("repeated member");
        text = format!("{{\"outcomes\":[],{}", &text[1..]);
        must_refuse = true;
    }
    if cut {
        if format == Format::Mutmut {
            // The last line loses its end: no line end follows it.
            text.pop();
        } else {
            let mut at = choices.place(text.len());
            while !text.is_char_boundary(at) {
                at -= 1;
            }
            text.truncate(at);
        }
    }
    finish(checked, format, text, &want, must_refuse)
}

#[allow(clippy::ref_option, reason = "the shape of `Checked::compare`")]
fn finish(
    mut checked: Checked,
    format: Format,
    text: String,
    want: &Option<Vec<Row>>,
    must_refuse: bool,
) -> Checked {
    let read = match format {
        Format::CargoMutants => parse_cargo_mutants(&text),
        Format::Stryker => parse_stryker(&text),
        Format::Mutmut => parse_mutmut(&text),
        Format::Gremlins => parse_gremlins(&text),
    }
    .map_err(|error| error.to_string());
    let read = read.map(|result| {
        let left_out: Vec<String> = result
            .unrepresented
            .unwrap_or_default()
            .into_iter()
            .filter(|item| item.state == "more survivors")
            .map(|item| item.symbol)
            .collect();
        let rows: Vec<Row> = result
            .entries
            .into_iter()
            .map(|entry| {
                let left = left_out
                    .iter()
                    .any(|symbol| symbol == entry.symbol.as_str());
                (
                    entry.symbol.as_str().to_owned(),
                    entry.path,
                    entry.outcome,
                    entry.score.unwrap_or(f64::NAN),
                    entry.survivors.map_or(0, |kept| kept.len()),
                    left,
                )
            })
            .collect();
        rows
    });
    checked.compare(&text, &read, if must_refuse { None } else { want.as_ref() });
    checked
}
