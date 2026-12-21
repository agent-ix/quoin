// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
#![forbid(unsafe_code)]
#![warn(missing_docs)]
//! Which shipped releases contain a vulnerable component (FR-261).
//!
//! Each release tag's commit carries the release evidence snapshot that was
//! committed with the release (FR-166, FR-167; engineering-assurance FR-051).
//! The snapshot's SOUP rows name every component and version the release
//! shipped. This crate reads those rows from git at each tag, never from the
//! work tree, and answers per release whether a component the query names is
//! in it at an affected version.
//!
//! Whether a release is a signed release is Engineering Assurance's answer
//! (`release-verify`), supplied as data. A release with no `released` result
//! is still answered, and says that its signature was not checked.
//!
//! Nothing here decides whether a release is exploitable, writes a VEX
//! statement or starts a reporting clock: the result is a record those steps
//! can cite.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use ix_trace_rs::implements;
use quoin_dossier::release_snapshot::ReleaseSnapshot;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The result schema and its major version.
pub const SCHEMA: &str = "quoin.affected-releases/v1";

/// The snapshot protocol a release commit's snapshot carries (FR-167).
pub const SNAPSHOT_PROTOCOL: &str = "quoin.release-snapshot/v1";

/// The largest snapshot read, in bytes.
pub const MAX_SNAPSHOT_BYTES: usize = 16 * 1024 * 1024;

/// What one run asks about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Query {
    /// The advisory id, when the query came from an advisory.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub advisory: Option<String>,
    /// The advisory's aliases, such as CVE ids.
    pub aliases: Vec<String>,
    /// One entry per affected package.
    pub packages: Vec<AffectedPackage>,
}

/// One package and the versions of it that are affected.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AffectedPackage {
    /// The package as a purl without version, qualifiers or subpath.
    pub purl: String,
    /// Exact affected versions.
    pub versions: Vec<String>,
    /// Version ranges, evaluated in order.
    pub ranges: Vec<Range>,
}

/// One OSV-style range: ordered `introduced`, `fixed` and `last_affected`
/// events of one range type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Range {
    /// `SEMVER` or `ECOSYSTEM` are evaluated; any other type is not.
    #[serde(rename = "type")]
    pub kind: String,
    /// The events, in the order given.
    pub events: Vec<Event>,
}

/// One range event; exactly one member is set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Event {
    /// The first affected version; `0` means every earlier version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub introduced: Option<String>,
    /// The first version no longer affected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixed: Option<String>,
    /// The last affected version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_affected: Option<String>,
    /// A limit, which this crate does not evaluate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<String>,
}

/// The engineering-assurance `release-verify` result for one tag, as data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verification {
    /// The tag the result is about.
    pub tag: String,
    /// `released` or `not_released`.
    pub status: String,
    /// The approver, for `released`.
    pub approver: Option<String>,
    /// The signing time and its source, for `released`.
    pub signed_at: Option<String>,
    /// The snapshot path the release record names, for `released`.
    pub snapshot_path: Option<String>,
}

/// What one run reads.
#[derive(Debug, Clone)]
pub struct Request<'a> {
    /// The checkout.
    pub repo: &'a Path,
    /// A `git tag --list` pattern selecting the release tags.
    pub tag_pattern: &'a str,
    /// The query.
    pub query: Query,
    /// Release-verify results, by tag.
    pub verifications: BTreeMap<String, Verification>,
    /// The instant the answer is given for, as the caller states it.
    pub as_of: &'a str,
    /// The repository identity, as `owner/name`.
    pub repository: Option<&'a str>,
}

/// The answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Answer {
    /// Always [`SCHEMA`].
    pub schema: &'static str,
    /// The repository, when given.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    /// The `--as-of` instant.
    pub as_of: String,
    /// The query answered.
    pub query: Query,
    /// One entry per release tag, in tag order.
    pub releases: Vec<ReleaseAnswer>,
    /// Counts of releases by state, and of affected releases whose signed
    /// release was verified.
    pub summary: Summary,
}

/// The state of one release.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// A queried package is in the release at an affected version.
    Affected,
    /// A queried package is in the release, at no affected version.
    NotAffected,
    /// No queried package is in the release's SOUP rows.
    NotPresent,
    /// The release has no readable snapshot, or a matching row's version or
    /// range could not be evaluated.
    Unknown,
}

