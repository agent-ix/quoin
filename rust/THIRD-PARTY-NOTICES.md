<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Copyright (C) 2026 Agent-IX -->
# Third party notices

## Mozilla Public License 2.0 components

Quoin records MCP uses `mcp-oauth` 0.3.1 (MIT OR Apache-2.0) and `rmcp` 3.16.0 (Apache-2.0). The `mcp-oauth` dependency graph includes the following unmodified MPL-2.0 packages from [kanidm/webauthn-rs](https://github.com/kanidm/webauthn-rs):

| Crate | Version | Authors | License |
| --- | --- | --- | --- |
| `base64urlsafedata` | 0.5.5 | William Brown, Michael Farrell, James Hodgkinson | MPL-2.0 |
| `webauthn-attestation-ca` | 0.5.5 | William Brown, Michael Farrell, James Hodgkinson | MPL-2.0 |
| `webauthn-rs` | 0.5.5 | William Brown, Michael Farrell, James Hodgkinson | MPL-2.0 |
| `webauthn-rs-core` | 0.5.5 | William Brown, Michael Farrell, James Hodgkinson | MPL-2.0 |
| `webauthn-rs-proto` | 0.5.5 | William Brown, Michael Farrell, James Hodgkinson | MPL-2.0 |

Exact package sources and checksums are recorded in `Cargo.lock`; the crates are unmodified. The full MPL-2.0 text is included in [`licenses/MPL-2.0.txt`](licenses/MPL-2.0.txt). The individual crate sources are available from their versioned crates.io packages and upstream repository. MPL-2.0 section 3.3 permits distribution of an unmodified covered file as part of a larger work under the larger work's terms; section 3.2 requires retaining the license and applicable notices. These exceptions are recorded individually in `deny.toml`; MPL is intentionally not added to the broad license allow list.
