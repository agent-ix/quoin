// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The in-process Stage 9 command boundary (quoin#521).
//!
//! Command families hand parsed requests to the one production runtime. This
//! preserves the core response/diagnostic taxonomy while eliminating the
//! Rust-to-Rust subprocess and its JSON reparse.

use quoin_compliance::runtime::dispatch;
use quoin_core::error::{CoreError, CoreErrorCode};
use quoin_core::protocol::Response;

pub(crate) use quoin_cli_support::core_runtime::{Failure, settings};

fn failed(operation: &str, error: &CoreError) -> String {
    format!("native runtime {operation} failed: {error}")
}

/// Invoke one command-shaped core operation through the governed runtime.
///
/// A dropped-declaration refusal (`QQ-1022`, FR-029) is not an operational
/// failure: it comes back as the payload-free refusal response, so the shell
/// exits `Refused` with the code and every dropped declaration on stderr and
/// nothing on stdout. Every caller already tests `outcome.carries_payload()`
/// before it reads a payload.
pub(crate) fn invoke(operation: &str, request: &serde_json::Value) -> Result<Response, String> {
    match invoke_typed(operation, request) {
        Err(error) if quoin_core::ops::quire::declarations_dropped(&error) => {
            Ok(Response::refusal(&error))
        }
        Err(error) => Err(failed(operation, &error)),
        Ok(response) => Ok(response),
    }
}

/// As [`invoke`], keeping the core's typed error so a caller can tell a
/// request the core rejected from a failure of the host.
pub(crate) fn invoke_typed(
    operation: &str,
    request: &serde_json::Value,
) -> Result<Response, CoreError> {
    dispatch(operation, request, &settings())
}

/// As [`invoke`], except that a refusal naming the pack (a `pack` context entry) is returned as a
/// payload-free response carrying the refusal's own status, so the shell exits
/// with it rather than with the generic command failure.
pub(crate) fn invoke_refusable(
    operation: &str,
    request: &serde_json::Value,
) -> Result<Response, String> {
    match dispatch(operation, request, &settings()) {
        Err(error)
            if error.code == CoreErrorCode::Refused && error.context.contains_key("pack") =>
        {
            Ok(Response::refusal(&error))
        }
        Err(error) => Err(failed(operation, &error)),
        Ok(response) => Ok(response),
    }
}

/// Invoke an operation that verifies approvals. A rejected allowed-signers file
/// (exit 2) and an unavailable verifier or a failing fact (exit 3) are returned
/// as payload-free responses so the shell exits with that status.
pub(crate) fn invoke_verifying(
    operation: &str,
    request: &serde_json::Value,
) -> Result<Response, String> {
    match dispatch(operation, request, &settings()) {
        Err(error)
            if matches!(
                error.context.get("refusal").map(String::as_str),
                Some(
                    "allowed-signers-invalid"
                        | "approval-verifier-unavailable"
                        | "discharge-facts-failed"
                )
            ) =>
        {
            Ok(Response::refusal(&error))
        }
        Err(error) => Err(failed(operation, &error)),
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
