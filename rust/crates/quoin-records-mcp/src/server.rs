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

#[cfg(all(test, target_os = "linux"))]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use super::{GetInput, ListInput, OpenInput, RecordMcpServer};
    use crate::storage::RecordStorage;
    use ix_trace_rs::trace;
    use rmcp::handler::server::wrapper::Parameters;
    use std::sync::Arc;

    const RECORD: &str = r#"{"schema_version":2,"record_type":"change_assurance","record_id":"tool-record","revision":1,"subject":{"repository":"agent-ix/quoin","base_revision":"abc123","scope":["src/evidence"]},"source_connections":[{"source_id":"FR-063","kind":"requirement","revision":"1","path":"spec/functional/FR-063-change-assurance-record-integrity.md"}],"impact_snapshot":{"identity":"impact-1","revision":"1","completeness":"complete","truncated":false,"gaps":[]},"definition":{"requirements":[{"id":"FR-063","statement":"record it","source_ids":["FR-063"]}],"preservation_constraints":[],"proof_obligations":[{"proof_id":"proof-1","statement":"tests pass","obligation_ids":["FR-063-AC-1"],"evidence_kind":"Unit","command":{"argv":["cargo","test"],"working_directory":"."},"tool_identity":"cargo","configuration_ref":"config/test.toml"}],"unknowns":[]},"review_workflow":{"run_id":"run-1","decision_event_kind":"change_assurance.review_decided","signed_approval":{"required":false,"signature_kinds":[],"approvers":[]}}}"#;

    #[tokio::test]
    #[trace("FR-274-AC-2", "FR-274-AC-5", "FR-274-AC-6")]
    async fn plat_2369_each_tool_executes_without_approval_or_closure() {
        let temp = tempfile::tempdir().expect("temp dir");
        let server = RecordMcpServer::new(Arc::new(RecordStorage::new(
            temp.path().to_path_buf(),
            temp.path().to_path_buf(),
        )));
        assert_eq!(
            server
                .get_record(Parameters(GetInput {
                    record_id: "tool-record".to_owned(),
                    revision: 1
                }))
                .await
                .is_error,
            Some(true)
        );
        assert_eq!(
            server
                .open_record(Parameters(OpenInput {
                    record_json: RECORD.to_owned()
                }))
                .await
                .is_error,
            Some(false)
        );
        assert_eq!(
            server
                .get_record(Parameters(GetInput {
                    record_id: "tool-record".to_owned(),
                    revision: 1
                }))
                .await
                .is_error,
            Some(false)
        );
        assert_eq!(
            server
                .list_needing_person(Parameters(ListInput { limit: Some(100) }))
                .await
                .is_error,
            Some(false)
        );
        let reopened = server
            .open_record(Parameters(OpenInput {
                record_json: RECORD.to_owned(),
            }))
            .await;
        assert_eq!(reopened.is_error, Some(false));
        let response = &reopened.content[0];
        assert!(format!("{response:?}").contains("already_retained"));
    }

    #[tokio::test]
    #[trace("FR-274-AC-6")]
    async fn signature_required_tool_intake_preserves_existing_flow_history() {
        let temp = tempfile::tempdir().expect("temp dir");
        let server = RecordMcpServer::new(Arc::new(RecordStorage::new(
            temp.path().to_path_buf(),
            temp.path().to_path_buf(),
        )));
        let required = RECORD
            .replace("\"required\":false", "\"required\":true")
            .replace("\"signature_kinds\":[]", "\"signature_kinds\":[\"ssh\"]");
        let path = temp.path().join("run-1.json");
        std::fs::write(&path, br#"{"run_id":"run-1","events":[]}"#).expect("seed flow history");
        let before = std::fs::read(&path).expect("read flow history");
        let result = server
            .open_record(Parameters(OpenInput {
                record_json: required,
            }))
            .await;
        assert_eq!(result.is_error, Some(false));
        assert_eq!(std::fs::read(path).expect("flow history remains"), before);
        let get = server
            .get_record(Parameters(GetInput {
                record_id: "tool-record".to_owned(),
                revision: 1,
            }))
            .await;
        assert_eq!(get.is_error, Some(false));
        assert!(format!("{:?}", get.content).contains("signed_approval_required"));
        assert!(format!("{:?}", get.content).contains("pending"));
        let list = server
            .list_needing_person(Parameters(ListInput { limit: Some(10) }))
            .await;
        assert_eq!(list.is_error, Some(false));
        assert!(format!("{:?}", list.content).contains("decision_status"));
        assert!(format!("{:?}", list.content).contains("pending"));
    }

    #[tokio::test]
    #[trace("FR-274-AC-8")]
    async fn plat_2748_a_pending_or_rejected_review_is_listed_without_a_signed_approval() {
        let temp = tempfile::tempdir().expect("temp dir");
        let server = RecordMcpServer::new(Arc::new(RecordStorage::new(
            temp.path().to_path_buf(),
            temp.path().to_path_buf(),
        )));
        let opened = server
            .open_record(Parameters(OpenInput {
                record_json: RECORD.to_owned(),
            }))
            .await;
        assert_eq!(opened.is_error, Some(false));
        let listed = || async {
            let list = server
                .list_needing_person(Parameters(ListInput { limit: Some(10) }))
                .await;
            assert_eq!(list.is_error, Some(false));
            format!("{:?}", list.content)
        };
        let pending = listed().await;
        assert!(pending.contains("tool-record"), "{pending}");
        assert!(pending.contains("pending"), "{pending}");

        std::fs::write(
            temp.path().join("run-1.json"),
            r#"{"run_id":"run-1","events":[{"id":"event-1","ts":"2026-08-31T00:00:00.000Z","sequence":1,"actor":{"id":"reviewer-1","kind":"human"},"kind":"change_assurance.review_decided","payload":{"schema_version":2,"record_id":"tool-record","revision":1,"decision":"rejected"}}]}"#,
        )
        .expect("write rejected decision history");
        let rejected = listed().await;
        assert!(rejected.contains("tool-record"), "{rejected}");
        assert!(rejected.contains("rejected"), "{rejected}");
    }
}

