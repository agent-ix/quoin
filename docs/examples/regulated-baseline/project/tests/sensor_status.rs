// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The source of the test that `sample-test-results.xml` reports. It is part of
//! the synthetic example and is not compiled.

use ix_trace_rs::trace;

#[trace("FR-001-AC-1")]
#[test]
fn matrix_shows_coverage() {
    let statuses = ["bound"];
    assert_eq!(statuses, ["bound"]);
}
