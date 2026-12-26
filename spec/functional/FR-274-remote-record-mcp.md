---
id: FR-274
title: "Remote MCP access to change-assurance records"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-063"
    type: depends_on
---

# FR-274: Remote MCP access to change-assurance records

## Description

Quoin SHALL expose its existing immutable change-assurance records through a
remote MCP server using Streamable HTTP. This transport adapter SHALL read and
retain the existing record type; it SHALL NOT define a second persisted record
schema. It SHALL offer only exact-revision read, bounded human-work query, and
genesis-record intake operations. It SHALL NOT approve, sign, or close a record.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-274-AC-1 | The server exposes exactly the record read, bounded human-work query, and genesis intake tools over JSON Streamable HTTP, and does not serve SSE. | HTTP integration test |
| FR-274-AC-2 | Record identifiers and revisions are validated and every filesystem access remains beneath the configured record root, rejects symlink components, and preserves immutable revisions. | Storage and HTTP tests |
| FR-274-AC-3 | OAuth clients can dynamically register within a finite configured capacity, and API-key authentication is constant-time, HTTPS-proxy-bound, and read-only. | Auth and HTTP tests |
| FR-274-AC-4 | OAuth discovery and issued/accepted access tokens are bound to the canonical HTTPS MCP resource URL. | OAuth route tests |
| FR-274-AC-5 | The human-work query derives status from matching decision evidence and workflow state, returns status with each result, and reports scan bounds or truncation. | Query tests |
| FR-274-AC-6 | Opening a record validates change-assurance integrity, accepts only genesis, and does not mutate decision, approval, signature, or closure evidence. | Storage and HTTP tests |
| FR-274-AC-7 | Reading an exact revision returns the digest computed from the exact retained bytes, without newline or end-of-line normalization. | Digest test |
| FR-274-AC-8 | The human-work query lists the latest revision of every record that has an unresolved definition unknown or whose review decision is not `approved` (`pending`, `rejected`, `revise` or an unusable decision history), whether or not the record requires a signed approval. | Server and query tests |

## Boundary and ownership

The MCP tool DTOs are transport-only. The data owner remains the existing
`ChangeAssuranceRecord` and the existing change-assurance integrity APIs. OAuth
state is separate from record data. This requirement does not add a Quire
persisted record type or change the compliance dossier boundary.

## Dependencies

- [FR-063 Change assurance record integrity](./FR-063-change-assurance-record-integrity.md)
