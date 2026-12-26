// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Cobertura: the lines and branches of each file are the `line` elements under
//! the `lines` of its classes, or the report is refused (FR-290-AC-3 to AC-6,
//! AC-8, AC-9, AC-11, AC-12).

use std::collections::{BTreeMap, BTreeSet};

use quoin_evidence::adapters::parse_cobertura;
use quoin_evidence::types::Branches;

use super::choices::{Checked, Choices};

const NAMES: [&str; 3] = ["src/a.py", "src/é.py", "src/a&b.py"];
const HITS: [u64; 4] = [0, 1, 7, u64::MAX];

#[derive(Clone)]
struct Line {
    number: u64,
    hits: u64,
    /// Covered and valid conditions.
    branch: Option<(u64, u64)>,
}

struct File {
    name: &'static str,
    lines: Vec<Line>,
    /// The `branch-rate` of each of its classes.
    rates: Vec<Option<&'static str>>,
}

type Listed = (String, (u64, u64), Option<(u64, u64)>);
type Read = (Vec<Listed>, Option<(u64, u64)>);

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
}

/// The figures the requirement gives, `None` for a refusal.
fn expected(files: &[File], source: &str, totals: &Totals) -> Option<Read> {
    if files.is_empty() || files.iter().all(|file| file.lines.is_empty()) {
        return None;
    }
    let mut listed = BTreeMap::new();
    let mut line_numbers = BTreeMap::<&'static str, BTreeSet<u64>>::new();
    let (mut lines, mut branches) = ((0_u64, 0_u64), (0_u64, 0_u64));
    let measured_by_line = files
        .iter()
        .any(|file| file.lines.iter().any(|line| line.branch.is_some()));
    for file in files {
        if file
            .lines
            .iter()
            .any(|line| !line_numbers.entry(file.name).or_default().insert(line.number))
        {
            return None;
        }
        let valid = u64::try_from(file.lines.len()).unwrap_or(u64::MAX);
        let covered = u64::try_from(file.lines.iter().filter(|line| line.hits > 0).count())
            .unwrap_or(u64::MAX);
        let conditions = file
            .lines
            .iter()
            .filter_map(|line| line.branch)
            .fold((0, 0), |sum, count| (sum.0 + count.0, sum.1 + count.1));
        lines = (lines.0 + covered, lines.1 + valid);
        branches = (branches.0 + conditions.0, branches.1 + conditions.1);
        let path = if source.is_empty() {
            file.name.to_owned()
        } else {
            format!("{}/{}", source.trim_end_matches('/'), file.name)
        };
        let says_no_branch = file.rates.iter().all(|rate| *rate == Some("1"));
        let entry = listed
            .entry(path)
            .or_insert(((0_u64, 0_u64), (0_u64, 0_u64), true));
        entry.0 = (entry.0.0 + covered, entry.0.1 + valid);
        entry.1 = (
            entry.1.0 + conditions.0,
            entry.1.1 + conditions.1,
        );
        entry.2 &= says_no_branch;
    }
    if let Some(stated) = totals.lines {
        if stated != lines {
            return None;
        }
    }
    let stated = totals.branches;
    if stated.is_some_and(|stated| stated.0 > stated.1) {
        return None;
    }
    let mut kept = None;
    if let Some(stated) = stated {
        if stated.1 < branches.1 || stated.0 < branches.0 {
            return None;
        }
        kept = (stated != branches).then_some(stated);
    }
    let measured = measured_by_line || stated.is_some_and(|stated| stated.1 > 0);
    let mut files = Vec::new();
    for (path, (counts, conditions, says_no_branch)) in listed {
        let read = if conditions.1 > 0 || (measured && says_no_branch) {
            Some(conditions)
        } else {
            None
        };
        files.push((path, counts, read));
    }
    Some((files, kept))
}

#[derive(Default)]
struct Totals {
    lines: Option<(u64, u64)>,
    branches: Option<(u64, u64)>,
}

