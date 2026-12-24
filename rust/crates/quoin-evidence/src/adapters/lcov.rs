// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! An lcov tracefile → the line and branch counts of each file.
//!
//! The counts come from the `DA` and `BRDA` records. The totals of a file must
//! agree with them, because that is the only sign of a record that was lost.
//! The format states no number of files, so a tracefile cut between two files
//! reads as a complete one.

use std::collections::BTreeSet;

use ix_trace_rs::implements;

use super::coverage::{CoverageResult, ListedFile, check_size};
use crate::error::EvidenceError;
use crate::types::{Count, StatedTotals};

const ADAPTER: &str = "lcov";

/// The tool whose line totals count a line once for each function that holds
/// it, so they differ from the listed lines in a complete report.
const LLVM_COV: &str = "llvm-cov";

/// The largest total that a stored number keeps exactly.
const MAX_TOTAL: u64 = (1 << 53) - 1;

fn refuse(message: impl Into<String>) -> EvidenceError {
    EvidenceError::adapter(ADAPTER, message)
}

/// The two totals that a file states for its lines or its branches.
#[derive(Debug, Default)]
struct Totals {
    valid: Option<u64>,
    covered: Option<u64>,
}

/// The names of the two totals, for a refusal.
#[derive(Clone, Copy)]
struct TotalNames {
    valid: &'static str,
    covered: &'static str,
}

const LINES: TotalNames = TotalNames {
    valid: "LF",
    covered: "LH",
};
const BRANCHES: TotalNames = TotalNames {
    valid: "BRF",
    covered: "BRH",
};

impl Totals {
    /// The stated count, or `None` when the file states neither total.
    fn count(&self, names: TotalNames) -> Result<Option<Count>, String> {
        match (self.valid, self.covered) {
            (None, None) => Ok(None),
            (Some(valid), Some(covered)) if covered <= valid => Ok(Some(Count { covered, valid })),
            (Some(valid), Some(covered)) => Err(format!(
                "{} is {covered}, above {} {valid}",
                names.covered, names.valid
            )),
            (Some(_), None) => Err(format!("{} without {}", names.valid, names.covered)),
            (None, Some(_)) => Err(format!("{} without {}", names.covered, names.valid)),
        }
    }
}

/// The records of one file, from `SF` to `end_of_record`.
#[derive(Debug)]
struct FileRecords<'a> {
    path: &'a str,
    seen_lines: BTreeSet<u64>,
    lines: Count,
    branches: Count,
    line_totals: Totals,
    branch_totals: Totals,
}

impl<'a> FileRecords<'a> {
    fn new(path: &'a str) -> Self {
        Self {
            path,
            seen_lines: BTreeSet::new(),
            lines: Count::default(),
            branches: Count::default(),
            line_totals: Totals::default(),
            branch_totals: Totals::default(),
        }
    }

    /// Read one record between `SF` and `end_of_record`.
    fn read(&mut self, key: &str, value: &str) -> Result<(), String> {
        match key {
            "DA" => self.line(value),
            "BRDA" => self.branch(value),
            "LF" => state(&mut self.line_totals.valid, key, value),
            "LH" => state(&mut self.line_totals.covered, key, value),
            "BRF" => state(&mut self.branch_totals.valid, key, value),
            "BRH" => state(&mut self.branch_totals.covered, key, value),
            // Functions, conditions and the source version are no figure here.
            "VER" | "FN" | "FNDA" | "FNF" | "FNH" | "FNL" | "FNA" | "MCDC" | "MCF" | "MCH" => {
                Ok(())
            }
            _ => Err(format!("{key:?} is no lcov record")),
        }
    }

    /// `DA:<line>,<hits>[,<checksum>]`
    fn line(&mut self, value: &str) -> Result<(), String> {
        let mut parts = value.splitn(3, ',');
        let line = line_number(parts.next())?;
        let hits = number(parts.next().unwrap_or_default())?;
        if !self.seen_lines.insert(line) {
            return Err(format!("line {line} of {} is listed twice", self.path));
        }
        self.lines.valid += 1;
        self.lines.covered += u64::from(hits > 0);
        Ok(())
    }

