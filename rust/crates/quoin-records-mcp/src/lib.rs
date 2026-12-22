// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Remote, read-mostly MCP access to Quoin change-assurance records (PLAT-2369).
//!
//! The server exposes a validated record reader, a bounded query for records
//! whose policy requires a human signature, and genesis-only record intake.
//! It never writes decision events, signatures, approvals, or closure state.

#![forbid(unsafe_code)]

mod server;
mod storage;

use std::path::PathBuf;
use std::sync::Arc;

use std::net::SocketAddr;

use axum::Router;
use axum::http::{Request, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use ix_trace_rs::implements;
use mcp_oauth::{
    AccessTokenEntry, AuthCode, CapacityConfig, OAuthConfig, RefreshTokenEntry, StoreError,
    TokenStore, build_oauth_router_with_stores, create_default_stores,
};
use rmcp::transport::streamable_http_server::{
    StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
};
use serde_json::json;
use subtle::ConstantTimeEq;

use crate::server::RecordMcpServer;
use crate::storage::RecordStorage;

/// Configuration for the remote record MCP service.
#[derive(Clone)]
pub struct ServerConfig {
    /// The repository whose `spec/evidence` tree is served.
    pub repository: PathBuf,
    /// Directory containing retained ix-flow decision histories named `<run_id>.json`.
    pub flow_state_dir: PathBuf,
    /// The socket address. Remote deployments bind only to loopback behind a TLS proxy.
    pub bind_address: SocketAddr,
    /// The public HTTPS origin used by OAuth discovery. MCP resource identity is `/mcp`.
    pub public_url: String,
    /// A private directory for OAuth client, passkey, and token state.
    pub data_dir: PathBuf,
    /// OAuth's bootstrap client identifier.
    pub oauth_client_id: String,
    /// OAuth's bootstrap client secret.
    pub oauth_client_secret: String,
    /// One-time token used to enroll the first passkey.
    pub oauth_setup_token: String,
    /// Exact OAuth redirect URIs allowed for registered MCP clients.
    pub oauth_redirect_uris: Vec<String>,
    /// Read-only API key accepted behind the configured local TLS proxy.
    pub api_key: String,
    /// Whether this process is bound to loopback behind a proxy that overwrites
    /// `X-Forwarded-Proto` with the externally observed scheme.
    pub trust_loopback_tls_proxy: bool,
}

/// Errors returned while constructing or serving the MCP HTTP application.
#[derive(Debug, thiserror::Error)]
pub enum ServerError {
    /// The data directory is missing, insecure, or owned by another account.
    #[error("OAuth data directory is not private and owned by the service user: {0}")]
    InsecureDataDirectory(PathBuf),
    /// A required server setting is invalid.
    #[error("invalid MCP server configuration: {0}")]
    InvalidConfiguration(String),
    /// OAuth state could not be initialized.
    #[error("could not initialize OAuth state: {0}")]
    OAuth(String),
}

/// Build the record MCP server, OAuth routes, and protected Streamable HTTP endpoint.
///
/// The only MCP endpoint is `/mcp`; rmcp implements current Streamable HTTP
/// there and no legacy SSE route is installed. OAuth is served by mcp-oauth.
///
/// # Errors
///
/// Returns an error if the public origin, proxy boundary, credentials, or
/// private OAuth data directory is invalid.
#[implements("FR-274-AC-1", "FR-274-AC-3", "FR-274-AC-4")]
pub fn build_router(config: ServerConfig) -> Result<Router, ServerError> {
    validate_config(&config)?;
    storage::verify_private_directory(&config.data_dir)?;

    let oauth = build_oauth_config(&config)?;
    let (token_store, client_store, passkey_store) = create_default_stores(&oauth);
    build_router_with_stores(config, oauth, token_store, client_store, passkey_store)
}

fn build_oauth_config(config: &ServerConfig) -> Result<OAuthConfig, ServerError> {
    storage::verify_private_directory(&config.data_dir)?;
    let state_dir = oauth_resource_state_dir(config)?;
    match std::fs::create_dir(&state_dir) {
        Ok(()) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&state_dir, std::fs::Permissions::from_mode(0o700))
                    .map_err(|_| ServerError::InsecureDataDirectory(state_dir.clone()))?;
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(_) => return Err(ServerError::InsecureDataDirectory(state_dir)),
    }
    storage::verify_private_directory(&state_dir)?;
    let passkey_path = state_dir.join("passkeys.json");
    let origin = canonical_origin(&config.public_url)?;
    OAuthConfig::builder(
        origin,
        config.oauth_client_id.clone(),
        config.oauth_client_secret.clone(),
        "Quoin Records".to_owned(),
        passkey_path,
    )
    .setup_token(config.oauth_setup_token.clone())
    .allowed_redirect_uris(config.oauth_redirect_uris.clone())
    .capacity(CapacityConfig {
        max_registered_clients: Some(64),
        ..CapacityConfig::default()
    })
    .build()
    .map_err(|error| ServerError::OAuth(error.to_string()))
}