#[allow(clippy::too_many_lines, reason = "one document and what it says")]
pub(crate) fn check(bytes: &[u8]) -> Checked {
    let mut choices = Choices::new(bytes);
    let mut checked = Checked::default();
    let mut files = Vec::new();
    for name in NAMES.iter().copied().take(choices.below(4)) {
        let mut lines = Vec::new();
        for number in 0..choices.below(5) {
            let branch = choices
                .one_in(4)
                .then(|| choices.pick(&[(1, 2), (0, 2), (2, 2), (0, 1)]));
            lines.push(Line {
                number: 1 + u64::try_from(number).unwrap_or(0),
                hits: choices.pick(&HITS),
                branch,
            });
        }
        let rates = (0..1 + choices.below(2))
            .map(|_| choices.pick(&[None, Some("0"), Some("1")]))
            .collect();
        files.push(File { name, lines, rates });
    }
    let source = choices.pick(&["", "/work", "pkg/"]);
    let has_source = choices.one_in(2);
    let listed_lines = files.iter().fold((0, 0), |sum, file| {
        let covered = file.lines.iter().filter(|line| line.hits > 0).count();
        (
            sum.0 + u64::try_from(covered).unwrap_or(0),
            sum.1 + u64::try_from(file.lines.len()).unwrap_or(0),
        )
    });
    let listed_branches = files
        .iter()
        .flat_map(|file| file.lines.iter().filter_map(|line| line.branch))
        .fold((0, 0), |sum, count| (sum.0 + count.0, sum.1 + count.1));
    let mut totals = Totals::default();
    if choices.one_in(2) {
        totals.lines = Some(listed_lines);
    }
    match choices.below(3) {
        1 => totals.branches = Some(listed_branches),
        // What a writer that counts branches on lines it does not list says.
        2 => totals.branches = Some((listed_branches.0, listed_branches.1 + 3)),
        _ => {}
    }
    let mut pair_half = false;
    let (mut fault, mut sources) = (0, vec![source.to_owned()]);
    let mut must_refuse = false;
    if !files.is_empty() {
        fault = choices.below(24);
        match fault {
            8 => {
                checked.has("line totals differ");
                totals.lines = Some((listed_lines.0, listed_lines.1 + 1));
                must_refuse = true;
            }
            9 => {
                checked.has("branch totals below the listed");
                totals.branches = Some(if listed_branches.1 > 0 {
                    (listed_branches.0, listed_branches.1 - 1)
                } else {
                    (6, 5)
                });
                must_refuse = true;
            }
            10 => {
                checked.has("one total of a pair");
                pair_half = true;
                totals.lines = None;
                must_refuse = true;
            }
            11 if !files[0].lines.is_empty() => {
                checked.has("repeated line");
                let again = files[0].lines[0].clone();
                files[0].lines.push(again);
                must_refuse = true;
            }
            12 | 13 | 14 | 16 | 17 | 19 => {
                must_refuse = true;
                checked.has(match fault {
                    12 => "another root",
                    13 => "cut off",
                    14 => "internal subset",
                    16 => "unknown entity",
                    17 => "too deep",
                    _ => "two sources",
                });
                if fault == 19 {
                    sources = vec!["a".to_owned(), "b".to_owned()];
                }
            }
            15 => checked.has("external DTD"),
            18 if !files[0].lines.is_empty() => {
                checked.has("unreadable line");
                must_refuse = true;
            }
            _ => {}
        }
    }
    let bad = choices.below(5);
    let has_totals_text = pair_half;
    let want = if must_refuse {
        None
    } else {
        let source = if has_source { source } else { "" };
        expected(&files, source, &totals)
    };
    must_refuse |= want.is_none();

    let mut classes = String::new();
    for (index, file) in files.iter().enumerate() {
        let split = if file.rates.len() > 1 {
            (file.lines.len() / 2).max(1).min(file.lines.len())
        } else {
            file.lines.len()
        };
        for (part, rate) in file.rates.iter().enumerate() {
            let range = if part == 0 {
                0..split
            } else {
                split..file.lines.len()
            };
            let mut written = String::new();
            for (at, line) in file.lines[range].iter().enumerate() {
                let (number, hits) = (line.number, line.hits);
                let mut element = format!("<line number=\"{number}\" hits=\"{hits}\"");
                if fault == 18 && index == 0 && part == 0 && at == 0 {
                    element = match bad {
                        0 => format!("<line hits=\"{hits}\""),
                        1 => format!("<line number=\"{number}\""),
                        2 => format!("<line number=\"{number}\" hits=\"{hits}\" branch=\"maybe\""),
                        3 => format!("<line number=\"{number}\" hits=\"{hits}\" branch=\"true\""),
                        _ => format!(
                            "<line number=\"{number}\" hits=\"{hits}\" branch=\"true\" condition-coverage=\"half\""
                        ),
                    };
                } else if let Some((covered, valid)) = line.branch {
                    let word = choices.pick(&["true", "True", "TRUE"]);
                    let percent = covered * 100 / valid;
                    element.push_str(&format!(
                        " branch=\"{word}\" condition-coverage=\"{percent}% ({covered}/{valid})\""
                    ));
                } else if choices.one_in(4) {
                    element.push_str(" branch=\"false\"");
                }
                written.push_str(&element);
                written.push_str("/>");
            }
            let rate = rate.map_or_else(String::new, |rate| format!(" branch-rate=\"{rate}\""));
            // The lines under `methods` repeat those of the class.
            let methods = if file.lines.is_empty() || choices.one_in(2) {
                String::new()
            } else {
                "<methods><method name=\"m\"><lines><line number=\"1\" hits=\"99\"/></lines></method></methods>"
                    .to_owned()
            };
            classes.push_str(&format!(
                "<class name=\"c{part}\" filename=\"{}\"{rate}>{methods}<lines>{written}</lines></class>",
                escaped(file.name)
            ));
        }
    }
    let mut root = String::from("<coverage version=\"7.0\"");
    let mut states = Vec::new();
    if let Some((covered, valid)) = totals.lines {
        states.push(format!(
            " lines-valid=\"{valid}\" lines-covered=\"{covered}\""
        ));
    }
    if let Some((covered, valid)) = totals.branches {
        states.push(format!(
            " branches-valid=\"{valid}\" branches-covered=\"{covered}\""
        ));
    }
    if has_totals_text {
        states.push(format!(" lines-valid=\"{}\"", listed_lines.1));
    }
    root.push_str(&states.concat());
    root.push('>');
    let sources = if has_source || fault == 19 {
        let each: String = sources
            .iter()
            .map(|source| format!("<source>{source}</source>"))
            .collect();
        format!("<sources>{each}</sources>")
    } else {
        String::new()
    };
    let (open, close) = if fault == 17 {
        ("<n>".repeat(70), "</n>".repeat(70))
    } else {
        (String::new(), String::new())
    };
    let body = format!(
        "{sources}{open}<packages><package name=\"p\"><classes>{classes}</classes></package></packages>{close}"
    );
    let extra = if fault == 16 {
        "<extra>&nope;</extra>"
    } else {
        ""
    };
    let name = if fault == 12 { "report" } else { "coverage" };
    let mut text =
        format!("{root}{body}{extra}</coverage>").replacen("<coverage", &format!("<{name}"), 1);
    if fault == 12 {
        text = text.replacen("</coverage>", "</report>", 1);
    }
    let doctype = match fault {
        14 => "<!DOCTYPE coverage [ <!ENTITY x \"y\"> ]>",
        15 => "<!DOCTYPE coverage SYSTEM \"http://coverage.example/coverage-04.dtd\">",
        _ => "",
    };
    let bom = if choices.one_in(6) { "\u{feff}" } else { "" };
    text = format!("{bom}<?xml version=\"1.0\" ?>\n{doctype}{text}\n");
    if fault == 13 {
        text.truncate(text.len().saturating_sub(2));
    }
    let read = parse_cobertura(&text).map_err(|error| error.to_string());
    let read = read.map(|result| {
        let files: Vec<Listed> = result
            .files
            .into_iter()
            .map(|file| {
                let branches = match file.branches {
                    Branches::Measured(count) => Some((count.covered, count.valid)),
                    Branches::NotMeasured => None,
                };
                (file.path, (file.lines.covered, file.lines.valid), branches)
            })
            .collect();
        let stated = result.stated_totals.map(|totals| {
            assert_eq!(totals.lines, None, "no line total is kept");
            totals.branches.map(|count| (count.covered, count.valid))
        });
        (files, stated.flatten())
    });
    checked.compare(&text, &read, if must_refuse { None } else { want.as_ref() });
    checked
}