    /// `BRDA:<line>,<block>,<branch>,<hits>`, with `-` for a line that never
    /// ran. The branch can be text with a comma in it.
    fn branch(&mut self, value: &str) -> Result<(), String> {
        let (branch, hits) = value.rsplit_once(',').unwrap_or_default();
        let mut parts = branch.splitn(3, ',');
        line_number(parts.next())?;
        if parts.count() != 2 {
            return Err(format!(
                "BRDA:{value} is not <line>,<block>,<branch>,<hits>"
            ));
        }
        let is_covered = hits != "-" && number(hits)? > 0;
        self.branches.valid += 1;
        self.branches.covered += u64::from(is_covered);
        Ok(())
    }

    /// The figures of the file, and its line totals when they differ and the
    /// difference is kept.
    fn close(self, is_llvm_cov: bool) -> Result<(ListedFile, Option<Count>), String> {
        let stated = self.branch_totals.count(BRANCHES)?;
        if let Some(stated) = stated
            && stated != self.branches
        {
            return Err(difference(BRANCHES, stated, "branches", self.branches));
        }
        let says_no_branch = stated.is_some_and(|stated| stated.valid == 0);

        let stated = self.line_totals.count(LINES)?;
        let kept = stated.filter(|stated| *stated != self.lines);
        if let Some(stated) = kept {
            let is_contradiction = (stated.valid == 0) != (self.lines.valid == 0);
            if !is_llvm_cov || is_contradiction {
                return Err(difference(LINES, stated, "lines", self.lines));
            }
        }
        let file = ListedFile {
            path: self.path.to_owned(),
            lines: self.lines,
            branches: self.branches,
            says_no_branch,
        };
        Ok((file, kept))
    }
}

fn difference(names: TotalNames, stated: Count, what: &str, listed: Count) -> String {
    format!(
        "{}:{} and {}:{} disagree with the records, which list {} {what} of which {} covered — \
         a part of the report is missing",
        names.valid, stated.valid, names.covered, stated.covered, listed.valid, listed.covered
    )
}

/// A whole number in plain digits.
fn number(text: &str) -> Result<u64, String> {
    Some(text)
        .filter(|text| text.bytes().all(|byte| byte.is_ascii_digit()))
        .and_then(|text| text.parse().ok())
        .ok_or_else(|| format!("{text:?} is no whole number"))
}

fn line_number(text: Option<&str>) -> Result<u64, String> {
    match number(text.unwrap_or_default())? {
        0 => Err("line 0 is no line".to_owned()),
        line => Ok(line),
    }
}

fn state(total: &mut Option<u64>, key: &str, value: &str) -> Result<(), String> {
    if total.replace(number(value)?).is_some() {
        return Err(format!("{key} is stated twice for one file"));
    }
    Ok(())
}

/// The sum of the line totals of the files, once one of them differs.
#[derive(Debug, Default)]
struct LineTotals {
    sum: Count,
    has_difference: bool,
}

impl LineTotals {
    /// Add the totals of a file: `kept` where they differ, else its `lines`.
    fn add(&mut self, lines: Count, kept: Option<Count>) -> Result<(), String> {
        let file = kept.unwrap_or(lines);
        let sum = |total: u64, more: u64| {
            total
                .checked_add(more)
                .filter(|sum| *sum <= MAX_TOTAL)
                .ok_or_else(|| "the line totals are too large to keep".to_owned())
        };
        self.sum = Count {
            covered: sum(self.sum.covered, file.covered)?,
            valid: sum(self.sum.valid, file.valid)?,
        };
        self.has_difference |= kept.is_some();
        Ok(())
    }

    fn stated(self) -> Option<StatedTotals> {
        self.has_difference.then_some(StatedTotals {
            lines: Some(self.sum),
            branches: None,
        })
    }
}