fn oauth_resource_state_dir(config: &ServerConfig) -> Result<PathBuf, ServerError> {
    let resource = format!("{}/mcp", canonical_origin(&config.public_url)?);
    let key = quoin_store::attachment::sha256_hex(resource.as_bytes());
    Ok(config.data_dir.join(format!("resource-{key}")))
}

fn build_router_with_stores<T, C, P>(
    config: ServerConfig,
    oauth: OAuthConfig,
    token_store: T,
    client_store: C,
    passkey_store: P,
) -> Result<Router, ServerError>
where
    T: TokenStore,
    C: mcp_oauth::ClientStore,
    P: mcp_oauth::PasskeyStore,
{
    validate_config(&config)?;
    storage::verify_private_directory(&config.data_dir)?;
    let resource_url = format!("{}/mcp", canonical_origin(&config.public_url)?);
    let token_store = ApiAwareTokenStore {
        inner: token_store,
        api_key: Arc::from(config.api_key.as_str()),
    };

    let storage = Arc::new(RecordStorage::new(config.repository, config.flow_state_dir));
    let mcp_service = StreamableHttpService::new(
        move || Ok(RecordMcpServer::new(Arc::clone(&storage))),
        LocalSessionManager::default().into(),
        StreamableHttpServerConfig::default()
            .with_sse_keep_alive(None)
            .with_legacy_session_mode(false)
            .with_json_response(true)
            .with_allowed_hosts([public_authority(&config.public_url)?]),
    );
    let protected_routes = Router::new().route_service("/mcp", mcp_service);
    let oauth_routes = build_oauth_router_with_stores(
        protected_routes,
        oauth,
        token_store,
        client_store,
        passkey_store,
    );
    let oauth_routes = oauth_routes.layer(middleware::from_fn_with_state(
        ApiKeyState {
            api_key: Arc::from(config.api_key),
            public_authority: Arc::from(public_authority(&config.public_url)?),
            trust_loopback_tls_proxy: config.trust_loopback_tls_proxy,
        },
        api_key_middleware,
    ));
    let resource = Arc::<str>::from(resource_url);
    Ok(oauth_routes.layer(middleware::from_fn(
        move |request: Request<axum::body::Body>, next: Next| {
            let resource = Arc::clone(&resource);
            async move { resource_binding_middleware(resource, request, next).await }
        },
    )))
}

/// Require OAuth authorization and token requests to name this exact MCP resource.
/// mcp-oauth currently ignores RFC 8707's `resource` parameter, so this boundary
/// validates it before its handlers can issue or exchange a token.
async fn resource_binding_middleware(
    resource: Arc<str>,
    request: Request<axum::body::Body>,
    next: Next,
) -> Response {
    let path = request.uri().path();
    if path == "/.well-known/oauth-protected-resource" {
        return axum::Json(json!({
            "resource":resource.as_ref(),
            "authorization_servers":[resource.trim_end_matches("/mcp")],
            "bearer_methods_supported":["header"]
        }))
        .into_response();
    }
    if path == "/authorize" {
        let matches = request.uri().query().is_some_and(|query| {
            let values: Vec<_> = url::form_urlencoded::parse(query.as_bytes())
                .filter(|(key, _)| key == "resource")
                .map(|(_, value)| value.into_owned())
                .collect();
            values.len() == 1
                && values
                    .first()
                    .is_some_and(|value| value == resource.as_ref())
        });
        if !matches {
            return (StatusCode::BAD_REQUEST, "exact resource parameter required").into_response();
        }
    } else if path == "/token" {
        let (parts, body) = request.into_parts();
        let Ok(bytes) = axum::body::to_bytes(body, 16_384).await else {
            return StatusCode::BAD_REQUEST.into_response();
        };
        let pairs: Vec<(String, String)> = url::form_urlencoded::parse(&bytes)
            .map(|(key, value)| (key.into_owned(), value.into_owned()))
            .collect();
        let resources: Vec<_> = pairs.iter().filter(|(key, _)| key == "resource").collect();
        if resources.len() != 1
            || resources
                .first()
                .is_none_or(|(_, value)| value != resource.as_ref())
        {
            return (StatusCode::BAD_REQUEST, "exact resource parameter required").into_response();
        }
        return next
            .run(Request::from_parts(parts, axum::body::Body::from(bytes)))
            .await;
    }
    next.run(request).await
}

