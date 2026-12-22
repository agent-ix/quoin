// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Shared canonical semantic-version validation for evidence tool identities.

/// Whether `version` is a canonical, exact semantic version.
#[must_use]
pub fn is_canonical_semver(version: &str) -> bool {
    semver::Version::parse(version).is_ok_and(|parsed| parsed.to_string() == version)
}
