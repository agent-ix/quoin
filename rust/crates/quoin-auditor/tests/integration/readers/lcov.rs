// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! lcov: the lines and branches of each file are the `DA` and `BRDA` records,
//! or the tracefile is refused (FR-290-AC-3, AC-4, AC-5, AC-7, AC-8, AC-9,
//! AC-10).

use std::collections::BTreeMap;

use quoin_evidence::adapters::parse_lcov;
use quoin_evidence::types::Branches;

use super::choices::{Checked, Choices};

const NAMES: [&str; 4] = ["src/a.ts", "src/é.ts", "日本.rs", "src/with space.ts"];
const HITS: [u64; 4] = [0, 1, 7, u64::MAX];

struct File {
    name: &'static str,
    /// Line number and hit count.
    lines: Vec<(u64, u64)>,
    /// The hit count of each branch, `None` for `-`.
    branches: Vec<Option<u64>>,
    lf: Option<u64>,
    lh: Option<u64>,
    brf: Option<u64>,
    brh: Option<u64>,
}

impl File {
    fn valid(&self) -> u64 {
        u64::try_from(self.lines.len()).unwrap_or(u64::MAX)
    }

    fn covered(&self) -> u64 {
        u64::try_from(self.lines.iter().filter(|(_, hits)| *hits > 0).count()).unwrap_or(u64::MAX)
    }

    fn branch_counts(&self) -> (u64, u64) {
        let covered = self
            .branches
            .iter()
            .filter(|hits| hits.is_some_and(|hits| hits > 0));
        (
            u64::try_from(covered.count()).unwrap_or(u64::MAX),
            u64::try_from(self.branches.len()).unwrap_or(u64::MAX),
        )
    }

    fn render(&self, choices: &mut Choices, end: bool) -> Vec<String> {
        let mut out = vec!["TN:".to_owned(), format!("SF:{}", self.name)];
        if choices.one_in(3) {
            out.extend(["FN:1,main", "FNDA:1,main", "FNF:1", "FNH:1"].map(str::to_owned));
        }
        for (line, hits) in &self.lines {
            let checksum = if choices.one_in(4) { ",k7Sf+g==" } else { "" };
            out.push(format!("DA:{line},{hits}{checksum}"));
        }
        for (name, total) in [("LF", self.lf), ("LH", self.lh)] {
            out.extend(total.map(|total| format!("{name}:{total}")));
        }
        for (number, hits) in self.branches.iter().enumerate() {
            let line = self.lines.first().map_or(1, |first| first.0);
            let hits = hits.map_or_else(|| "-".to_owned(), |hits| hits.to_string());
            out.push(format!("BRDA:{line},0,{number},{hits}"));
        }
        for (name, total) in [("BRF", self.brf), ("BRH", self.brh)] {
            out.extend(total.map(|total| format!("{name}:{total}")));
        }
        if end {
            out.push("end_of_record".to_owned());
        }
        out
    }
}

type Listed = (String, (u64, u64), Option<(u64, u64)>);
type Read = (Vec<Listed>, Option<(u64, u64)>);

/// What the requirement gives for the files, `None` for a refusal.
fn expected(files: &[File], is_llvm_cov: bool) -> Option<Read> {
    if files.is_empty() || files.iter().all(|file| file.lines.is_empty()) {
        return None;
    }
    let measured = files.iter().any(|file| !file.branches.is_empty());
    let mut listed = BTreeMap::new();
    let (mut kept_sum, mut has_kept) = ((0_u64, 0_u64), false);
    for file in files {
        let (valid, covered) = (file.valid(), file.covered());
        match (file.brf, file.brh) {
            (None, None) => {}
            (Some(valid), Some(covered)) if (covered, valid) == file.branch_counts() => {}
            _ => return None,
        }
        let lines = match (file.lf, file.lh) {
            (None, None) => (covered, valid),
            (Some(lf), Some(lh)) if (lh, lf) == (covered, valid) => (covered, valid),
            (Some(lf), Some(lh)) => {
                // Only llvm-cov counts a line once for each function.
                if !is_llvm_cov || lh > lf || (lf == 0) != (valid == 0) {
                    return None;
                }
                has_kept = true;
                (lh, lf)
            }
            _ => return None,
        };
        kept_sum = (kept_sum.0 + lines.0, kept_sum.1 + lines.1);
        let branches = if !file.branches.is_empty() || (measured && file.brf == Some(0)) {
            Some(file.branch_counts())
        } else {
            None
        };
        if listed
            .insert(file.name.to_owned(), ((covered, valid), branches))
            .is_some()
        {
            return None;
        }
    }
    let read: Vec<Listed> = listed
        .into_iter()
        .map(|(name, (lines, branches))| (name, lines, branches))
        .collect();
    Some((read, has_kept.then_some(kept_sum)))
}

