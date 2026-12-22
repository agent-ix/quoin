<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Copyright (C) 2026 Agent-IX -->
# quoin-records-mcp

Remote MCP access to Quoin change-assurance records, over MCP Streamable HTTP at `/mcp`. The crate intentionally installs no SSE endpoint.

## Tools

- `get_change_assurance_record`: read a specific `record_id` and `revision`, with the validated canonical record and retained digest.
- `list_records_needing_person`: bounded list (maximum 100) where signed-approval policy or unresolved definition unknowns signal human work. It returns `decision_status: not_evaluated`; this record store does not provide runtime workflow decisions.
- `open_change_assurance_record`: validate and retain a genesis record only. Existing evidence is immutable. It cannot approve, sign, or close a record.

Record listing scans at most 10,000 filesystem entries and depth 8. OAuth uses mcp-oauth's authorization-code/PKCE, dynamic registration and passkey flow. The OAuth data directory must already exist, be owned by the service user and have mode 0700 or stricter; its SDK-managed state files contain OAuth secrets and must remain private. API keys are a separate read-only bearer fallback, at least 32 bytes, and are only accepted when the service is bound to loopback and explicitly configured behind a TLS proxy. That proxy must remove client supplied `X-Forwarded-Proto` and set it itself from the TLS connection.

## Client setup

Configure n8n's MCP client node and Copilot Studio's MCP server wizard with the public HTTPS URL ending in `/mcp`, then use OAuth dynamic registration and the authorization-code/PKCE passkey flow. For API-key clients, configure the API key as a bearer credential at the trusted TLS proxy. In either client, call all three tools; check that list output marks decision status as not evaluated and that open reports no approval/signature/closure.

The crate exposes `build_router(ServerConfig)` for deployment integration. OAuth client registration and redirect URI allowlisting remain deployment configuration; never expose the loopback listener directly.

## Executable

Run `cargo run -p quoin-records-mcp` with `QUOIN_RECORDS_REPOSITORY`, `QUOIN_RECORDS_BIND` (loopback address), `QUOIN_RECORDS_PUBLIC_URL` (HTTPS origin), `QUOIN_RECORDS_OAUTH_DATA_DIR` (pre-created mode 0700), `QUOIN_RECORDS_OAUTH_CLIENT_ID`, `QUOIN_RECORDS_OAUTH_CLIENT_SECRET`, `QUOIN_RECORDS_OAUTH_SETUP_TOKEN`, `QUOIN_RECORDS_OAUTH_REDIRECT_URIS` (comma-separated exact URIs), `QUOIN_RECORDS_API_KEY`, and `QUOIN_RECORDS_TRUST_LOOPBACK_TLS_PROXY=true`. The listener has graceful Ctrl-C shutdown. The proxy must terminate HTTPS, overwrite `X-Forwarded-Proto`, and forward to the loopback listener.