/// Shared API-key adapter state.
#[derive(Clone)]
struct ApiKeyState {
    api_key: Arc<str>,
    public_authority: Arc<str>,
    trust_loopback_tls_proxy: bool,
}

struct ApiAwareTokenStore<T> {
    inner: T,
    api_key: Arc<str>,
}

impl<T: TokenStore> TokenStore for ApiAwareTokenStore<T> {
    async fn store_auth_code(&self, code: String, entry: AuthCode) -> Result<(), StoreError> {
        self.inner.store_auth_code(code, entry).await
    }

    async fn consume_auth_code(&self, code: &str) -> Result<Option<AuthCode>, StoreError> {
        self.inner.consume_auth_code(code).await
    }

    async fn store_access_token(
        &self,
        token: String,
        entry: AccessTokenEntry,
    ) -> Result<(), StoreError> {
        self.inner.store_access_token(token, entry).await
    }

    async fn get_access_token(&self, token: &str) -> Result<Option<AccessTokenEntry>, StoreError> {
        let matches = token.len() == self.api_key.len()
            && bool::from(token.as_bytes().ct_eq(self.api_key.as_bytes()));
        if matches {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |duration| duration.as_secs());
            return Ok(Some(AccessTokenEntry::new(
                "api-key-read-only".to_owned(),
                now,
                60,
                String::new(),
            )));
        }
        self.inner.get_access_token(token).await
    }

    async fn revoke_access_tokens_by_refresh(&self, refresh_token: &str) -> Result<(), StoreError> {
        self.inner
            .revoke_access_tokens_by_refresh(refresh_token)
            .await
    }

    async fn store_refresh_token(
        &self,
        token: String,
        entry: RefreshTokenEntry,
    ) -> Result<(), StoreError> {
        self.inner.store_refresh_token(token, entry).await
    }

    async fn get_refresh_token(
        &self,
        token: &str,
    ) -> Result<Option<RefreshTokenEntry>, StoreError> {
        self.inner.get_refresh_token(token).await
    }

    async fn consume_refresh_token(
        &self,
        token: &str,
    ) -> Result<Option<RefreshTokenEntry>, StoreError> {
        self.inner.consume_refresh_token(token).await
    }

    async fn cleanup_expired_tokens(&self, now: u64) -> Result<(), StoreError> {
        self.inner.cleanup_expired_tokens(now).await
    }
}

