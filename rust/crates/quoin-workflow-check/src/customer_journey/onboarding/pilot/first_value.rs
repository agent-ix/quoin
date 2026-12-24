// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What counts as first value (IT-007): a client review, with a name and a date, of
//! exactly the files that were made from the client's repository.

use super::super::Repository;
use ix_trace_rs::implements;
use serde::Serialize;

/// The SHA-256 of what a client reviews. The report alone names no test and no
/// repository, so equal requirements give equal reports.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[expect(
    clippy::struct_field_names,
    reason = "each field is a digest, and the names are the members of the retained report"
)]
pub(super) struct Files {
    /// The output of `quire trace`, which names the test and its place.
    pub(super) trace_sha256: String,
    /// The report of Dossier.
    pub(super) report_sha256: String,
    /// The source file that was traced. A trace output need not name its content.
    pub(super) source_sha256: String,
}

/// What an attempt to record first value rests on.
#[derive(Clone, Copy, Debug)]
pub(super) enum Basis<'a> {
    /// The products are installed.
    Installation,
    /// These files were made from this repository.
    Report {
        repository: Repository,
        files: &'a Files,
    },
}

impl Basis<'_> {
    pub(super) const fn label(self) -> &'static str {
        match self {
            Self::Installation => "installation",
            Self::Report { repository, .. } => match repository {
                Repository::Sample => "report_of_our_sample",
                Repository::StandIn => "report_of_the_stand_in",
            },
        }
    }
}

/// A review as the client gives it.
#[derive(Clone, Debug)]
pub(super) struct Review {
    pub(super) reviewer: String,
    pub(super) date: String,
    pub(super) criterion: String,
    /// What the reviewer read.
    pub(super) files: Files,
    pub(super) accepts: bool,
}

/// Why first value stays pending.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Refusal {
    InstallationOnly,
    OwnSample,
    NoClientReview,
    ReviewerNotNamed,
    ReviewNotDated,
    CriterionNotNamed,
    OtherCriterion,
    OtherReport,
    RejectedByReviewer,
}

/// A recorded first value. Only [`record`] makes one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct FirstValue {
    reviewer: String,
    date: String,
    criterion: String,
    #[serde(flatten)]
    files: Files,
}

impl FirstValue {
    /// The date of the review.
    pub(super) fn date(&self) -> &str {
        &self.date
    }
}

/// The text, or `None` when it is missing or blank.
pub(super) fn stated(text: &str) -> Option<&str> {
    (!text.trim().is_empty()).then_some(text)
}

/// The date, or `None` when `text` is not a day of the calendar as `YYYY-MM-DD`. Such
/// texts sort by time.
pub(super) fn calendar_date(text: &str) -> Option<&str> {
    let is_shaped = text.len() == 10
        && text.bytes().enumerate().all(|(index, byte)| match index {
            4 | 7 => byte == b'-',
            _ => byte.is_ascii_digit(),
        });
    let mut parts = text.split('-');
    let (year, month, day) = (parts.next()?, parts.next()?, parts.next()?);
    let month = time::Month::try_from(month.parse::<u8>().ok()?).ok()?;
    let day = time::Date::from_calendar_date(year.parse().ok()?, month, day.parse().ok()?);
    (is_shaped && day.is_ok()).then_some(text)
}

