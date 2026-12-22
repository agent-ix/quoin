// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! MCP tools over change-assurance records.

use std::sync::Arc;

use rmcp::{
    handler::server::wrapper::Parameters,
    model::{CallToolResult, ContentBlock},
    tool, tool_router,
};
use schemars::JsonSchema;
use serde::Deserialize;

use crate::storage::RecordStorage;

#[derive(Clone)]
pub(crate) struct RecordMcpServer {
    storage: Arc<RecordStorage>,
}
#[derive(Debug, Deserialize, JsonSchema)]
struct GetInput {
    record_id: String,
    revision: u64,
}
#[derive(Debug, Deserialize, JsonSchema)]
struct ListInput {
    limit: Option<usize>,
}
#[derive(Debug, Deserialize, JsonSchema)]
struct OpenInput {
    record_json: String,
}

impl RecordMcpServer {
    pub(crate) fn new(storage: Arc<RecordStorage>) -> Self {
        Self { storage }
    }
}

#[cfg(test)]
mod tests {
    use super::{GetInput, ListInput, OpenInput, RecordMcpServer};
    use crate::storage::RecordStorage;
    use rmcp::handler::server::wrapper::Parameters;
    use std::sync::Arc;

    const RECORD: &str = r#"{"schema_version":2,"record_type":"change_assurance","record_id":"tool-record","revision":1,"subject":{"repository":"agent-ix/quoin","base_revision":"abc123","scope":["src/evidence"]},"source_connections":[{"source_id":"FR-063","kind":"requirement","revision":"1","path":"spec/functional/FR-063-change-assurance-record-integrity.md"}],"impact_snapshot":{"identity":"impact-1","revision":"1","completeness":"complete","truncated":false,"gaps":[]},"definition":{"requirements":[{"id":"FR-063","statement":"record it","source_ids":["FR-063"]}],"preservation_constraints":[],"proof_obligations":[{"proof_id":"proof-1","statement":"tests pass","obligation_ids":["FR-063-AC-1"],"evidence_kind":"Unit","command":{"argv":["cargo","test"],"working_directory":"."},"tool_identity":"cargo","configuration_ref":"config/test.toml"}],"unknowns":[]},"review_workflow":{"run_id":"run-1","decision_event_kind":"change_assurance.review_decided","signed_approval":{"required":false,"signature_kinds":[],"approvers":[]}}}"#;

    #[test]
    fn plat_2369_each_tool_executes_without_approval_or_closure() {
        let temp = tempfile::tempdir().expect("temp dir");
        let server = RecordMcpServer::new(Arc::new(RecordStorage::new(temp.path().to_path_buf())));
        assert_eq!(
            server
                .get_record(Parameters(GetInput {
                    record_id: "tool-record".to_owned(),
                    revision: 1
                }))
                .is_error,
            Some(true)
        );
        assert_eq!(
            server
                .open_record(Parameters(OpenInput {
                    record_json: RECORD.to_owned()
                }))
                .is_error,
            Some(false)
        );
        assert_eq!(
            server
                .get_record(Parameters(GetInput {
                    record_id: "tool-record".to_owned(),
                    revision: 1
                }))
                .is_error,
            Some(false)
        );
        assert_eq!(
            server
                .list_needing_person(Parameters(ListInput { limit: Some(100) }))
                .is_error,
            Some(false)
        );
        let reopened = server.open_record(Parameters(OpenInput {
            record_json: RECORD.to_owned(),
        }));
        assert_eq!(reopened.is_error, Some(false));
        let response = &reopened.content[0];
        assert!(format!("{response:?}").contains("already_retained"));
    }
}

#[tool_router(server_handler)]
impl RecordMcpServer {
    #[tool(
        name = "get_change_assurance_record",
        description = "Read one exact immutable change-assurance record revision and its retained digest."
    )]
    fn get_record(&self, Parameters(input): Parameters<GetInput>) -> CallToolResult {
        match self.storage.get(&input.record_id, input.revision) {
            Ok(Some(view)) => CallToolResult::success(vec![ContentBlock::text(view.record)]),
            Ok(None) => {
                CallToolResult::error(vec![ContentBlock::text("record revision not found")])
            }
            Err(_) => CallToolResult::error(vec![ContentBlock::text(
                "record could not be read or validated",
            )]),
        }
    }

    #[tool(
        name = "list_records_needing_person",
        description = "List records whose signed-approval policy or unresolved unknowns signal human work. This does not report workflow decision status."
    )]
    fn list_needing_person(&self, Parameters(input): Parameters<ListInput>) -> CallToolResult {
        let limit = input.limit.unwrap_or(100).min(100);
        match self.storage.needing_person(limit) {
            Ok(records) => {
                let items: Vec<_> = records.into_iter().map(|view| view.record).collect();
                CallToolResult::success(vec![ContentBlock::text(
                    serde_json::json!({"decision_status":"not_evaluated","records":items})
                        .to_string(),
                )])
            }
            Err(_) => {
                CallToolResult::error(vec![ContentBlock::text("record listing is unavailable")])
            }
        }
    }

    #[tool(
        name = "open_change_assurance_record",
        description = "Retain a validated genesis change-assurance record. Existing record revisions are immutable; this tool cannot approve, sign, or close records."
    )]
    fn open_record(&self, Parameters(input): Parameters<OpenInput>) -> CallToolResult {
        match self.storage.open(&input.record_json) {
            Ok(created) => CallToolResult::success(vec![ContentBlock::text(serde_json::json!({"status":if created{"opened"}else{"already_retained"},"approval_performed":false,"signature_created":false,"record_closed":false}).to_string())]),
            Err(_) => CallToolResult::error(vec![ContentBlock::text("record could not be opened under the change-assurance integrity rules")]),
        }
    }
}
