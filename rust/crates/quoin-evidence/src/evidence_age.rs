// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The maximum age a suite may declare for its evidence (FR-304).

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use serde::Deserialize;
use time::{Date, Month, PrimitiveDateTime, Time};

use crate::{EvidenceError, SuiteId, parse_timestamp};

/// The maximum ages the suite registry declares, and the time they are measured
/// against.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EvidenceAge {
    /// The reference time, as a canonical UTC timestamp.
    pub as_of: String,
    /// Suite → the number of days its evidence may be old.
    pub maximum_days: BTreeMap<SuiteId, u32>,
}

impl EvidenceAge {
    /// The maximum of `suite` when a run recorded at `timestamp` is older than it.
    ///
    /// A time that cannot be read cannot be shown to be within the maximum, so
    /// such a run is too old.
    #[must_use]
    #[implements("FR-304-AC-1", "FR-304-AC-2")]
    pub fn exceeded(&self, suite: &SuiteId, timestamp: &str) -> Option<u32> {
        let days = *self.maximum_days.get(suite)?;
        let is_within = instant(timestamp)
            .zip(instant(&self.as_of))
            .is_some_and(|(run, as_of)| as_of - run <= time::Duration::days(days.into()));
        (!is_within).then_some(days)
    }
}

fn instant(value: &str) -> Option<PrimitiveDateTime> {
    let (year, month, day, hour, minute, second, millis) = parse_timestamp(value)?;
    let date = Date::from_calendar_date(year.into(), Month::try_from(month).ok()?, day).ok()?;
    let time = Time::from_hms_milli(hour, minute, second, millis).ok()?;
    Some(PrimitiveDateTime::new(date, time))
}

/// The rows of the table in the section `## <heading>`, the header row first.
/// `None` when the document has no such section.
fn table(markdown: &str, heading: &str) -> Option<Vec<Vec<String>>> {
    let mut rows = None;
    let mut is_inside = false;
    let mut is_fenced = false;
    for line in markdown.lines().map(str::trim) {
        if line.starts_with("```") || line.starts_with("~~~") {
            is_fenced = !is_fenced;
        } else if is_fenced {
        } else if let Some(title) = line.strip_prefix("## ") {
            is_inside = title.trim() == heading;
            if is_inside {
                rows.get_or_insert_with(Vec::new);
            }
        } else if line.starts_with("# ") {
            is_inside = false;
        } else if is_inside && let (Some(rows), Some(row)) = (&mut rows, line.strip_prefix('|')) {
            let row = row.strip_suffix('|').unwrap_or(row);
            let cells: Vec<String> = row.split('|').map(|cell| cell.trim().to_owned()).collect();
            let is_rule = cells
                .iter()
                .all(|cell| !cell.is_empty() && cell.chars().all(|it| matches!(it, '-' | ':')));
            if !is_rule {
                rows.push(cells);
            }
        }
    }
    rows
}

/// The ids in the first column of the `## Suites` table of a suite registry,
/// without its header and rule rows.
pub(crate) fn listed_suites(registry: &str) -> BTreeSet<SuiteId> {
    table(registry, "Suites")
        .into_iter()
        .flatten()
        .skip(1)
        .filter_map(|row| row.into_iter().next())
        .map(SuiteId::new)
        .collect()
}

fn days(value: &str) -> Option<u32> {
    let (number, unit) = value.split_once(' ')?;
    let is_number = number.chars().all(|digit| digit.is_ascii_digit());
    if !is_number || !matches!(unit.trim(), "day" | "days") {
        return None;
    }
    number.parse().ok().filter(|days| *days > 0)
}

