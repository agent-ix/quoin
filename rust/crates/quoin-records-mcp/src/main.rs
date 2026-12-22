// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Environment-configured remote record MCP service.

#![forbid(unsafe_code)]

use std::env;
use std::net::SocketAddr;
use std::path::PathBuf;

use quoin_records_mcp::{ServerConfig, build_router};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config = ServerConfig {
        repository: required_path("QUOIN_RECORDS_REPOSITORY")?,
        flow_state_dir: required_path("QUOIN_RECORDS_FLOW_STATE_DIR")?,
        bind_address: required("QUOIN_RECORDS_BIND")?.parse::<SocketAddr>()?,
        public_url: required("QUOIN_RECORDS_PUBLIC_URL")?,
        data_dir: required_path("QUOIN_RECORDS_OAUTH_DATA_DIR")?,
        oauth_client_id: required("QUOIN_RECORDS_OAUTH_CLIENT_ID")?,
        oauth_client_secret: required("QUOIN_RECORDS_OAUTH_CLIENT_SECRET")?,
        oauth_setup_token: required("QUOIN_RECORDS_OAUTH_SETUP_TOKEN")?,
        oauth_redirect_uris: required("QUOIN_RECORDS_OAUTH_REDIRECT_URIS")?
            .split(',')
            .map(str::trim)
            .filter(|uri| !uri.is_empty())
            .map(str::to_owned)
            .collect(),
        api_key: required("QUOIN_RECORDS_API_KEY")?,
        trust_loopback_tls_proxy: required("QUOIN_RECORDS_TRUST_LOOPBACK_TLS_PROXY")? == "true",
    };
    let bind_address = config.bind_address;
    let app = build_router(config)?;
    let listener = tokio::net::TcpListener::bind(bind_address).await?;
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}

fn required(name: &str) -> Result<String, Box<dyn std::error::Error>> {
    env::var(name).map_err(|_| format!("required environment variable {name} is missing").into())
}

fn required_path(name: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
    required(name).map(PathBuf::from)
}
