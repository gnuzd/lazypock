---
title: Plugins
description: Signed WebAssembly plugin bundles, capability-scoped host APIs and dynamic routes.
---

Plugins are WebAssembly components installed into the project database, then
enabled by an admin. They run in a sandbox with explicit permissions: no
filesystem, no WASI, no database credentials and no network unless the manifest
allows it.

## Manifest

```toml
id = "payments"
name = "Payments"
version = "1.0.0"
api = 1
entry = "plugin.wasm"

[permissions]
kv = true
settings = true
secrets = true

# A bare host grants only GET on port 443; use a rule for more.
[[permissions.network]]
host = "api.example.com"
port = 443
methods = ["POST"]
path_prefix = "/v1/"

[[routes]]
method = "POST"
path = "/payments/webhook"
auth = "public" # public | authenticated | admin

[[routes]]
method = "GET"
path = "/payments/status"
auth = "authenticated"

[[hooks]]
event = "record.create" # record.create | record.update | record.delete
collection = "orders"

[[crons]]
name = "reconcile"
schedule = "*/5 * * * *"
```

Unknown fields, wildcard hosts, private hosts, duplicate routes, paths under
`/api` and unsafe entry paths are rejected before installation. The WIT
interface is in `crates/plugins/wit/plugin.wit`; the world exports `init`,
`handle-route`, `handle-hook` and `handle-cron`. Guests must import only the
plugin host interface — WASI imports are not linked. See
`crates/plugins/tests/fixtures/guest` for a minimal guest built without WASI.

## Hooks and crons

Enabled plugins run in id order on writes. A hook manifest entry matches its
event and collection (`"*"` matches any collection). The guest receives JSON
`{"event","collection","record","auth"}`; returning an empty body or `null`
keeps the record, returning a JSON object replaces it, and returning an error
refuses the write. Delete hooks receive `{"id": ...}` and cannot rewrite the
delete.

Plugin crons use 5-field cron expressions in UTC. The server checks due jobs on
its normal 20-second cron ticker; the next-run clock is in memory, keyed by the
bundle hash, so a restart or bundle replacement reschedules the first run for
the next occurrence. A failing cron is logged and retried on the next
occurrence.

## Plugin collections

A manifest may declare base collections the plugin owns:

```toml
[[collections]]
name = "tickets"

[[collections.fields]]
name = "title"
type = "text"
required = true

[[collections.fields]]
name = "requester"
type = "relation"
collection = "app_users" # must exist, or be declared by this plugin
```

Collections and fields are created or reconciled when the plugin is enabled.
Existing collections not owned by the plugin are a conflict, and a field's type
cannot change automatically. Disabling or deleting a plugin keeps its
collections and data by default; reinstalling and enabling re-adopts them.
Deleting with `purge_collections` (the Studio checkbox) drops the plugin's
collections unless another collection still has a relation pointing at one.
Guests manage records in their own collections with
`record-create(collection, data-json)`, `record-get(collection, id)`,
`record-list(collection, filter, page, per-page)`, `record-update(collection, id, data-json)`
and `record-delete(collection, id)`; reading or writing a collection the plugin
does not own is forbidden. `record-get` and `record-update` return the record JSON
(or nothing when not found), `record-list` returns the paginated result JSON, and
`record-delete` returns whether a record was removed.

## Studio and CLI

Studio's **Settings → Plugins** tab installs a `bundle.json`, or a manifest +
wasm + optional signature, and lets you enable, pause or delete plugins and
edit scoped settings and encrypted secrets. Installed bundles start disabled.

### Test an unsigned plugin in Studio (local development)

1. Build the plugin's wasm component into `plugin.wasm` next to its `manifest.toml`.
2. Start Lazypock with `LAZYPOCK_ALLOW_UNSIGNED_PLUGINS=1` (for example in `.env`).
   Without it the server rejects unsigned installs; set `LAZYPOCK_PLUGIN_KEY` too if the
   plugin needs secrets.
3. Run Studio, connect it to the server, and open **Settings → Plugins**.
4. Under **Install bundle**, leave **Plugin bundle** empty and choose `manifest.toml` and
   `plugin.wasm` (leave the signature file empty). Click **Install**.
5. Select the installed plugin, click **Enable**, then fill in its settings and secrets in
   **Plugin state**.
6. Open the plugin's public routes on the Lazypock HTTP port (for example
   `http://127.0.0.1:8000/`).