/// The answer for one release.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReleaseAnswer {
    /// The tag.
    pub tag: String,
    /// The commit the tag peels to.
    pub commit: String,
    /// The snapshot path read, when one was found.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snapshot_path: Option<String>,
    /// The release-verify status: `released`, `not_released` or `not_checked`.
    pub verification: String,
    /// The approver from a `released` result.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approver: Option<String>,
    /// The state.
    pub state: State,
    /// The matching SOUP rows.
    pub components: Vec<Component>,
    /// Why the state is `unknown`, when it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// One matching SOUP row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Component {
    /// The row's purl as the snapshot states it.
    pub purl: String,
    /// The row's version.
    pub version: String,
    /// `affected`, `not_affected` or `unknown`.
    pub verdict: String,
}

/// Counts over the releases.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Summary {
    /// Releases at [`State::Affected`].
    pub affected: usize,
    /// Of those, the ones with a `released` verification.
    pub affected_verified: usize,
    /// Releases at [`State::NotAffected`].
    pub not_affected: usize,
    /// Releases at [`State::NotPresent`].
    pub not_present: usize,
    /// Releases at [`State::Unknown`].
    pub unknown: usize,
}

/// Why a run produced no answer.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum AffectedError {
    /// The query names no package.
    #[error("the query names no package")]
    EmptyQuery,
    /// An input could not be read or parsed.
    #[error("{0}")]
    BadInput(String),
    /// Git could not list the tags.
    #[error("git could not list the tags matching {0}")]
    Tags(String),
}

impl AffectedError {
    /// The stable diagnostic code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::EmptyQuery => "affected.empty_query",
            Self::BadInput(_) => "affected.bad_input",
            Self::Tags(_) => "affected.git_failed",
        }
    }
}

/// The query an OSV advisory states: its id, aliases and each `affected`
/// entry's package (its `purl`, or one built from `ecosystem` and `name`),
/// `versions` and `ranges`.
///
/// # Errors
///
/// [`AffectedError::BadInput`] when the text is not an OSV object with an
/// `id`, or an affected package names neither a purl nor a known ecosystem.
#[implements("FR-261")]
pub fn query_from_osv(text: &str) -> Result<Query, AffectedError> {
    let bad = |detail: &str| AffectedError::BadInput(format!("advisory: {detail}"));
    let value: Value = serde_json::from_str(text).map_err(|error| bad(&error.to_string()))?;
    let id = value
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("no id"))?;
    let aliases = value
        .get("aliases")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let mut packages = Vec::new();
    for entry in value
        .get("affected")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let package = entry
            .get("package")
            .ok_or_else(|| bad("affected entry without package"))?;
        let purl = package
            .get("purl")
            .and_then(Value::as_str)
            .map(base_purl)
            .or_else(|| {
                let ecosystem = package.get("ecosystem").and_then(Value::as_str)?;
                let name = package.get("name").and_then(Value::as_str)?;
                purl_for(ecosystem, name)
            })
            .ok_or_else(|| bad("a package names neither a purl nor a known ecosystem"))?;
        let versions = entry
            .get("versions")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let ranges = match entry.get("ranges") {
            Some(ranges) => serde_json::from_value::<Vec<Range>>(ranges.clone())
                .map_err(|error| bad(&error.to_string()))?,
            None => Vec::new(),
        };
        packages.push(AffectedPackage {
            purl,
            versions,
            ranges,
        });
    }
    Ok(Query {
        advisory: Some(id.to_owned()),
        aliases,
        packages,
    })
}

/// The purl type for an OSV ecosystem and the package name, or `None` for an
/// ecosystem this crate does not map.
#[must_use]
pub fn purl_for(ecosystem: &str, name: &str) -> Option<String> {
    let kind = match ecosystem {
        "crates.io" => "cargo",
        "npm" => "npm",
        "PyPI" => "pypi",
        "Go" => "golang",
        "Maven" => "maven",
        "NuGet" => "nuget",
        "RubyGems" => "gem",
        "Packagist" => "composer",
        "Pub" => "pub",
        "Hex" => "hex",
        _ => return None,
    };
    let name = if kind == "maven" {
        name.replacen(':', "/", 1)
    } else if kind == "pypi" {
        name.to_ascii_lowercase().replace('_', "-")
    } else {
        name.to_owned()
    };
    Some(format!("pkg:{kind}/{name}"))
}