/// Record first value for `criterion`, or say why it stays pending.
#[implements("IT-007-SC-01", "IT-007-SC-02", "IT-007-SC-03")]
pub(super) fn record(
    criterion: &str,
    basis: Basis<'_>,
    review: Option<&Review>,
) -> Result<FirstValue, Refusal> {
    let made = match basis {
        Basis::Installation => return Err(Refusal::InstallationOnly),
        Basis::Report {
            repository: Repository::Sample,
            ..
        } => return Err(Refusal::OwnSample),
        Basis::Report {
            repository: Repository::StandIn,
            files,
        } => files,
    };
    let review = review.ok_or(Refusal::NoClientReview)?;
    let reviewer = stated(&review.reviewer).ok_or(Refusal::ReviewerNotNamed)?;
    let date = calendar_date(&review.date).ok_or(Refusal::ReviewNotDated)?;
    let stated_criterion = stated(&review.criterion).ok_or(Refusal::CriterionNotNamed)?;
    if stated_criterion != criterion {
        return Err(Refusal::OtherCriterion);
    }
    if review.files != *made {
        return Err(Refusal::OtherReport);
    }
    if !review.accepts {
        return Err(Refusal::RejectedByReviewer);
    }
    Ok(FirstValue {
        reviewer: reviewer.to_owned(),
        date: date.to_owned(),
        criterion: stated_criterion.to_owned(),
        files: made.clone(),
    })
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
pub(super) mod tests {
    use super::*;
    use ix_trace_rs::trace;
    use serde_json::json;
    use std::sync::LazyLock;

    const CRITERION: &str = "FR-001-AC-1";
    static FILES: LazyLock<Files> = LazyLock::new(|| files("stand-in trace", "report"));

    fn files(trace: &str, report: &str) -> Files {
        Files {
            trace_sha256: trace.to_owned(),
            report_sha256: report.to_owned(),
            source_sha256: "stand-in source".to_owned(),
        }
    }

    fn review() -> Review {
        Review {
            reviewer: "Made-up Client Reviewer".to_owned(),
            date: "2026-12-07".to_owned(),
            criterion: CRITERION.to_owned(),
            files: FILES.clone(),
            accepts: true,
        }
    }

    fn report(repository: Repository) -> Basis<'static> {
        Basis::Report {
            repository,
            files: &FILES,
        }
    }

    /// A first value of a made-up review, for the tests of the decisions.
    pub(in super::super) fn accepted() -> FirstValue {
        record(CRITERION, report(Repository::StandIn), Some(&review())).unwrap()
    }

    #[trace("IT-007-SC-01")]
    #[test]
    fn an_installation_our_sample_and_an_unreviewed_report_are_refused_each_with_its_reason() {
        let review = review();
        for (basis, given, expected) in [
            (Basis::Installation, None, Refusal::InstallationOnly),
            (
                Basis::Installation,
                Some(&review),
                Refusal::InstallationOnly,
            ),
            (report(Repository::Sample), None, Refusal::OwnSample),
            (
                report(Repository::Sample),
                Some(&review),
                Refusal::OwnSample,
            ),
            (report(Repository::StandIn), None, Refusal::NoClientReview),
        ] {
            assert_eq!(record(CRITERION, basis, given), Err(expected), "{basis:?}");
        }
    }

    #[trace("IT-007-SC-02")]
    #[test]
    fn a_review_that_lacks_one_thing_is_refused_for_that_thing() {
        type Change = fn(&mut Review);
        let cases: [(Change, Refusal); 14] = [
            (|it| it.reviewer.clear(), Refusal::ReviewerNotNamed),
            (
                |it| it.reviewer = " \t".to_owned(),
                Refusal::ReviewerNotNamed,
            ),
            (|it| it.date.clear(), Refusal::ReviewNotDated),
            (|it| it.date = "  ".to_owned(), Refusal::ReviewNotDated),
            (
                |it| it.date = "2026-02-30".to_owned(),
                Refusal::ReviewNotDated,
            ),
            (
                |it| it.date = "2026-12-7".to_owned(),
                Refusal::ReviewNotDated,
            ),
            (
                |it| it.date = "+026-12-07".to_owned(),
                Refusal::ReviewNotDated,
            ),
            (
                |it| it.date = "2026-12-07T00:00".to_owned(),
                Refusal::ReviewNotDated,
            ),
            (|it| it.criterion.clear(), Refusal::CriterionNotNamed),
            (
                |it| it.criterion = "FR-001-AC-12".to_owned(),
                Refusal::OtherCriterion,
            ),
            // Our own sample: another test, and the same report.
            (
                |it| it.files = files("sample trace", "report"),
                Refusal::OtherReport,
            ),
            (
                |it| it.files = files("stand-in trace", "other"),
                Refusal::OtherReport,
            ),
            // The same trace output over a changed test body.
            (
                |it| it.files.source_sha256 = "earlier source".to_owned(),
                Refusal::OtherReport,
            ),
            (|it| it.accepts = false, Refusal::RejectedByReviewer),
        ];
        for (change, expected) in cases {
            let mut review = review();
            change(&mut review);
            let result = record(CRITERION, report(Repository::StandIn), Some(&review));
            assert_eq!(result, Err(expected), "{review:?}");
        }
    }

    #[trace("IT-007-SC-03")]
    #[test]
    fn a_named_and_dated_review_of_the_report_is_recorded_as_it_was_given() {
        assert_eq!(
            serde_json::to_value(accepted()).unwrap(),
            json!({
                "reviewer": "Made-up Client Reviewer",
                "date": "2026-12-07",
                "criterion": CRITERION,
                "trace_sha256": "stand-in trace",
                "report_sha256": "report",
                "source_sha256": "stand-in source",
            })
        );
    }
}