For a signed install, run `lazypock-plugin keygen` and add the public key to
`LAZYPOCK_PLUGIN_KEYS`, then `lazypock-plugin pack` and upload `bundle.json` instead.

Build the CLI once with `cargo build -p lazypock-plugins --bin lazypock-plugin`
or use `cargo run -p lazypock-plugins --bin lazypock-plugin -- ...`:

```sh
# 1. Scaffold a guest crate and manifest
lazypock-plugin new --id demo --name Demo --out demo

# 2. Build the component
cd demo
rustup target add wasm32-wasip2
cargo build --release --target wasm32-wasip2
cp target/wasm32-wasip2/release/plugin_demo.wasm plugin.wasm
cd ..

# 3. Generate a keypair; put the public key in LAZYPOCK_PLUGIN_KEYS on the server
lazypock-plugin keygen

# 4. Sign and pack one bundle.json for Studio
lazypock-plugin pack --manifest demo/manifest.toml --wasm demo/plugin.wasm \
  --key "$LAZYPOCK_PLUGIN_SIGNING_KEY" --out demo/bundle.json
```

## Bundle signing

The signed payload is:

```text
"lazypock-plugin-v1\0" || manifest_bytes || "\0" || wasm_bytes
```

The signature is an Ed25519 signature over that payload. Manifest bytes are the
exact UTF-8 TOML uploaded, so keep them unchanged between signing and upload.
Unsigned bundles are rejected unless `LAZYPOCK_ALLOW_UNSIGNED_PLUGINS=1` is set
for local development.

## Server configuration

| Variable | Meaning |
|---|---|
| `LAZYPOCK_PLUGIN_KEYS` | Comma-separated base64-encoded 32-byte Ed25519 public keys trusted to sign bundles. |
| `LAZYPOCK_PLUGIN_KEY` | Base64-encoded 32-byte key used to encrypt plugin secrets at rest. Without it, secret storage is unavailable. |
| `LAZYPOCK_ALLOW_UNSIGNED_PLUGINS` | Set to `1` only for local development. Logs a warning and accepts unsigned bundles. |

## Admin API

All admin endpoints require the same Studio device bearer token as the rest of
the superuser API. Bundles are stored disabled on install; enable them after
review.

- `GET /api/plugins` — list installed plugins.
- `POST /api/plugins` — body `{ "manifest": "<toml>", "wasm": "<base64>", "signature": "<base64>" }`.
  Verifies the signature and manifest, compiles the component, and stores it disabled.
- `PUT /api/plugins/{id}/enabled` — body `{ "enabled": true | false }`.
  Enabling re-verifies and compiles the stored bundle first.
- `DELETE /api/plugins/{id}` — delete a plugin and its scoped KV/settings/secrets.
- `GET /api/plugins/{id}/settings/{key}` / `PUT /api/plugins/{id}/settings/{key}` — body `{ "value": "..." }`.
- `PUT /api/plugins/{id}/secrets/{key}` — body `{ "value": "..." }`; stored encrypted and bound to the plugin id.
  Secrets are never returned by the API. `DELETE /api/plugins/{id}/secrets/{key}` removes one.

Dynamic routes are matched by exact method and path from enabled plugins'
manifests. `public` routes need no credentials; `authenticated` accepts a Studio
token or an end-user session; `admin` requires a Studio token. Credential
headers (`authorization`, `cookie`, `proxy-authorization`) are not passed to the
guest.

## Sandbox guarantees

- Each invocation gets a fresh Wasmtime store: 64 MiB memory, one memory/table,
  up to 4 component instances, 16,384 table elements, 50,000,000 fuel and a 5s wall-clock
  deadline (epoch interruption).
- At most 4 invocations run at once per server process; overflow is rejected.
- Outbound HTTP is HTTPS-only, exact-host and exact-method/path-prefix allowlisted,
  has no redirects, rejects loopback/private/link-local/reserved IPs after DNS
  resolution, and pins the checked addresses for the request. Request body is
  capped at 1 MiB and response body defaults to 4 MiB.
- KV, settings and secrets are scoped by plugin id. Secret plaintext is decrypted
  only inside the host backend and is redacted from guest log lines.
- Plugin responses cannot set `Set-Cookie`, `Content-Length`, `Transfer-Encoding`
  or `Connection`.