/// A purl without its version, qualifiers and subpath, with its type in
/// lowercase.
#[must_use]
#[implements("FR-261")]
pub fn base_purl(purl: &str) -> String {
    let purl = purl.split(['#', '?']).next().unwrap_or(purl);
    let purl = match purl.rsplit_once('@') {
        Some((head, _)) if head.contains('/') => head,
        _ => purl,
    };
    match purl
        .strip_prefix("pkg:")
        .and_then(|rest| rest.split_once('/'))
    {
        Some((kind, rest)) => format!("pkg:{}/{rest}", kind.to_ascii_lowercase()),
        None => purl.to_owned(),
    }
}

/// Compare two versions: a leading `v` is dropped; the release part is split
/// on `.` and compared segment by segment, numerically where both segments
/// are numbers, missing segments counting as `0`; a pre-release (after `-`)
/// sorts before its release; build metadata (after `+`) is ignored.
#[must_use]
#[implements("FR-261")]
pub fn compare_versions(left: &str, right: &str) -> Ordering {
    let split = |version: &str| {
        let version = version.trim();
        let version = version.strip_prefix(['v', 'V']).unwrap_or(version);
        let version = version.split('+').next().unwrap_or(version);
        match version.split_once('-') {
            Some((core, pre)) => (core.to_owned(), Some(pre.to_owned())),
            None => (version.to_owned(), None),
        }
    };
    let (left_core, left_pre) = split(left);
    let (right_core, right_pre) = split(right);
    let core = compare_dotted(&left_core, &right_core);
    if core != Ordering::Equal {
        return core;
    }
    match (left_pre, right_pre) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(left), Some(right)) => compare_dotted(&left, &right),
    }
}

