// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Repository configuration context shared by evidence readers (FR-027).

use std::path::Path;

use ix_trace_rs::implements;
use quoin_config::RuntimeContext;

use crate::invocation;

/// Resolve configuration precedence for the selected repository.
#[implements("FR-027-AC-10")]
#[must_use]
pub fn context_for_repo(repo: &Path) -> RuntimeContext {
    let invocation = invocation::current();
    let context = RuntimeContext::for_cwd(repo, invocation.no_project_config());
    invocation
        .config_root()
        .cloned()
        .map_or(context.clone(), |root| context.with_config_root(root))
}