/// Admit API-key reads only after the trusted proxy confirms the canonical public host and TLS.
async fn api_key_middleware(
    axum::extract::State(state): axum::extract::State<ApiKeyState>,
    request: Request<axum::body::Body>,
    next: Next,
) -> Response {
    if request.uri().path() != "/mcp" {
        return next.run(request).await;
    }
    let supplied = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(bearer_token);
    let Some(supplied) = supplied else {
        return next.run(request).await;
    };
    let key_matches = supplied.len() == state.api_key.len()
        && bool::from(supplied.as_bytes().ct_eq(state.api_key.as_bytes()));
    if !key_matches {
        return next.run(request).await;
    }
    let host_matches = request
        .headers()
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.eq_ignore_ascii_case(&state.public_authority));
    let proxy_says_https = request
        .headers()
        .get("x-forwarded-proto")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.eq_ignore_ascii_case("https"));
    if !state.trust_loopback_tls_proxy || !proxy_says_https || !host_matches {
        return (
            StatusCode::FORBIDDEN,
            "API-key access requires the configured HTTPS proxy",
        )
            .into_response();
    }
    if request.method() == axum::http::Method::GET {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let (parts, body) = request.into_parts();
    let Ok(bytes) = axum::body::to_bytes(body, 1_048_576).await else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let messages: Vec<&serde_json::Value> = value
        .as_array()
        .map_or_else(|| vec![&value], |batch| batch.iter().collect());
    let denied = messages.iter().any(|message| {
        if message.get("method").and_then(serde_json::Value::as_str) != Some("tools/call") {
            return false;
        }
        !message
            .pointer("/params/name")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|name| {
                matches!(
                    name,
                    "get_change_assurance_record" | "list_records_needing_person"
                )
            })
    });
    if denied {
        return (StatusCode::FORBIDDEN, "API-key credentials are read-only").into_response();
    }
    let request = Request::from_parts(parts, axum::body::Body::from(bytes));
    next.run(request).await
}

fn validate_config(config: &ServerConfig) -> Result<(), ServerError> {
    let public = url::Url::parse(&config.public_url)
        .map_err(|error| ServerError::InvalidConfiguration(error.to_string()))?;
    if public.scheme() != "https" || public.host_str().is_none() || public.path() != "/" {
        return Err(ServerError::InvalidConfiguration(
            "public URL must be an HTTPS origin with no path".to_owned(),
        ));
    }
    if config.api_key.len() < 32 {
        return Err(ServerError::InvalidConfiguration(
            "API key must contain at least 32 bytes".to_owned(),
        ));
    }
    if !config.bind_address.ip().is_loopback() || !config.trust_loopback_tls_proxy {
        return Err(ServerError::InvalidConfiguration(
            "bind address must be loopback behind an explicitly trusted TLS proxy".to_owned(),
        ));
    }
    if config.oauth_redirect_uris.is_empty() {
        return Err(ServerError::InvalidConfiguration(
            "at least one OAuth redirect URI must be configured".to_owned(),
        ));
    }
    Ok(())
}

fn public_authority(public_url: &str) -> Result<String, ServerError> {
    let public = url::Url::parse(public_url)
        .map_err(|error| ServerError::InvalidConfiguration(error.to_string()))?;
    Ok(public.authority().to_owned())
}

fn canonical_origin(public_url: &str) -> Result<String, ServerError> {
    let public = url::Url::parse(public_url)
        .map_err(|error| ServerError::InvalidConfiguration(error.to_string()))?;
    Ok(public.origin().ascii_serialization())
}

fn bearer_token(value: &str) -> Option<&str> {
    if value.len() <= 7 {
        return None;
    }
    if value.get(..7)?.eq_ignore_ascii_case("bearer ") {
        value.get(7..)
    } else {
        None
    }
}