#[tool_router]
impl RecordMcpServer {
    #[tool(
        name = "get_change_assurance_record",
        description = "Read one exact immutable change-assurance record revision and its retained digest."
    )]
    async fn get_record(&self, Parameters(input): Parameters<GetInput>) -> CallToolResult {
        let storage = Arc::clone(&self.storage);
        let result =
            tokio::task::spawn_blocking(move || storage.get(&input.record_id, input.revision))
                .await;
        match result {
            Ok(Ok(Some(view))) => CallToolResult::success(vec![ContentBlock::text(view.record)]),
            Ok(Ok(None)) => {
                CallToolResult::error(vec![ContentBlock::text("record revision not found")])
            }
            _ => CallToolResult::error(vec![ContentBlock::text(
                "record could not be read or validated",
            )]),
        }
    }

    #[tool(
        name = "list_records_needing_person",
        description = "List bounded record summaries that still need a person, with matching decision and workflow status."
    )]
    async fn list_needing_person(
        &self,
        Parameters(input): Parameters<ListInput>,
    ) -> CallToolResult {
        let limit = input.limit.unwrap_or(100).min(100);
        let storage = Arc::clone(&self.storage);
        let result = tokio::task::spawn_blocking(move || storage.needing_person(limit)).await;
        match result {
            Ok(Ok(scan)) => {
                let items: Vec<_> = scan
                    .records
                    .into_iter()
                    .map(|view| {
                        serde_json::json!({
                            "decision_status": view.decision_status,
                            "record": view.record,
                        })
                    })
                    .collect();
                CallToolResult::success(vec![ContentBlock::text(
                    serde_json::json!({
                        "records":items,
                        "scan":{"entries_scanned":scan.entries_scanned,"truncated":scan.truncated,"depth_limited":scan.depth_limited}
                    })
                        .to_string(),
                )])
            }
            _ => CallToolResult::error(vec![ContentBlock::text("record listing is unavailable")]),
        }
    }

    #[tool(
        name = "open_change_assurance_record",
        description = "Retain a validated genesis change-assurance record. Existing record revisions are immutable; this tool cannot approve, sign, or close records."
    )]
    async fn open_record(&self, Parameters(input): Parameters<OpenInput>) -> CallToolResult {
        let storage = Arc::clone(&self.storage);
        let result = tokio::task::spawn_blocking(move || storage.open(&input.record_json)).await;
        match result {
            Ok(Ok(created)) => CallToolResult::success(vec![ContentBlock::text(serde_json::json!({"status":if created{"opened"}else{"already_retained"},"approval_performed":false,"signature_created":false,"record_closed":false}).to_string())]),
            _ => CallToolResult::error(vec![ContentBlock::text("record could not be opened under the change-assurance integrity rules")]),
        }
    }
}

#[allow(
    clippy::unused_async_trait_impl,
    reason = "rmcp generates a ServerHandler adapter for async tool futures"
)]
#[rmcp::tool_handler(router = Self::tool_router())]
impl rmcp::ServerHandler for RecordMcpServer {}
