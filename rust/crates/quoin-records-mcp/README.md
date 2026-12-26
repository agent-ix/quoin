<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Copyright (C) 2026 Agent-IX -->
# quoin-records-mcp

Remote MCP access to Quoin change-assurance records, over MCP Streamable HTTP at `/mcp`. The crate intentionally installs no SSE endpoint.

## Tools

- `get_change_assurance_record`: read a specific `record_id` and `revision`, with the validated canonical record and retained digest.
- `list_records_needing_person`: bounded list (maximum 100) of the records that still need a person: those with an unresolved definition unknown, and those whose review decision is not `approved` (`pending`, `rejected`, `revise` or an unusable decision history), with or without a required signed approval. It includes that decision status from the matching retained ix-flow history and reports scan truncation and depth bounds.
- `open_change_assurance_record`: validate and retain a genesis record only. Existing evidence is immutable. It cannot approve, sign, or close a record.

Record listing scans at most 10,000 filesystem entries, depth 8, and 4 MiB of rendered results. Reads and writes are bounded and reject symlink components. OAuth uses mcp-oauth's authorization-code/PKCE, dynamic registration capped at 64 clients and passkey flow. OAuth resource discovery uses the canonical public `/mcp` URL. The OAuth data directory must already exist, be owned by the service user and have mode 0700 or stricter; its SDK-managed state files contain OAuth secrets and must remain private. API keys are a separate read-only bearer fallback, at least 32 bytes, and are only accepted when the service is bound to loopback and explicitly configured behind a TLS proxy. That proxy must remove client supplied `X-Forwarded-Proto` and set it itself from the TLS connection.

OAuth clients, tokens and passkeys are stored in a private subdirectory keyed by the canonical `/mcp` resource URL. Changing the public resource URL starts a separate OAuth state and prevents tokens from the old resource from being accepted.

When all 64 OAuth client registrations are occupied, new registrations are refused. There is no client deletion endpoint; an operator must arrange a controlled OAuth-state rotation before registering another client.

To run it behind HTTPS and call the three tools, follow [the how-to page](../../../docs/how-to-run-the-records-mcp-server.md).

## Client setup

Configure n8n's MCP client node and Copilot Studio's MCP server wizard with the public HTTPS URL ending in `/mcp`, then use OAuth dynamic registration and the authorization-code/PKCE passkey flow. For API-key clients, configure the API key as a bearer credential at the trusted TLS proxy. API-key access cannot call open; OAuth open retains genesis records without approval/signature/closure.

The crate exposes `build_router(ServerConfig)` for deployment integration. OAuth client registration and redirect URI allowlisting remain deployment configuration; never expose the loopback listener directly.

## Executable

Run `cargo run -p quoin-records-mcp` with `QUOIN_RECORDS_REPOSITORY`, `QUOIN_RECORDS_FLOW_STATE_DIR`, `QUOIN_RECORDS_BIND` (loopback address), `QUOIN_RECORDS_PUBLIC_URL` (HTTPS origin), `QUOIN_RECORDS_OAUTH_DATA_DIR` (pre-created mode 0700), `QUOIN_RECORDS_OAUTH_CLIENT_ID`, `QUOIN_RECORDS_OAUTH_CLIENT_SECRET`, `QUOIN_RECORDS_OAUTH_SETUP_TOKEN`, `QUOIN_RECORDS_OAUTH_REDIRECT_URIS` (comma-separated exact URIs), `QUOIN_RECORDS_API_KEY`, and `QUOIN_RECORDS_TRUST_LOOPBACK_TLS_PROXY=true`. The listener has graceful Ctrl-C shutdown. The proxy must terminate HTTPS, overwrite `X-Forwarded-Proto`, and forward to the loopback listener.
