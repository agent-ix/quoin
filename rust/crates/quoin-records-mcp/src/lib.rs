// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Remote, read-mostly MCP access to Quoin change-assurance records (PLAT-2369).
//!
//! The server exposes a validated record reader, a bounded query for records
//! whose policy requires a human signature, and genesis-only record intake.
//! It never writes decision events, signatures, approvals, or closure state.

mod server;
mod storage;

use std::path::PathBuf;
use std::sync::Arc;

use std::net::SocketAddr;

use axum::Router;
use axum::http::{HeaderValue, Request, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use mcp_oauth::{
    AccessTokenEntry, CapacityConfig, OAuthConfig, TokenStore, build_oauth_router_with_stores,
    create_default_stores,
};
use rmcp::transport::streamable_http_server::{
    StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
};
use serde_json::json;
use subtle::ConstantTimeEq;
use uuid::Uuid;

use crate::server::RecordMcpServer;
use crate::storage::RecordStorage;

/// Configuration for the remote record MCP service.
#[derive(Clone)]
pub struct ServerConfig {
    /// The repository whose `spec/evidence` tree is served.
    pub repository: PathBuf,
    /// The socket address. Remote deployments bind only to loopback behind a TLS proxy.
    pub bind_address: SocketAddr,
    /// The public HTTPS origin used by OAuth discovery.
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
pub async fn build_router(config: ServerConfig) -> Result<Router, ServerError> {
    validate_config(&config)?;
    storage::verify_private_directory(&config.data_dir)?;

    let passkey_path = config.data_dir.join("passkeys.json");
    let oauth = OAuthConfig::builder(
        config.public_url.clone(),
        config.oauth_client_id.clone(),
        config.oauth_client_secret,
        "Quoin Records".to_owned(),
        passkey_path,
    )
    .setup_token(config.oauth_setup_token)
    .allowed_redirect_uris(config.oauth_redirect_uris)
    .capacity(CapacityConfig {
        max_registered_clients: None,
        ..CapacityConfig::default()
    })
    .build()
    .map_err(|error| ServerError::OAuth(error.to_string()))?;

    let (token_store, client_store, passkey_store) = create_default_stores(&oauth);
    let api_internal_token = Uuid::new_v4().to_string();
    let api_key_refresh_marker = Uuid::new_v4().to_string();
    let created_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs());
    token_store
        .store_access_token(
            api_internal_token.clone(),
            AccessTokenEntry::new(
                config.oauth_client_id.clone(),
                created_at,
                u64::MAX,
                api_key_refresh_marker,
            ),
        )
        .await
        .map_err(|error| ServerError::OAuth(error.to_string()))?;

    let storage = Arc::new(RecordStorage::new(config.repository));
    let mcp_service = StreamableHttpService::new(
        move || Ok(RecordMcpServer::new(Arc::clone(&storage))),
        LocalSessionManager::default().into(),
        StreamableHttpServerConfig::default(),
    );
    let protected_routes = Router::new().route_service("/mcp", mcp_service);
    let oauth_routes = build_oauth_router_with_stores(
        protected_routes,
        oauth,
        token_store,
        client_store,
        passkey_store,
    );
    Ok(oauth_routes.layer(middleware::from_fn_with_state(
        ApiKeyState {
            api_key: Arc::from(config.api_key),
            internal_token: Arc::from(api_internal_token),
            trust_loopback_tls_proxy: config.trust_loopback_tls_proxy,
        },
        api_key_middleware,
    )))
}

/// Shared API-key adapter state.
#[derive(Clone)]
struct ApiKeyState {
    api_key: Arc<str>,
    internal_token: Arc<str>,
    trust_loopback_tls_proxy: bool,
}

/// Map a configured API key to a private bearer token after a trusted proxy confirms TLS.
async fn api_key_middleware(
    axum::extract::State(state): axum::extract::State<ApiKeyState>,
    mut request: Request<axum::body::Body>,
    next: Next,
) -> Response {
    if request.uri().path() != "/mcp" {
        return next.run(request).await;
    }
    let supplied = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    let Some(supplied) = supplied else {
        return next.run(request).await;
    };
    let key_matches = supplied.len() == state.api_key.len()
        && bool::from(supplied.as_bytes().ct_eq(state.api_key.as_bytes()));
    if !key_matches {
        return next.run(request).await;
    }
    let proxy_says_https = request
        .headers()
        .get("x-forwarded-proto")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.eq_ignore_ascii_case("https"));
    if !state.trust_loopback_tls_proxy || !proxy_says_https {
        return (
            StatusCode::FORBIDDEN,
            "API-key access requires the configured HTTPS proxy",
        )
            .into_response();
    }
    let Ok(internal) = HeaderValue::from_str(&format!("Bearer {}", state.internal_token)) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    request
        .headers_mut()
        .insert(header::AUTHORIZATION, internal);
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
    if config.api_key.as_bytes().len() < 32 {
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

#[cfg(test)]
mod tests {
    use super::{ServerConfig, ServerError, build_router, server_description, validate_config};
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use std::net::SocketAddr;
    use std::path::PathBuf;
    use tower::ServiceExt;

    fn config() -> ServerConfig {
        ServerConfig {
            repository: PathBuf::from("/repo"),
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

    #[test]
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

    #[test]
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
    #[cfg(unix)]
    async fn plat_2369_oauth_dynamic_registration_allows_configured_redirect_only() {
        use std::os::unix::fs::PermissionsExt;

        let temp = tempfile::tempdir().expect("temp dir");
        std::fs::set_permissions(temp.path(), std::fs::Permissions::from_mode(0o700))
            .expect("private OAuth state dir");
        let mut config = config();
        config.repository = temp.path().join("repo");
        config.data_dir = temp.path().to_path_buf();
        let app = build_router(config)
            .await
            .expect("build OAuth and MCP router");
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
                    .body(Body::empty())
                    .expect("API key request without proxy TLS proof"),
            )
            .await
            .expect("API key rejection");
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }
}