fn compare_dotted(left: &str, right: &str) -> Ordering {
    let left = left.split('.').collect::<Vec<_>>();
    let right = right.split('.').collect::<Vec<_>>();
    for index in 0..left.len().max(right.len()) {
        let a = left.get(index).copied().unwrap_or("0");
        let b = right.get(index).copied().unwrap_or("0");
        let order = match (a.parse::<u64>(), b.parse::<u64>()) {
            (Ok(a), Ok(b)) => a.cmp(&b),
            (Ok(_), Err(_)) => Ordering::Less,
            (Err(_), Ok(_)) => Ordering::Greater,
            (Err(_), Err(_)) => a.cmp(b),
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    Ordering::Equal
}

/// Whether `version` is affected by `package`: `Some(true)` when it is listed
/// or inside an evaluated range, `Some(false)` when every range was
/// evaluated and none holds it, `None` when the version is `not stated` or a
/// range has a type or `limit` event this crate does not evaluate.
#[must_use]
#[implements("FR-261")]
pub fn version_affected(package: &AffectedPackage, version: &str) -> Option<bool> {
    if version.trim().is_empty() || version == "not stated" {
        return None;
    }
    if package.versions.iter().any(|listed| listed == version) {
        return Some(true);
    }
    let mut unevaluated = false;
    for range in &package.ranges {
        if !matches!(range.kind.as_str(), "SEMVER" | "ECOSYSTEM")
            || range.events.iter().any(|event| event.limit.is_some())
        {
            unevaluated = true;
            continue;
        }
        if in_range(range, version) {
            return Some(true);
        }
    }
    (!unevaluated).then_some(false)
}

fn in_range(range: &Range, version: &str) -> bool {
    let mut points = range
        .events
        .iter()
        .filter_map(|event| {
            event
                .introduced
                .as_deref()
                .map(|at| (at, 0))
                .or_else(|| event.fixed.as_deref().map(|at| (at, 1)))
                .or_else(|| event.last_affected.as_deref().map(|at| (at, 2)))
        })
        .collect::<Vec<_>>();
    points.sort_by(|(a, _), (b, _)| match (*a, *b) {
        ("0", "0") => Ordering::Equal,
        ("0", _) => Ordering::Less,
        (_, "0") => Ordering::Greater,
        (a, b) => compare_versions(a, b),
    });
    let mut affected = false;
    for (at, kind) in points {
        match kind {
            0 if at == "0" || compare_versions(version, at) != Ordering::Less => affected = true,
            1 if compare_versions(version, at) != Ordering::Less => affected = false,
            2 if compare_versions(version, at) == Ordering::Greater => affected = false,
            _ => {}
        }
    }
    affected
}

/// The `release-verify` results in `text`: one JSON result or an array of
/// them, each with a `status` of `released` or `not_released` and a `tag`.
///
/// # Errors
///
/// [`AffectedError::BadInput`] for anything else.
#[implements("FR-261")]
pub fn verifications_from(text: &str) -> Result<Vec<Verification>, AffectedError> {
    let bad = |detail: &str| AffectedError::BadInput(format!("release-verify: {detail}"));
    let value: Value = serde_json::from_str(text).map_err(|error| bad(&error.to_string()))?;
    let items = match value {
        Value::Array(items) => items,
        other => vec![other],
    };
    items
        .iter()
        .map(|item| {
            let text = |key: &str| item.get(key).and_then(Value::as_str).map(str::to_owned);
            let status = text("status").ok_or_else(|| bad("a result has no status"))?;
            if status != "released" && status != "not_released" {
                return Err(bad(
                    "a result's status is neither released nor not_released",
                ));
            }
            Ok(Verification {
                tag: text("tag").ok_or_else(|| bad("a result has no tag"))?,
                approver: text("approver"),
                signed_at: text("signed_at"),
                snapshot_path: item
                    .get("release")
                    .and_then(|release| release.get("snapshot_path"))
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                status,
            })
        })
        .collect()
}

/// Answer the query for every release tag matching the pattern.
///
/// # Errors
///
/// [`AffectedError::EmptyQuery`] when the query names no package and
/// [`AffectedError::Tags`] when git cannot list the tags.
#[implements("FR-261")]
pub fn answer(request: &Request<'_>) -> Result<Answer, AffectedError> {
    if request.query.packages.is_empty() {
        return Err(AffectedError::EmptyQuery);
    }
    let pattern = if request.tag_pattern.starts_with('-') {
        return Err(AffectedError::Tags(request.tag_pattern.to_owned()));
    } else {
        request.tag_pattern
    };
    let listing = quoin_store::trusted_git::read(request.repo, &["tag", "--list", pattern])
        .ok_or_else(|| AffectedError::Tags(pattern.to_owned()))?;
    let tags = String::from_utf8_lossy(&listing)
        .lines()
        .map(str::trim)
        .filter(|tag| !tag.is_empty())
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let mut releases = Vec::new();
    let mut summary = Summary::default();
    for tag in tags {
        let release = answer_release(request, &tag);
        match release.state {
            State::Affected => {
                summary.affected += 1;
                if release.verification == "released" {
                    summary.affected_verified += 1;
                }
            }
            State::NotAffected => summary.not_affected += 1,
            State::NotPresent => summary.not_present += 1,
            State::Unknown => summary.unknown += 1,
        }
        releases.push(release);
    }
    Ok(Answer {
        schema: SCHEMA,
        repository: request.repository.map(str::to_owned),
        as_of: request.as_of.to_owned(),
        query: request.query.clone(),
        releases,
        summary,
    })
}

fn answer_release(request: &Request<'_>, tag: &str) -> ReleaseAnswer {
    let verification = request.verifications.get(tag);
    let commit = quoin_store::trusted_git::read(
        request.repo,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("refs/tags/{tag}^{{commit}}"),
        ],
    )
    .map(|bytes| String::from_utf8_lossy(&bytes).trim().to_owned())
    .unwrap_or_default();
    let mut release = ReleaseAnswer {
        tag: tag.to_owned(),
        commit: commit.clone(),
        snapshot_path: None,
        verification: verification.map_or_else(|| "not_checked".to_owned(), |v| v.status.clone()),
        approver: verification
            .filter(|v| v.status == "released")
            .and_then(|v| v.approver.clone()),
        state: State::Unknown,
        components: Vec::new(),
        detail: None,
    };
    if commit.is_empty() {
        release.detail = Some("the tag does not resolve to a commit".to_owned());
        return release;
    }
    let found = match verification
        .filter(|v| v.status == "released")
        .and_then(|v| v.snapshot_path.clone())
    {
        Some(path) => read_snapshot(request.repo, &commit, &path).map(|snapshot| (path, snapshot)),
        None => find_snapshot(request.repo, &commit),
    };
    let Some((path, snapshot)) = found else {
        release.detail = Some("no release snapshot was found in the release commit".to_owned());
        return release;
    };
    release.snapshot_path = Some(path);
    let mut any_affected = false;
    let mut any_unknown = false;
    for row in &snapshot.soup.rows {
        let base = base_purl(&row.purl);
        for package in &request.query.packages {
            if base != package.purl {
                continue;
            }
            let verdict = version_affected(package, &row.version);
            any_affected |= verdict == Some(true);
            any_unknown |= verdict.is_none();
            release.components.push(Component {
                purl: row.purl.clone(),
                version: row.version.clone(),
                verdict: match verdict {
                    Some(true) => "affected",
                    Some(false) => "not_affected",
                    None => "unknown",
                }
                .to_owned(),
            });
        }
    }
    release.state = if any_affected {
        State::Affected
    } else if any_unknown {
        release.detail = Some(
            "a matching component's version is not stated or its range type is not evaluated"
                .to_owned(),
        );
        State::Unknown
    } else if release.components.is_empty() {
        State::NotPresent
    } else {
        State::NotAffected
    };
    release
}

fn read_snapshot(repo: &Path, commit: &str, path: &str) -> Option<ReleaseSnapshot> {
    let bytes = quoin_store::trusted_git::read(repo, &["show", &format!("{commit}:{path}")])?;
    if bytes.len() > MAX_SNAPSHOT_BYTES {
        return None;
    }
    ReleaseSnapshot::parse(&bytes)
        .ok()
        .filter(|snapshot| snapshot.protocol == SNAPSHOT_PROTOCOL)
}

/// The first file, in path order, that the release commit adds over its
/// first parent and that parses as a release snapshot.
fn find_snapshot(repo: &Path, commit: &str) -> Option<(String, ReleaseSnapshot)> {
    let listing = quoin_store::trusted_git::read(
        repo,
        &[
            "diff-tree",
            "--no-commit-id",
            "-r",
            "-z",
            "--name-only",
            "--diff-filter=A",
            commit,
        ],
    )?;
    let mut paths = listing
        .split(|byte| *byte == 0)
        .filter_map(|entry| std::str::from_utf8(entry).ok())
        .filter(|path| {
            Path::new(path)
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
        })
        .map(str::to_owned)
        .collect::<Vec<_>>();
    paths.sort();
    paths
        .into_iter()
        .find_map(|path| read_snapshot(repo, commit, &path).map(|snapshot| (path, snapshot)))
}

/// The answer as Markdown for a person.
#[must_use]
#[implements("FR-261")]
pub fn render_markdown(answer: &Answer) -> String {
    let mut out = String::from("# Affected releases\n\n");
    let named = answer
        .query
        .advisory
        .iter()
        .chain(answer.query.aliases.iter())
        .map(|id| escape(id))
        .collect::<Vec<_>>();
    if !named.is_empty() {
        let _ = writeln!(out, "Advisory: {}\n", named.join(", "));
    }
    let packages = answer
        .query
        .packages
        .iter()
        .map(|package| escape(&package.purl))
        .collect::<Vec<_>>();
    let _ = writeln!(
        out,
        "Packages: {}. As of {}. Read from each release commit's release snapshot.\n",
        packages.join(", "),
        escape(&answer.as_of)
    );
    let summary = &answer.summary;
    let _ = writeln!(
        out,
        "{} affected ({} with a verified signed release), {} not affected, {} without the package, {} unknown.\n",
        summary.affected,
        summary.affected_verified,
        summary.not_affected,
        summary.not_present,
        summary.unknown
    );
    if answer.releases.is_empty() {
        let _ = writeln!(out, "No release tag matches.");
        return out;
    }
    let _ = writeln!(
        out,
        "| Release | State | Components | Signed release | Snapshot |"
    );
    let _ = writeln!(out, "|---|---|---|---|---|");
    for release in &answer.releases {
        let components = if release.components.is_empty() {
            "-".to_owned()
        } else {
            release
                .components
                .iter()
                .map(|c| format!("{}@{} ({})", base_purl(&c.purl), c.version, c.verdict))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let state = match (&release.state, &release.detail) {
            (State::Unknown, Some(detail)) => format!("unknown: {detail}"),
            (state, _) => serde_json::to_value(state)
                .ok()
                .and_then(|value| value.as_str().map(str::to_owned))
                .unwrap_or_default(),
        };
        let signed = match &release.approver {
            Some(approver) => format!("{} by {approver}", release.verification),
            None => release.verification.clone(),
        };
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} |",
            escape(&release.tag),
            escape(&state),
            escape(&components),
            escape(&signed),
            escape(release.snapshot_path.as_deref().unwrap_or("-"))
        );
    }
    out
}