/// Return safe server metadata for deployment diagnostics.
#[must_use]
pub fn server_description() -> serde_json::Value {
    json!({
        "transport": "streamable-http",
        "mcp_endpoint": "/mcp",
        "legacy_sse_endpoint": false,
        "tools": ["get_change_assurance_record", "list_records_needing_person", "open_change_assurance_record"],
        "decision_tools": false,
    })
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::{
        AccessTokenEntry, AuthCode, Router, ServerConfig, ServerError, build_oauth_config,
        build_router, build_router_with_stores, create_default_stores, json,
        oauth_resource_state_dir, server_description, validate_config,
    };
    use crate::storage::RecordStorage;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use ix_trace_rs::trace;
    use mcp_oauth::{ClientStore, RegisteredClient, TokenStore};
    use std::net::SocketAddr;
    use std::path::PathBuf;
    use tower::ServiceExt;

    #[allow(
        clippy::expect_used,
        reason = "this test-only fixture has a literal socket address"
    )]
    fn config() -> ServerConfig {
        ServerConfig {
            repository: PathBuf::from("/repo"),
            flow_state_dir: PathBuf::from("/flow-state"),
            bind_address: "127.0.0.1:8080"
                .parse::<SocketAddr>()
                .expect("valid socket"),
            public_url: "https://records.example.test/".to_owned(),
            data_dir: PathBuf::from("/private"),
            oauth_client_id: "bootstrap".to_owned(),
            oauth_client_secret: "secret".to_owned(),
            oauth_setup_token: "setup".to_owned(),
            oauth_redirect_uris: vec!["https://client.example.test/callback".to_owned()],
            api_key: "a".repeat(32),
            trust_loopback_tls_proxy: true,
        }
    }

    #[allow(
        clippy::expect_used,
        reason = "this test helper reports request failures by panicking"
    )]
    async fn routed_tool_call(
        app: &Router,
        token: &str,
        id: u64,
        name: &str,
        arguments: serde_json::Value,
    ) -> serde_json::Value {
        let payload = json!({
            "jsonrpc":"2.0",
            "id":id,
            "method":"tools/call",
            "params":{"name":name,"arguments":arguments}
        });
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/mcp")
                    .header("authorization", format!("Bearer {token}"))
                    .header("host", "records.example.test")
                    .header("content-type", "application/json")
                    .header("accept", "application/json, text/event-stream")
                    .body(Body::from(payload.to_string()))
                    .expect("MCP tool request"),
            )
            .await
            .expect("MCP tool response");
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(response.into_body(), 1_048_576)
            .await
            .expect("MCP tool response body");
        serde_json::from_slice(&bytes).expect("MCP tool response JSON")
    }

    #[tokio::test]
    #[allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic,
        clippy::too_many_lines,
        reason = "in a test, panic is the failure report"
    )]
    #[trace("FR-274-AC-1", "FR-274-AC-3")]
    async fn streams_json_only_and_rejects_legacy_get() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().expect("temporary directory");
        std::fs::set_permissions(temp.path(), std::fs::Permissions::from_mode(0o700))
            .expect("private state directory");
        let mut cfg = config();
        cfg.repository = temp.path().join("repo");
        cfg.flow_state_dir = temp.path().join("flow");
        cfg.data_dir = temp.path().to_path_buf();
        let app = build_router(cfg).expect("router");
        let get = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/mcp")
                    .header("authorization", format!("Bearer {}", "a".repeat(32)))
                    .header("x-forwarded-proto", "https")
                    .header("host", "records.example.test")
                    .body(Body::empty())
                    .expect("GET request"),
            )
            .await
            .expect("GET response");
        assert_eq!(get.status(), StatusCode::METHOD_NOT_ALLOWED);

        let request = serde_json::json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"test","version":"1"}}});
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/mcp")
                    .header("authorization", format!("Bearer {}", "a".repeat(32)))
                    .header("x-forwarded-proto", "https")
                    .header("host", "records.example.test")
                    .header("content-type", "application/json")
                    .header("accept", "application/json, text/event-stream")
                    .body(Body::from(request.to_string()))
                    .expect("initialize request"),
            )
            .await
            .expect("initialize response");
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response
                .headers()
                .get("content-type")
                .and_then(|value| value.to_str().ok()),
            Some("application/json")
        );

        let tools = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/mcp")
                    .header("authorization", format!("Bearer {}", "a".repeat(32)))
                    .header("x-forwarded-proto", "https")
                    .header("host", "records.example.test")
                    .header("content-type", "application/json")
                    .header("accept", "application/json, text/event-stream")
                    .body(Body::from(
                        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#,
                    ))
                    .expect("tool discovery request"),
            )
            .await
            .expect("tool discovery response");
        assert_eq!(tools.status(), StatusCode::OK);
        let tools_body = axum::body::to_bytes(tools.into_body(), 16_384)
            .await
            .expect("tool discovery body");
        let tools_json: serde_json::Value =
            serde_json::from_slice(&tools_body).expect("tool discovery JSON");
        let mut tool_names: Vec<_> = tools_json["result"]["tools"]
            .as_array()
            .expect("advertised tools")
            .iter()
            .filter_map(|tool| tool["name"].as_str())
            .collect();
        tool_names.sort_unstable();
        assert_eq!(
            tool_names,
            vec![
                "get_change_assurance_record",
                "list_records_needing_person",
                "open_change_assurance_record"
            ]
        );

        let call = serde_json::json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"open_change_assurance_record","arguments":{"record_json":"{}"}}});
        let denied = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/mcp")
                    .header("authorization", format!("Bearer {}", "a".repeat(32)))
                    .header("x-forwarded-proto", "https")
                    .header("host", "records.example.test")
                    .header("content-type", "application/json")
                    .body(Body::from(call.to_string()))
                    .expect("write tool request"),
            )
            .await
            .expect("write tool response");
        assert_eq!(denied.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    #[allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic,
        clippy::too_many_lines,
        reason = "in a test, a panic is the failure report"
    )]
    #[trace(
        "FR-274-AC-1",
        "FR-274-AC-2",
        "FR-274-AC-4",
        "FR-274-AC-5",
        "FR-274-AC-6"
    )]
    async fn routed_tools_read_list_and_idempotently_open_required_record_without_deciding() {
        use std::os::unix::fs::PermissionsExt;

        let temp = tempfile::tempdir().expect("temp dir");
        std::fs::set_permissions(temp.path(), std::fs::Permissions::from_mode(0o700))
            .expect("private state dir");
        let record = r#"{"schema_version":2,"record_type":"change_assurance","record_id":"wire-record","revision":1,"subject":{"repository":"agent-ix/quoin","base_revision":"abc123","scope":["src/evidence"]},"source_connections":[{"source_id":"FR-063","kind":"requirement","revision":"1","path":"spec/functional/FR-063-change-assurance-record-integrity.md"}],"impact_snapshot":{"identity":"impact-1","revision":"1","completeness":"complete","truncated":false,"gaps":[]},"definition":{"requirements":[{"id":"FR-063","statement":"record it","source_ids":["FR-063"]}],"preservation_constraints":[],"proof_obligations":[{"proof_id":"proof-1","statement":"tests pass","obligation_ids":["FR-063-AC-1"],"evidence_kind":"Unit","command":{"argv":["cargo","test"],"working_directory":"."},"tool_identity":"cargo","configuration_ref":"config/test.toml"}],"unknowns":[]},"review_workflow":{"run_id":"wire-run","decision_event_kind":"change_assurance.review_decided","signed_approval":{"required":true,"signature_kinds":["ssh"],"approvers":[]}}}"#;
        let repository = temp.path().join("repo");
        let flow = temp.path().join("flow");
        std::fs::create_dir_all(&repository).expect("repository directory");
        std::fs::create_dir_all(&flow).expect("flow directory");
        let storage = RecordStorage::new(repository.clone(), flow.clone());
        assert!(storage.open(record).expect("retain required record"));
        let history_path = flow.join("wire-run.json");
        std::fs::write(&history_path, br#"{"run_id":"wire-run","events":[]}"#)
            .expect("seed decision history");
        let history_before = std::fs::read(&history_path).expect("read decision history");

        let mut cfg = config();
        cfg.repository = repository;
        cfg.flow_state_dir = flow;
        cfg.data_dir = temp.path().to_path_buf();
        let oauth = build_oauth_config(&cfg).expect("OAuth configuration");
        let (token_store, client_store, passkey_store) = create_default_stores(&oauth);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("current time")
            .as_secs();
        let redirect_uri = "https://client.example.test/callback";
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let challenge = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
        token_store
            .store_auth_code(
                "auth-code".to_owned(),
                AuthCode::new(
                    "test-client".to_owned(),
                    redirect_uri.to_owned(),
                    challenge.to_owned(),
                    now,
                ),
            )
            .await
            .expect("seed an authorization code");
        client_store
            .register_client(
                "test-client".to_owned(),
                RegisteredClient::new("test-secret".to_owned(), vec![redirect_uri.to_owned()]),
            )
            .await
            .expect("register OAuth test client");
        let app = build_router_with_stores(cfg, oauth, token_store, client_store, passkey_store)
            .expect("router with test OAuth stores");

        let exchange = |resource: &str| {
            let mut body = url::form_urlencoded::Serializer::new(String::new());
            body.append_pair("grant_type", "authorization_code")
                .append_pair("client_id", "test-client")
                .append_pair("client_secret", "test-secret")
                .append_pair("code", "auth-code")
                .append_pair("redirect_uri", redirect_uri)
                .append_pair("code_verifier", verifier)
                .append_pair("resource", resource);
            Request::builder()
                .method("POST")
                .uri("/token")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(body.finish()))
                .expect("OAuth token exchange request")
        };
        let denied_exchange = app
            .clone()
            .oneshot(exchange("https://other.example.test/mcp"))
            .await
            .expect("wrong-resource token exchange");
        assert_eq!(denied_exchange.status(), StatusCode::BAD_REQUEST);
        let token_response = app
            .clone()
            .oneshot(exchange("https://records.example.test/mcp"))
            .await
            .expect("canonical-resource token exchange");
        assert_eq!(token_response.status(), StatusCode::OK);
        let token_bytes = axum::body::to_bytes(token_response.into_body(), 16_384)
            .await
            .expect("OAuth token response body");
        let token_json: serde_json::Value =
            serde_json::from_slice(&token_bytes).expect("OAuth token response JSON");
        let oauth_token = token_json["access_token"].as_str().expect("access token");

        let get = routed_tool_call(
            &app,
            oauth_token,
            1,
            "get_change_assurance_record",
            json!({"record_id":"wire-record","revision":1}),
        )
        .await;
        assert_eq!(get["result"]["isError"], false);
        assert!(
            get["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("pending")
        );

        let list = routed_tool_call(
            &app,
            oauth_token,
            2,
            "list_records_needing_person",
            json!({"limit":10}),
        )
        .await;
        assert_eq!(list["result"]["isError"], false);
        assert!(
            list["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("wire-record")
        );

        let opened = routed_tool_call(
            &app,
            oauth_token,
            3,
            "open_change_assurance_record",
            json!({"record_json":record}),
        )
        .await;
        assert_eq!(opened["result"]["isError"], false);
        assert!(
            opened["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("already_retained")
        );
        assert_eq!(
            std::fs::read(history_path).expect("history remains unchanged"),
            history_before
        );
    }

    #[test]
    #[allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic,
        reason = "in a test, panic is the failure report"
    )]
    fn plat_2369_remote_auth_requires_https_origin_loopback_and_explicit_proxy() {
        let mut invalid = config();
        invalid.public_url = "http://records.example.test/".to_owned();
        assert!(matches!(
            validate_config(&invalid),
            Err(ServerError::InvalidConfiguration(_))
        ));

        let mut invalid = config();
        invalid.bind_address = "0.0.0.0:8080".parse().expect("valid socket");
        assert!(matches!(
            validate_config(&invalid),
            Err(ServerError::InvalidConfiguration(_))
        ));

        let mut invalid = config();
        invalid.trust_loopback_tls_proxy = false;
        assert!(matches!(
            validate_config(&invalid),
            Err(ServerError::InvalidConfiguration(_))
        ));

        assert!(validate_config(&config()).is_ok());
    }

    #[tokio::test]
    #[allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic,
        reason = "a test panic reports the failed resource-isolation assertion"
    )]
    #[cfg(unix)]
    #[trace("FR-274-AC-4")]
    async fn oauth_tokens_are_loaded_only_from_their_canonical_resource_state() {
        use std::os::unix::fs::PermissionsExt;

        let temp = tempfile::tempdir().expect("OAuth state root");
        std::fs::set_permissions(temp.path(), std::fs::Permissions::from_mode(0o700))
            .expect("private OAuth state root");
        let mut first = config();
        first.data_dir = temp.path().to_path_buf();
        let first_state = oauth_resource_state_dir(&first).expect("first resource state");
        let first_oauth = build_oauth_config(&first).expect("first OAuth config");
        let (first_tokens, _, _) = create_default_stores(&first_oauth);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("current time")
            .as_secs();
        first_tokens
            .store_access_token(
                "resource-bound-token".to_owned(),
                AccessTokenEntry::new("client".to_owned(), now, 3600, String::new()),
            )
            .await
            .expect("persist first resource token");
        let (reloaded_first_tokens, _, _) = create_default_stores(&first_oauth);
        assert!(
            reloaded_first_tokens
                .get_access_token("resource-bound-token")
                .await
                .expect("reload token from first resource store")
                .is_some()
        );

        let mut second = first;
        second.public_url = "https://other.example.test/".to_owned();
        let second_state = oauth_resource_state_dir(&second).expect("second resource state");
        let second_oauth = build_oauth_config(&second).expect("second OAuth config");
        let (second_tokens, _, _) = create_default_stores(&second_oauth);
        assert_ne!(first_state, second_state);
        assert!(
            second_tokens
                .get_access_token("resource-bound-token")
                .await
                .expect("look up token in second resource store")
                .is_none()
        );
    }

    #[test]
    #[allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic,
        reason = "in a test, panic is the failure report"
    )]
    fn plat_2369_tool_contract_has_only_bounded_record_operations() {
        let description = server_description();
        let tools = description["tools"].as_array().expect("tools list");
        assert_eq!(tools.len(), 3);
        assert!(!tools.iter().any(|tool| tool.as_str().is_some_and(|name| {
            ["approve", "sign", "close"]
                .iter()
                .any(|forbidden| name.contains(forbidden))
        })));
        assert_eq!(description["legacy_sse_endpoint"], false);
    }

    #[tokio::test]
    #[allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic,
        clippy::too_many_lines,
        reason = "in a test, panic is the failure report"
    )]
    #[cfg(unix)]
    #[trace("FR-274-AC-3")]
    async fn plat_2369_oauth_dynamic_registration_allows_configured_redirect_only() {
        use std::os::unix::fs::PermissionsExt;

        let temp = tempfile::tempdir().expect("temp dir");
        std::fs::set_permissions(temp.path(), std::fs::Permissions::from_mode(0o700))
            .expect("private OAuth state dir");
        let mut config = config();
        config.repository = temp.path().join("repo");
        config.flow_state_dir = temp.path().to_path_buf();
        config.data_dir = temp.path().to_path_buf();
        let app = build_router(config).expect("build OAuth and MCP router");
        let metadata = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/.well-known/oauth-protected-resource")
                    .body(Body::empty())
                    .expect("metadata request"),
            )
            .await
            .expect("metadata response");
        assert_eq!(metadata.status(), StatusCode::OK);
        let metadata_bytes = axum::body::to_bytes(metadata.into_body(), 16_384)
            .await
            .expect("metadata body");
        let metadata: serde_json::Value =
            serde_json::from_slice(&metadata_bytes).expect("metadata JSON");
        assert_eq!(metadata["resource"], "https://records.example.test/mcp");
        assert_eq!(
            metadata["authorization_servers"][0],
            "https://records.example.test"
        );

        let wrong_resource = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/authorize?resource=https%3A%2F%2Fevil.example%2Fmcp")
                    .body(Body::empty())
                    .expect("wrong resource request"),
            )
            .await
            .expect("wrong resource response");
        assert_eq!(wrong_resource.status(), StatusCode::BAD_REQUEST);
        let wrong_token_resource = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/token")
                    .header("content-type", "application/x-www-form-urlencoded")
                    .body(Body::from(
                        "grant_type=authorization_code&resource=https%3A%2F%2Fevil.example%2Fmcp",
                    ))
                    .expect("wrong token resource request"),
            )
            .await
            .expect("wrong token resource response");
        assert_eq!(wrong_token_resource.status(), StatusCode::BAD_REQUEST);
        let right_token_resource = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/token")
                    .header("content-type", "application/x-www-form-urlencoded")
                    .body(Body::from("grant_type=authorization_code&resource=https%3A%2F%2Frecords.example.test%2Fmcp"))
                    .expect("canonical token resource request"),
            )
            .await
            .expect("canonical token resource response");
        let right_token_body = axum::body::to_bytes(right_token_resource.into_body(), 16_384)
            .await
            .expect("canonical token response body");
        assert!(
            !String::from_utf8_lossy(&right_token_body)
                .contains("exact resource parameter required")
        );
        let response = app.clone().oneshot(
            Request::builder().method("POST").uri("/register")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"client_name":"MCP acceptance","redirect_uris":["https://client.example.test/callback"]}"#))
                .expect("DCR request"),
        ).await.expect("DCR response");
        assert_eq!(response.status(), StatusCode::OK);

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/register")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"redirect_uris":["https://attacker.example.test/callback"]}"#,
                    ))
                    .expect("unlisted redirect request"),
            )
            .await
            .expect("DCR rejection");
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);

        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/mcp")
                    .header("authorization", format!("Bearer {}", "a".repeat(32)))
                    .header("host", "records.example.test")
                    .body(Body::empty())
                    .expect("API key request without proxy TLS proof"),
            )
            .await
            .expect("API key rejection");
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }
}
