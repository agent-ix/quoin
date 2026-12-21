// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The in-process Stage 9 command boundary (quoin#521).
//!
//! Command families hand parsed requests to the one production runtime. This
//! preserves the core response/diagnostic taxonomy while eliminating the
//! Rust-to-Rust subprocess and its JSON reparse.

use ix_trace_rs::implements;
use quoin_core::error::{CoreError, CoreErrorCode};
use quoin_core::protocol::Response;
use quoin_core::runtime::{RuntimeSettings, dispatch};

use crate::invocation;

/// Derive host runtime settings from the current invocation and environment.
#[implements("FR-004-AC-2", "FR-004-AC-4")]
#[must_use]
pub fn settings() -> RuntimeSettings {
    // An explicit root remains a developer override. Release binaries instead
    // materialize their compiled contract under IX_HOME; `CARGO_MANIFEST_DIR`
    // points at a build checkout and is invalid after installation (#527).
    let semantic_root = std::env::var_os("QUOIN_SEMANTIC_ROOT").map(std::path::PathBuf::from);
    let ix_home = invocation::current().config_root().cloned().or_else(|| {
        std::env::var_os("IX_CONFIG_ROOT")
            .filter(|value| !value.is_empty())
            .map(std::path::PathBuf::from)
    });
    RuntimeSettings {
        ix_home,
        semantic_root,
    }
}

/// Format a dispatch failure for the command shell.
#[must_use]
pub fn format_dispatch_error(operation: &str, error: &CoreError) -> String {
    format!("native runtime {operation} failed: {error}")
}

fn dropped_declarations_response(error: &CoreError) -> Option<Response> {
    quoin_core::ops::quire::declarations_dropped(error).then(|| Response::refusal(error))
}

/// Settle an operation after its runtime dispatches the request.
///
/// A dropped-declaration error (`QQ-1022`, FR-029) becomes a payload-free
/// refusal with the code and every dropped declaration in its diagnostic.
///
/// # Errors
///
/// Returns the formatted message for other dispatch failures.
#[implements("FR-029-AC-18")]
pub fn settle_dispatch(
    operation: &str,
    result: Result<Response, CoreError>,
) -> Result<Response, String> {
    result.or_else(|error| {
        dropped_declarations_response(&error)
            .ok_or_else(|| format_dispatch_error(operation, &error))
    })
}

/// Invoke a core operation through the retained runtime.
pub(crate) fn invoke(operation: &str, request: &serde_json::Value) -> Result<Response, String> {
    settle_dispatch(operation, dispatch(operation, request, &settings()))
}

/// Why a command path that holds the engine's typed error stopped.
///
/// A path that turns every failure into a string loses the one distinction the
/// shell needs: a dropped declaration (`QQ-1022`, FR-029) is a refusal, exit
/// `Refused`, not an operational failure, exit 1.
pub enum Failure {
    /// An operational failure, stated as a message.
    Message(String),
    /// A refusal to return as the command's own answer.
    Refused(Response),
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Self::Message(message)
    }
}

impl Failure {
    /// Classify an engine error raised by `operation`.
    #[must_use]
    pub fn from_quire(error: &quoin_quire::Error, operation: &'static str) -> Self {
        let envelope = quoin_core::ops::quire::map_error(error, operation);
        dropped_declarations_response(&envelope)
            .map_or_else(|| Self::Message(error.to_string()), Self::Refused)
    }

    /// The command's result for a failure that ends it here.
    ///
    /// # Errors
    ///
    /// Returns the message of a host failure.
    pub fn settle(self) -> Result<Response, String> {
        match self {
            Self::Message(message) => Err(message),
            Self::Refused(response) => Ok(response),
        }
    }
}

/// Invoke an operation whose repository refusal is the command's own status.
pub(crate) fn invoke_declining(
    operation: &str,
    request: &serde_json::Value,
) -> Result<Response, String> {
    match dispatch(operation, request, &settings()) {
        Err(error) if error.code == CoreErrorCode::Refused => Ok(Response::refusal(&error)),
        Err(error) => Err(format_dispatch_error(operation, &error)),
        Ok(response) => Ok(response),
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, reason = "test assertions report failures")]
mod tests {
    use super::invoke;

    /// Trace: quoin#521
    #[test]
    fn tc_521_core_operations_run_in_process_without_the_protocol_executable() {
        let response = invoke("core.ping", &serde_json::json!({}))
            .expect("the embedded runtime answers without a quoin-core process on PATH");
        assert!(response.outcome.carries_payload());
        assert!(response.payload.get("core_version").is_some());
    }
}