/// One inline escape: control characters become spaces and Markdown
/// punctuation is backslash-escaped.
#[must_use]
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_control() {
            out.push(' ');
        } else if matches!(
            c,
            '\\' | '|'
                | '`'
                | '<'
                | '>'
                | '['
                | ']'
                | '('
                | ')'
                | '!'
                | '*'
                | '_'
                | '~'
                | '#'
                | '&'
        ) {
            out.push('\\');
            out.push(c);
        } else {
            out.push(c);
        }
    }
    out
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
    use std::cmp::Ordering;

    use ix_trace_rs::trace;

    use super::{
        AffectedPackage, Event, Range, base_purl, compare_versions, purl_for, query_from_osv,
        version_affected,
    };

    fn range(events: &[(&str, &str)]) -> Range {
        Range {
            kind: "SEMVER".to_owned(),
            events: events
                .iter()
                .map(|(kind, at)| {
                    let at = Some((*at).to_owned());
                    match *kind {
                        "introduced" => Event {
                            introduced: at,
                            ..Event::default()
                        },
                        "fixed" => Event {
                            fixed: at,
                            ..Event::default()
                        },
                        _ => Event {
                            last_affected: at,
                            ..Event::default()
                        },
                    }
                })
                .collect(),
        }
    }

    #[test]
    #[trace("FR-261-AC-2")]
    fn versions_compare_numerically_with_pre_releases_first() {
        assert_eq!(compare_versions("1.10.0", "1.9.9"), Ordering::Greater);
        assert_eq!(compare_versions("v1.2", "1.2.0"), Ordering::Equal);
        assert_eq!(compare_versions("1.2.0-rc.1", "1.2.0"), Ordering::Less);
        assert_eq!(compare_versions("1.2.0+build", "1.2.0"), Ordering::Equal);
    }

    #[test]
    #[trace("FR-261-AC-2")]
    fn ranges_follow_introduced_fixed_and_last_affected() {
        let package = AffectedPackage {
            purl: "pkg:cargo/widget".to_owned(),
            versions: vec!["0.9.1".to_owned()],
            ranges: vec![
                range(&[("introduced", "1.0.0"), ("fixed", "1.4.3")]),
                range(&[("introduced", "2.0.0"), ("last_affected", "2.1.0")]),
            ],
        };
        assert_eq!(version_affected(&package, "0.9.1"), Some(true));
        assert_eq!(version_affected(&package, "0.9.0"), Some(false));
        assert_eq!(version_affected(&package, "1.0.0"), Some(true));
        assert_eq!(version_affected(&package, "1.4.2"), Some(true));
        assert_eq!(version_affected(&package, "1.4.3"), Some(false));
        assert_eq!(version_affected(&package, "2.1.0"), Some(true));
        assert_eq!(version_affected(&package, "2.1.1"), Some(false));
        assert_eq!(version_affected(&package, "not stated"), None);
        let git = AffectedPackage {
            ranges: vec![Range {
                kind: "GIT".to_owned(),
                events: Vec::new(),
            }],
            ..package
        };
        assert_eq!(version_affected(&git, "3.0.0"), None);
    }

    #[test]
    #[trace("FR-261-AC-1")]
    fn purls_compare_without_version_qualifiers_or_subpath() {
        assert_eq!(base_purl("pkg:Cargo/widget@1.2.3"), "pkg:cargo/widget");
        assert_eq!(
            base_purl("pkg:npm/%40scope/widget@1.0.0?arch=x#lib"),
            "pkg:npm/%40scope/widget"
        );
        assert_eq!(purl_for("crates.io", "widget").unwrap(), "pkg:cargo/widget");
        assert_eq!(
            purl_for("Maven", "org.example:widget").unwrap(),
            "pkg:maven/org.example/widget"
        );
        assert!(purl_for("Unknown", "widget").is_none());
    }

    #[test]
    #[trace("FR-261-AC-1")]
    fn an_osv_advisory_becomes_a_query() {
        let query = query_from_osv(
            r#"{"id":"EXAMPLE-2026-0001","aliases":["CVE-2026-0001"],
               "affected":[{"package":{"ecosystem":"crates.io","name":"widget"},
                 "ranges":[{"type":"SEMVER","events":[{"introduced":"0"},{"fixed":"1.4.3"}]}]}]}"#,
        )
        .unwrap();
        assert_eq!(query.advisory.as_deref(), Some("EXAMPLE-2026-0001"));
        assert_eq!(query.aliases, ["CVE-2026-0001"]);
        assert_eq!(query.packages[0].purl, "pkg:cargo/widget");
        assert_eq!(version_affected(&query.packages[0], "1.4.2"), Some(true));
        assert!(query_from_osv("{}").is_err());
    }
}