/// The maximum ages the `## Evidence Age` section of a suite registry declares.
/// Empty when it has no such section.
///
/// # Errors
///
/// [`EvidenceError::InvalidRecord`] when the section cannot be read, so that a
/// declared maximum is never dropped.
#[implements("FR-304-AC-3", "FR-304-AC-4")]
pub fn maximum_ages(registry: &str) -> Result<BTreeMap<SuiteId, u32>, EvidenceError> {
    let invalid = |detail: String| EvidenceError::invalid("Evidence Age", detail);
    let Some(rows) = table(registry, "Evidence Age") else {
        return Ok(BTreeMap::new());
    };
    let mut rows = rows.into_iter();
    if rows
        .next()
        .is_none_or(|header| header != ["Suite", "Maximum Age"])
    {
        return Err(invalid(
            "the section needs a table with the columns Suite and Maximum Age".to_owned(),
        ));
    }
    let declared = listed_suites(registry);
    let mut ages = BTreeMap::new();
    for row in rows {
        let [suite, age] = row.as_slice() else {
            return Err(invalid(format!(
                "a row needs two cells: {}",
                row.join(" | ")
            )));
        };
        if !declared.contains(&SuiteId::new(suite.as_str())) {
            return Err(invalid(format!("the Suites table does not list {suite}")));
        }
        let age = days(age).ok_or_else(|| {
            invalid(format!(
                "the maximum age of {suite} is {age:?}; write it as a positive number of days, such as 30 days"
            ))
        })?;
        if ages.insert(SuiteId::new(suite.as_str()), age).is_some() {
            return Err(invalid(format!("{suite} is listed twice")));
        }
    }
    Ok(ages)
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use super::{EvidenceAge, maximum_ages};
    use crate::SuiteId;
    use ix_trace_rs::trace;

    const SUITES: &str =
        "## Suites\n\n| ID | Name |\n|----|------|\n| SUITE-001 | Unit |\n| SUITE-002 | Two |\n";

    fn registry(section: &str) -> String {
        format!("{SUITES}\n## Evidence Age\n\n{section}")
    }

    #[trace("FR-304-AC-3")]
    #[test]
    fn a_registry_without_the_section_declares_no_maximum() {
        assert!(maximum_ages(SUITES).unwrap().is_empty());
        let fenced = format!("{SUITES}\n```\n## Evidence Age\n```\n");
        assert!(maximum_ages(&fenced).unwrap().is_empty());
    }

    #[trace("FR-304-AC-1", "FR-304-AC-3")]
    #[test]
    fn a_declared_maximum_is_read_for_the_suites_it_lists() {
        let ages = maximum_ages(&registry(
            "| Suite | Maximum Age |\n|---|---:|\n| SUITE-001 | 30 days |\n",
        ))
        .unwrap();
        assert_eq!(
            ages.into_iter().collect::<Vec<_>>(),
            [(SuiteId::new("SUITE-001"), 30)]
        );
    }

    #[trace("FR-304-AC-4")]
    #[test]
    fn a_section_that_cannot_be_read_is_refused_with_its_fault() {
        let header = "| Suite | Maximum Age |\n|---|---|\n";
        for (section, fault) in [
            ("Thirty days.\n".to_owned(), "columns Suite and Maximum Age"),
            (
                "| Suite | Age |\n|---|---|\n".to_owned(),
                "columns Suite and Maximum Age",
            ),
            (
                format!("{header}| SUITE-001 | 30 |\n"),
                "positive number of days",
            ),
            (
                format!("{header}| SUITE-001 | 0 days |\n"),
                "positive number of days",
            ),
            (
                format!("{header}| SUITE-001 | +3 days |\n"),
                "positive number of days",
            ),
            (
                format!("{header}| SUITE-009 | 3 days |\n"),
                "does not list SUITE-009",
            ),
            (
                format!("{header}| SUITE-001 | 3 days |\n| SUITE-001 | 4 days |\n"),
                "SUITE-001 is listed twice",
            ),
        ] {
            let error = maximum_ages(&registry(&section)).unwrap_err().to_string();
            assert!(error.contains(fault), "{section}: {error}");
        }
    }

    #[trace("FR-304-AC-1", "FR-304-AC-2")]
    #[test]
    fn a_run_is_too_old_only_past_the_maximum() {
        let suite = SuiteId::new("SUITE-001");
        let age = EvidenceAge {
            as_of: "2026-03-31T00:00:00.000Z".to_owned(),
            maximum_days: [(suite.clone(), 30)].into(),
        };
        assert_eq!(age.exceeded(&suite, "2026-03-01T00:00:00Z"), None);
        assert_eq!(age.exceeded(&suite, "2026-04-02T00:00:00Z"), None);
        assert_eq!(age.exceeded(&suite, "2026-02-28T23:59:59.999Z"), Some(30));
        assert_eq!(age.exceeded(&suite, "yesterday"), Some(30));
        assert_eq!(
            age.exceeded(&SuiteId::new("SUITE-002"), "2000-01-01T00:00:00Z"),
            None
        );
    }
}