/// Parse an lcov tracefile that `tool` wrote. The line totals of `llvm-cov` may
/// differ from the listed lines; every other difference is refused.
///
/// # Errors
///
/// Refuses, with the line number, a record that is no lcov record or outside a
/// file, a file that is not closed or named twice, a repeated line, a count that
/// is no whole number and a total that disagrees with the records; and a report
/// that is empty, too large, names no file or lists no line.
#[implements(
    "FR-290-AC-4",
    "FR-290-AC-5",
    "FR-290-AC-7",
    "FR-290-AC-8",
    "FR-290-AC-9",
    "FR-290-AC-10"
)]
pub fn parse_lcov(raw: &str, tool: &str) -> Result<CoverageResult, EvidenceError> {
    check_size(ADAPTER, raw)?;
    let is_llvm_cov = tool.to_ascii_lowercase().contains(LLVM_COV);
    let mut files = Vec::new();
    let mut paths = BTreeSet::new();
    let mut totals = LineTotals::default();
    let mut open: Option<FileRecords<'_>> = None;

    for (index, line) in raw.lines().enumerate() {
        let number = index.saturating_add(1);
        let at = |reason: String| refuse(format!("line {number}: {reason}"));
        let line = line.trim_end();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line == "end_of_record" {
            let Some(file) = open.take() else {
                return Err(at("end_of_record without a file".to_owned()));
            };
            let path = file.path;
            let (file, kept) = file
                .close(is_llvm_cov)
                .map_err(|reason| at(format!("{path}: {reason}")))?;
            totals.add(file.lines, kept).map_err(at)?;
            files.push(file);
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            return Err(at(format!("{line:?} is no lcov record")));
        };
        match (key, &mut open) {
            ("SF" | "TN", Some(file)) => {
                return Err(at(format!("{} has no end_of_record", file.path)));
            }
            ("TN", None) => {}
            ("SF", None) => {
                if value.is_empty() {
                    return Err(at("SF names no file".to_owned()));
                }
                if !paths.insert(value) {
                    return Err(at(format!(
                        "{value} has a second record — merge the reports with `lcov --add-tracefile` first"
                    )));
                }
                open = Some(FileRecords::new(value));
            }
            (_, Some(file)) => file.read(key, value).map_err(at)?,
            (_, None) => return Err(at(format!("{key:?} is outside a file"))),
        }
    }
    if let Some(file) = open {
        return Err(refuse(format!(
            "{} has no end_of_record — the report was cut",
            file.path
        )));
    }
    CoverageResult::new(ADAPTER, files, false, totals.stated())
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

    use super::{MAX_TOTAL, parse_lcov};
    use crate::types::{Branches, Count, StatedTotals};

    /// A real report and the tool that wrote it.
    macro_rules! sample {
        ($name:literal, $tool:literal) => {
            (
                include_str!(concat!("../../tests/fixtures/lcov-", $name, ".info")),
                $tool,
            )
        };
    }
    type Sample = (&'static str, &'static str);
    type Listed<'a> = &'a [(&'a str, Count, Branches)];
    const VITEST_V8: Sample = sample!("vitest-v8", "vitest 5.1.2");
    const VITEST_ISTANBUL: Sample = sample!("vitest-istanbul", "vitest 5.1.2");
    const PY_BRANCH: Sample = sample!("coverage-py-branch", "coverage.py 7.18.0");
    const PY_NO_BRANCH: Sample = sample!("coverage-py-nobranch", "coverage.py 7.18.0");
    const LLVM_BRANCH: Sample = sample!("llvm-cov-branch", "llvm-cov 23.1.1");
    const LLVM_STABLE: Sample = sample!("llvm-cov-stable", "llvm-cov 23.1.1");
    const LLVM_CLOSURES: Sample = sample!("llvm-cov-closures", "llvm-cov 23.1.1");
    const LLVM_GENERIC: Sample = sample!("llvm-cov-generic", "llvm-cov 23.1.1");

    const fn count(covered: u64, valid: u64) -> Count {
        Count { covered, valid }
    }

    const fn measured(covered: u64, valid: u64) -> Branches {
        Branches::Measured(count(covered, valid))
    }

    fn refusal(raw: &str, tool: &str) -> String {
        parse_lcov(raw, tool)
            .expect_err("the report must be refused")
            .to_string()
    }

    #[trace("FR-290-AC-1", "FR-290-AC-3", "FR-290-AC-4", "FR-290-AC-5")]
    #[test]
    fn a_real_report_gives_the_counts_of_each_file() {
        use Branches::NotMeasured;
        let typescript: &[(&str, Count, Branches)] = &[
            ("src/calc.ts", count(6, 9), measured(4, 9)),
            ("src/flat.ts", count(1, 1), measured(0, 0)),
        ];
        let python = |calc| {
            [
                ("src/dosing/__init__.py", count(0, 0), NotMeasured),
                ("src/dosing/calc.py", count(12, 15), calc),
                ("src/dosing/flat.py", count(3, 3), NotMeasured),
                ("tests/test_calc.py", count(9, 9), NotMeasured),
            ]
        };
        let rust = |branches| [("/work/rs/lib.rs", count(10, 12), branches)];
        let cases: [(Sample, Listed<'_>); 6] = [
            (VITEST_V8, typescript),
            (VITEST_ISTANBUL, typescript),
            (PY_BRANCH, &python(measured(4, 6))),
            (PY_NO_BRANCH, &python(NotMeasured)),
            (LLVM_BRANCH, &rust(measured(3, 6))),
            (LLVM_STABLE, &rust(NotMeasured)),
        ];
        for ((raw, tool), expected) in cases {
            let result = parse_lcov(raw, tool).unwrap();
            let files: Vec<(&str, Count, Branches)> = result
                .files
                .iter()
                .map(|file| (file.path.as_str(), file.lines, file.branches))
                .collect();
            assert_eq!(files, expected, "{tool}");
            assert_eq!(result.stated_totals, None, "{tool}");
        }
    }

    #[trace("FR-290-AC-7", "FR-290-AC-8")]
    #[test]
    fn a_line_total_may_differ_for_llvm_cov_alone() {
        for ((raw, tool), lines, stated) in [
            (LLVM_CLOSURES, count(12, 15), count(15, 19)),
            (LLVM_GENERIC, count(8, 8), count(6, 8)),
        ] {
            let result = parse_lcov(raw, tool).unwrap();
            assert_eq!(result.files[0].lines, lines);
            let totals = StatedTotals {
                lines: Some(stated),
                branches: None,
            };
            assert_eq!(result.stated_totals, Some(totals));
            assert!(parse_lcov(raw, "cargo-llvm-cov 0.6.21").is_ok());
            let message = refusal(raw, "lcov 2.3.1");
            assert!(message.contains("disagree with the records"), "{message}");
        }
    }

    /// Files whose totals agree are part of the stated sum too.
    #[trace("FR-290-AC-7")]
    #[test]
    fn the_stated_total_is_the_sum_of_all_files() {
        let raw = "SF:a\nDA:1,1\nLF:3\nLH:2\nend_of_record\n\
                   SF:b\nDA:1,0\nLF:1\nLH:0\nend_of_record\n\
                   SF:c\nDA:1,1\nend_of_record\n";
        let result = parse_lcov(raw, "llvm-cov 23.1.1").unwrap();
        assert_eq!(result.stated_totals.unwrap().lines, Some(count(3, 5)));

        let large = |total: u64| {
            format!("SF:a\nDA:1,1\nLF:{total}\nLH:1\nend_of_record\nSF:b\nDA:1,1\nend_of_record\n")
        };
        assert!(parse_lcov(&large(MAX_TOTAL - 1), "llvm-cov 23.1.1").is_ok());
        for total in [MAX_TOTAL, u64::MAX] {
            let message = refusal(&large(total), "llvm-cov 23.1.1");
            assert!(message.contains("too large"), "{message}");
        }
    }

    /// The three uncovered lines of a file lost: 12 of 12 would read as full.
    #[trace("FR-290-AC-8")]
    #[test]
    fn a_report_that_lost_its_uncovered_lines_is_refused() {
        let (raw, tool) = PY_BRANCH;
        let lost: String = raw
            .split_inclusive('\n')
            .filter(|line| !(line.starts_with("DA:") && line.ends_with(",0\n")))
            .collect();
        assert_eq!(raw.lines().count() - lost.lines().count(), 3);
        let message = refusal(&lost, tool);
        assert!(message.contains("src/dosing/calc.py: LF:15"), "{message}");
    }

    #[trace("FR-290-AC-8")]
    #[test]
    fn a_total_that_disagrees_with_the_records_is_refused() {
        const LINE: &str = "DA:1,1\nDA:2,0\n";
        const BRANCH: &str = "BRDA:1,0,0,1\nBRDA:1,0,1,-\n";
        let (llvm, other) = ("llvm-cov 23.1.1", "lcov 2.3.1");
        let file = |records: &str| format!("SF:a\n{records}end_of_record\n");
        for tool in [llvm, other] {
            let agrees = file(&format!("{LINE}LF:2\nLH:1\n{BRANCH}BRF:2\nBRH:1\n"));
            let result = parse_lcov(&agrees, tool).unwrap();
            assert_eq!(result.stated_totals, None);
            assert_eq!(result.files[0].branches, measured(1, 2));
        }
        let cases: [(String, &[&str]); 13] = [
            (format!("{LINE}LF:3\nLH:1\n"), &[other]),
            (format!("{LINE}LF:2\nLH:2\n"), &[other]),
            (format!("{LINE}LF:2\nLH:3\n"), &[llvm, other]),
            (format!("{LINE}LF:0\nLH:0\n"), &[llvm, other]),
            (format!("{LINE}LF:2\n"), &[llvm, other]),
            (format!("{LINE}LH:1\n"), &[llvm, other]),
            ("LF:3\nLH:0\n".to_owned(), &[llvm, other]),
            (format!("{LINE}BRF:4\nBRH:0\n"), &[llvm, other]),
            (format!("{LINE}{BRANCH}BRF:0\nBRH:0\n"), &[llvm, other]),
            (format!("{LINE}{BRANCH}BRF:3\nBRH:1\n"), &[llvm, other]),
            (format!("{LINE}{BRANCH}BRF:2\nBRH:2\n"), &[llvm, other]),
            (format!("{LINE}{BRANCH}BRF:2\nBRH:3\n"), &[llvm, other]),
            (format!("{LINE}{BRANCH}BRF:2\n"), &[llvm, other]),
        ];
        for (records, tools) in cases {
            for tool in tools {
                let message = refusal(&file(&records), tool);
                assert!(message.contains(": a: "), "{records:?}: {message}");
            }
        }
    }

    #[trace("FR-290-AC-4", "FR-290-AC-5")]
    #[test]
    fn a_file_without_branches_is_nothing_of_nothing_only_when_it_says_so() {
        let files = "SF:a\nDA:1,1\nBRF:0\nBRH:0\nend_of_record\nSF:b\nDA:1,1\nend_of_record\n";
        let result = parse_lcov(files, "lcov 2.3.1").unwrap();
        for file in &result.files {
            assert_eq!(file.branches, Branches::NotMeasured, "{}", file.path);
        }
        let missed = format!("{files}SF:c\nDA:1,0\nBRDA:1,0,0,-\nBRDA:1,0,1,0\nend_of_record\n");
        let result = parse_lcov(&missed, "lcov 2.3.1").unwrap();
        let branches: Vec<Branches> = result.files.iter().map(|file| file.branches).collect();
        assert_eq!(
            branches,
            [measured(0, 0), Branches::NotMeasured, measured(0, 2)]
        );
    }

    #[trace("FR-290-AC-9", "FR-290-AC-10")]
    #[test]
    fn a_damaged_report_is_refused_with_the_line() {
        for (raw, reason) in [
            ("", "empty"),
            ("TN:\n", "names no file"),
            ("SF:a\nend_of_record\n", "lists no line"),
            ("SF:a\nDA:1,1\n", "a has no end_of_record"),
            ("SF:a\nDA:1,1\nSF:b\n", "line 3: a has no end_of_record"),
            ("SF:a\nDA:1,1\nTN:\n", "line 3: a has no end_of_record"),
            ("DA:1,1\n", "line 1: \"DA\" is outside a file"),
            ("end_of_record\n", "line 1: end_of_record without a file"),
            ("SF:\n", "line 1: SF names no file"),
            ("<coverage/>\n", "line 1: \"<coverage/>\" is no lcov"),
            ("SF:a\nDB:1,1\n", "line 2: \"DB\" is no lcov record"),
            ("SF:a\nend_of_rec\n", "line 2: \"end_of_rec\" is no lcov"),
            ("SF:a\nDA:1,1\nDA:1,0\n", "line 3: line 1 of a is listed"),
            ("SF:a\nDA:0,1\n", "line 2: line 0"),
            ("SF:a\nDA:1\n", "line 2: \"\" is no whole number"),
            ("SF:a\nDA:1,-1\n", "line 2: \"-1\" is no whole number"),
            ("SF:a\nDA:1,+1\n", "line 2: \"+1\" is no whole number"),
            ("SF:a\nDA:1,1.5\n", "line 2: \"1.5\" is no whole number"),
            ("SF:a\nDA:1, 1\n", "line 2: \" 1\" is no whole number"),
            ("SF:a\nDA:1,99999999999999999999\n", "is no whole number"),
            ("SF:a\nBRDA:1,0,1\n", "line 2: BRDA:1,0,1 is not"),
            ("SF:a\nBRDA:\n", "line 2: \"\" is no whole number"),
            ("SF:a\nBRDA:1,0,0,x\n", "line 2: \"x\" is no whole number"),
            ("SF:a\nLF:1\nLF:1\n", "line 3: LF is stated twice"),
            (
                "SF:a\nDA:1,1\nend_of_record\nTN:b\nSF:a\nDA:2,1\nend_of_record\n",
                "line 5: a has a second record",
            ),
        ] {
            let message = refusal(raw, "lcov 2.3.1");
            assert!(message.contains(reason), "{raw:?}: {message}");
        }
    }

    /// Only a cut after a whole file leaves a report that reads as complete.
    #[trace("FR-290-AC-10")]
    #[test]
    fn a_report_cut_inside_a_file_is_refused() {
        for (raw, tool) in [VITEST_V8, PY_BRANCH, LLVM_CLOSURES] {
            for (cut, _) in raw.char_indices() {
                let text = &raw[..cut];
                let is_after_a_file = text
                    .trim_end()
                    .trim_end_matches("TN:")
                    .trim_end_matches("TN")
                    .trim_end()
                    .ends_with("end_of_record");
                assert!(
                    is_after_a_file || parse_lcov(text, tool).is_err(),
                    "cut at byte {cut}"
                );
            }
        }
    }

    #[trace("FR-290-AC-1")]
    #[test]
    fn what_carries_no_figure_is_read_past() {
        let raw = "# merged\r\nTN:unit\r\nSF:a\r\nVER:1\r\nFN:1,3,f\r\nFNL:0,1,3\r\nFNA:0,1,f\r\n\
                   MCDC:1,2,t,1,0,a && b\r\nMCF:2\r\nMCH:1\r\nDA:1,2,c2f0\r\n\
                   BRDA:1,e0,f(a, b),1\r\nend_of_record\r\n\r\n";
        let result = parse_lcov(raw, "lcov 2.3.1").unwrap();
        assert_eq!(result.files.len(), 1);
        assert_eq!(result.files[0].path, "a");
        assert_eq!(result.files[0].lines, count(1, 1));
        assert_eq!(result.files[0].branches, measured(1, 1));
    }
}