#[allow(clippy::too_many_lines, reason = "one document and what it says")]
pub(crate) fn check(bytes: &[u8]) -> Checked {
    let mut choices = Choices::new(bytes);
    let mut checked = Checked::default();
    let tool = choices.pick(&["lcov", "llvm-cov 23.1.1", "coverage.py 7.18.0"]);
    let is_llvm_cov = tool.starts_with("llvm-cov");
    let mut files = Vec::new();
    for name in NAMES.iter().copied().take(choices.below(5)) {
        let mut lines = Vec::new();
        for number in 0..choices.below(5) {
            let number = u64::try_from(number).unwrap_or(0);
            let line = if choices.one_in(6) {
                4_000_000_000 + number
            } else {
                1 + 3 * number
            };
            lines.push((line, choices.pick(&HITS)));
        }
        let branches: Vec<Option<u64>> = (0..choices.below(4))
            .map(|_| choices.pick(&[None, Some(0), Some(3), Some(u64::MAX)]))
            .collect();
        let mut file = File {
            name,
            lines,
            branches,
            lf: None,
            lh: None,
            brf: None,
            brh: None,
        };
        if choices.one_in(2) {
            (file.lf, file.lh) = (Some(file.valid()), Some(file.covered()));
        }
        if choices.one_in(2) {
            let (covered, valid) = file.branch_counts();
            (file.brf, file.brh) = (Some(valid), Some(covered));
        }
        files.push(file);
    }
    let mut must_refuse = false;
    let mut text_fault = 0;
    if let Some(first) = files.first_mut() {
        match choices.below(16) {
            8 => {
                // The line totals say something else than the records.
                (first.lf, first.lh) = if choices.one_in(2) {
                    (Some(first.valid() + 1), Some(first.covered()))
                } else {
                    (Some(first.valid()), Some(first.covered().saturating_sub(1)))
                };
                checked.has("line totals differ");
            }
            9 => {
                let (covered, valid) = first.branch_counts();
                (first.brf, first.brh) = (Some(valid + 1), Some(covered));
                checked.has("branch total differs");
                must_refuse = true;
            }
            10 => {
                if choices.one_in(2) {
                    (first.lf, first.lh) = (Some(first.valid()), None);
                } else {
                    (first.lf, first.lh) = (None, Some(first.covered()));
                }
                checked.has("one total of a pair");
                must_refuse = true;
            }
            11 => {
                checked.has("repeated SF");
                text_fault = 11;
                must_refuse = true;
            }
            12 if !first.lines.is_empty() => {
                checked.has("repeated line");
                text_fault = 12;
                must_refuse = true;
            }
            13 => {
                checked.has("unknown record");
                text_fault = 13 + choices.below(5);
                must_refuse = true;
            }
            14 => {
                checked.has("no end_of_record");
                text_fault = 18;
                must_refuse = true;
            }
            _ => {}
        }
    }
    let want = if must_refuse {
        None
    } else {
        expected(&files, is_llvm_cov)
    };
    must_refuse |= want.is_none();
    if want.as_ref().is_some_and(|(_, kept)| kept.is_some()) {
        checked.has("llvm-cov line totals kept");
    }
    let mut lines: Vec<String> = Vec::new();
    let count = files.len();
    for (number, file) in files.iter().enumerate() {
        let is_last = number + 1 == count;
        let end = !(text_fault == 18 && is_last);
        lines.extend(file.render(&mut choices, end));
        if text_fault == 11 && number == 0 {
            lines.extend(file.render(&mut choices, true));
        }
        if text_fault == 12 && number == 0 {
            let last_line = lines.iter().rposition(|line| line.starts_with("DA:"));
            if let Some(at) = last_line {
                let again = lines[at].clone();
                lines.insert(at, again);
            }
        }
        if text_fault >= 13 && text_fault < 18 && number == 0 {
            let junk = ["XX:1", "DA:1,1", "DA:1,-1", "DA:1,1.5", "DA:0,1"][text_fault - 13];
            // `DA:1,1` outside a file follows the end of the first one.
            let at = if text_fault == 14 {
                lines.len()
            } else {
                lines.len() - 1
            };
            lines.insert(at, junk.to_owned());
        }
    }
    if choices.one_in(5) && !lines.is_empty() {
        lines.insert(0, "# a comment".to_owned());
    }
    let eol = if choices.one_in(6) { "\r\n" } else { "\n" };
    let mut text = lines.join(eol);
    text.push_str(eol);
    if choices.one_in(12) {
        text = String::new();
        must_refuse = true;
    }
    let read = parse_lcov(&text, tool).map_err(|error| error.to_string());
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
            assert_eq!(totals.branches, None, "lcov states no branch total");
            totals.lines.map(|count| (count.covered, count.valid))
        });
        (files, stated.flatten())
    });
    checked.compare(&text, &read, if must_refuse { None } else { want.as_ref() });
    checked
}
