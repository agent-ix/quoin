# How to run the change-assurance records server and call its tools

This page goes from an empty folder to a running HTTPS endpoint of
[`quoin-records-mcp`](../rust/crates/quoin-records-mcp/README.md), a passkey
account, and a client that calls all three tools. The client here is `curl`, so
that every step of the sign-in is visible.

The record you open is made up. Use a server and a folder that hold nothing else.

## What you need

- A Linux host with a public DNS name, such as `records.example.com`, and with
  TCP ports 80 and 443 open to the internet. Caddy gets the certificate for the
  name.
- On the host: Git, a Rust toolchain with `rustup`,
  [Caddy](https://caddyserver.com/docs/install), `curl`, `jq` and `openssl`.
- To build the server: a C compiler, `pkg-config` and the OpenSSL development
  files. On Debian and Ubuntu these are `build-essential`, `pkg-config` and
  `libssl-dev`.
- A browser on your own computer with a passkey: a security key, a phone or the
  passkey store of the system.
- Access from the host to `github.com` and `crates.io`. This repository and its
  Git dependencies are public, so no GitHub account is needed.

## 1. Build the server

```sh
mkdir ~/records && cd ~/records
git clone https://github.com/agent-ix/quoin
(cd quoin/rust && cargo build --release --locked -p quoin-records-mcp)
git -C quoin rev-parse HEAD
```

Write down the commit.

## 2. Write the settings

Set `HOST` to your DNS name. The server takes the four secrets from the
environment and each of them is new here.

```sh
cd ~/records
HOST=records.example.com
mkdir repository flow-state
mkdir -m 700 oauth
(umask 077; cat > server.env <<EOF
QUOIN_RECORDS_REPOSITORY=$PWD/repository
QUOIN_RECORDS_FLOW_STATE_DIR=$PWD/flow-state
QUOIN_RECORDS_BIND=127.0.0.1:8787
QUOIN_RECORDS_PUBLIC_URL=https://$HOST
QUOIN_RECORDS_OAUTH_DATA_DIR=$PWD/oauth
QUOIN_RECORDS_OAUTH_CLIENT_ID=records-admin
QUOIN_RECORDS_OAUTH_CLIENT_SECRET=$(openssl rand -hex 32)
QUOIN_RECORDS_OAUTH_SETUP_TOKEN=$(openssl rand -hex 32)
QUOIN_RECORDS_OAUTH_REDIRECT_URIS=http://127.0.0.1:8765/callback
QUOIN_RECORDS_API_KEY=$(openssl rand -hex 32)
QUOIN_RECORDS_TRUST_LOOPBACK_TLS_PROXY=true
EOF
)
cat > Caddyfile <<EOF
$HOST {
    reverse_proxy 127.0.0.1:8787 {
        header_up X-Forwarded-Proto {scheme}
        header_up -CF-Connecting-IP
    }
}
EOF
```

- The server listens on a loopback address only. Caddy ends TLS and sets
  `X-Forwarded-Proto` itself.
- The server refuses to start when the `oauth` folder is open to other users.
- The server limits sign-in requests for each client address. The `header_up`
  line with `-CF-Connecting-IP` stops a caller from choosing that address.
- A client can only use a redirect address that is in
  `QUOIN_RECORDS_OAUTH_REDIRECT_URIS`, written exactly the same.

## 3. Start the server and the proxy

In one terminal:

```sh
cd ~/records
set -a; . ./server.env; set +a
./quoin/rust/target/release/quoin-records-mcp
```

The Debian and Ubuntu package of Caddy also starts Caddy as a systemd service,
and `caddy run` then fails with `address already in use`. If you installed that
package, stop the service first:

```sh
sudo systemctl stop caddy
```

In a second terminal:

```sh
cd ~/records
sudo caddy run --config Caddyfile
```

In a third terminal, or on your own computer:

```sh
HOST=records.example.com
curl -s https://$HOST/health; echo
curl -s https://$HOST/.well-known/oauth-protected-resource | jq
```

You should see `ok`, and a `resource` of `https://records.example.com/mcp`.

## 4. Create the passkey account

Read the setup token on the host:

```sh
grep SETUP_TOKEN ~/records/server.env
```

Open `https://records.example.com/passkey/register` in your browser, paste the
token and select **Register Passkey**. The page says
`Passkey registered successfully!`.

The server holds one passkey. After the first one, registration is closed and the
page says that passkey registration is locked. To
start again, stop the server, delete the `resource-*` folder in `oauth`, and
start it again. That also removes every client and token.

## 5. Sign a client in

Do this in one shell on the computer that has `curl`, `jq` and `openssl`. The
shell works in a new folder, and the files it writes there are readable by you
only. Register the client:

```sh
mkdir -m 700 ~/records-client && cd ~/records-client
umask 077
HOST=records.example.com
BASE=https://$HOST
REDIRECT=http://127.0.0.1:8765/callback
curl -s $BASE/register -H 'content-type: application/json' \
  -d "{\"client_name\":\"howto\",\"redirect_uris\":[\"$REDIRECT\"]}" > client.json
CLIENT_ID=$(jq -r .client_id client.json)
CLIENT_SECRET=$(jq -r .client_secret client.json)
```

Ask for access. The `resource` value is required, both here and for the token.

```sh
VERIFIER=$(openssl rand -hex 32)
CHALLENGE=$(printf %s "$VERIFIER" | openssl dgst -sha256 -binary | openssl base64 -A | tr '+/' '-_' | tr -d '=')
echo "$BASE/authorize?response_type=code&client_id=$CLIENT_ID&redirect_uri=http%3A%2F%2F127.0.0.1%3A8765%2Fcallback&code_challenge=$CHALLENGE&code_challenge_method=S256&state=howto&resource=https%3A%2F%2F$HOST%2Fmcp"
```

Open the printed address in your browser and select **Authenticate with
Passkey**. The browser then goes to `127.0.0.1:8765`. Nothing listens there, so
it shows a connection error. That is expected. Copy the value of `code` from the
address bar, up to the next `&`. It is valid for five minutes.

```sh
CODE=paste-the-code-here
curl -s $BASE/token \
  -d grant_type=authorization_code -d "code=$CODE" \
  --data-urlencode "redirect_uri=$REDIRECT" \
  -d "client_id=$CLIENT_ID" -d "client_secret=$CLIENT_SECRET" \
  -d "code_verifier=$VERIFIER" \
  --data-urlencode "resource=$BASE/mcp" > token.json
TOKEN=$(jq -r .access_token token.json)
```

`~/records-client/client.json` holds the client secret.
`~/records-client/token.json` holds the access token, which is valid for one day,
and a refresh token that gets new ones. Both files have mode `0600`.

## 6. Call the three tools

Define one helper. It sends a tool name and its arguments to `/mcp`.

```sh
call() {
  curl -s $BASE/mcp -H "authorization: Bearer $TOKEN" \
    -H 'content-type: application/json' \
    -H 'accept: application/json, text/event-stream' \
    -d "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":{\"name\":\"$1\",\"arguments\":$2}}"
  echo
}
```

Write a made-up record that needs a signed approval:

```sh
cat > record.json <<'EOF'
{"schema_version":2,"record_type":"change_assurance","record_id":"howto-record","revision":1,
 "subject":{"repository":"example/made-up","base_revision":"abc123","scope":["docs/policy"]},
 "source_connections":[{"source_id":"FR-001","kind":"requirement","revision":"1","path":"spec/FR-001.md"}],
 "impact_snapshot":{"identity":"impact-1","revision":"1","completeness":"complete","truncated":false,"gaps":[]},
 "definition":{"requirements":[{"id":"FR-001","statement":"Made-up requirement","source_ids":["FR-001"]}],
  "preservation_constraints":[],
  "proof_obligations":[{"proof_id":"proof-1","statement":"tests pass","obligation_ids":["FR-001-AC-1"],"evidence_kind":"Unit","command":{"argv":["true"],"working_directory":"."},"tool_identity":"made-up","configuration_ref":"config/test.toml"}],
  "unknowns":[]},
 "review_workflow":{"run_id":"howto-run","decision_event_kind":"change_assurance.review_decided","signed_approval":{"required":true,"signature_kinds":["ssh"],"approvers":[]}}}
EOF
```

Open it, read it back and list what still needs a person:

```sh
call open_change_assurance_record "$(jq -n --rawfile r record.json '{record_json:$r}')"
call get_change_assurance_record '{"record_id":"howto-record","revision":1}'
call list_records_needing_person '{"limit":10}'
```

You should see:

| Call | In `result.content[0].text` |
| --- | --- |
| `open_change_assurance_record` | `"status":"opened"`, with `approval_performed`, `signature_created` and `record_closed` all `false`. A second run says `already_retained` |
| `get_change_assurance_record` | The record and a summary with `"decision_status":"pending"` |
| `list_records_needing_person` | `howto-record` |

The server cannot approve, sign or close a record.

## Connect another client

Give the client the address `https://records.example.com/mcp` and add its
redirect address to `QUOIN_RECORDS_OAUTH_REDIRECT_URIS`. Then restart the
server. The client can register itself with dynamic registration, or it can use
the fixed client of `server.env`: give it the values of
`QUOIN_RECORDS_OAUTH_CLIENT_ID` and `QUOIN_RECORDS_OAUTH_CLIENT_SECRET`. Either
way it must use PKCE with `S256` and must send `resource` with exactly that
address. A client that leaves `resource` out is refused with
`exact resource parameter required`. The server registers at most 64 clients.

### n8n

Add the redirect address `<n8n address>/rest/oauth2-credential/callback` to
`QUOIN_RECORDS_OAUTH_REDIRECT_URIS`, for example
`https://n8n.example.com/rest/oauth2-credential/callback`, and restart the
server. In n8n:

1. Create a credential of the type **MCP OAuth2 API**. Set **Server URL** to
   `https://records.example.com/mcp` and leave **Register Client Automatically**
   on.
2. Connect the credential. In the window that opens, select **Authenticate with
   Passkey**. Do this in the browser that is signed in to n8n, or n8n answers
   `Unauthorized`.
3. Add one **MCP Client** node for each tool. Set **Server Transport** to
   **HTTP Streamable**, **MCP Endpoint URL** to the address above,
   **Authentication** to **MCP OAuth2**, and choose the tool. Give the arguments
   as JSON, the same ones as in step 6.

Use another `record_id` if the record of step 6 is already open and you want to
see `opened` again.

### API key

The API key in `server.env` reads records but cannot open one. It is not needed
for the steps above.

## Clean up

Stop the server and Caddy with `Ctrl-C`. Remove the client folder on the computer
of step 5:

```sh
rm -rf ~/records-client
```

Remove the server folder on the host. This also removes every client and token
that the server knows:

```sh
rm -rf ~/records
```

If you connected n8n, delete its credential and the workflow.

If you stopped the Caddy service in step 3 and use it for something else, start
it again with `sudo systemctl start caddy`.

Delete the passkey for your host name from your browser or security key.
