# lazypock

A small backend for apps: define collections and their rules, then read and write
records and files over HTTP. Data lives in Postgres and access rules are SQL
filter expressions; files live on local disk. A desktop **Studio** app (Tauri +
SvelteKit) talks to the same server over gRPC for administration.

> Pre-1.0 (`0.30.0`). Schema and wire formats may still change.

## Features

- **Collections** — `base` and `auth` types, typed fields, per-operation rules
  (`list`, `view`, `create`, `update`, `delete`) evaluated as SQL filters.
- **Records REST API** — paginated list with filter/sort, get, create, update,
  delete. A request may carry a session token; `@request.auth.*` in the rules reads
  it, and an anonymous request stays anonymous.
- **End-user auth** — email + password sign-up, sign-in, refresh, sign-out and
  session (`/api/collections/{c}/auth-*`), plus verification and password-reset
  tokens mailed to the address. A mailed one-time code can stand in for the password
  (`auth-request-otp` / `auth-with-otp`), and an account can add a second factor — a
  TOTP app with ten single-use recovery codes (`auth-mfa-*`) — before which the first
  factor buys a five-minute challenge, not a session. Google, GitHub, or any OpenID
  provider can sign users in instead (`auth-oauth2/{provider}` — Apple, Microsoft and
  Keycloak included, discovered from the issuer), with the session handed back in the
  URL fragment. Sessions are opaque tokens, stored as SHA-256, sent as a bearer token or an
  `HttpOnly` cookie. Per collection, `allowSignup` and `allowPasswordReset` in its
  options close those two doors (both on unless set to `false`); Studio has a switch
  for each under Fields.
- **Realtime** — server-sent change events over `GET /api/realtime`. A write may
  carry `X-Connection-Id`; that connection's own stream skips its changes while
  another device receives them. Disable a collection with `options.realtime:
  false`, or every collection from Studio's Server settings.
- **Files** — upload, serve, delete; image size variants generated on first
  request; per-collection serve rules; record-owned files.
- **Record hooks** — one JavaScript program per project, run inside every create,
  update and delete. It may hand back a different record or throw to refuse the
  write. Studio edits it in TypeScript, tests it against a record, and deploys it
  without a restart.
- **Studio** — project list, collection editor, records table with an inline
  editor, file browser, hooks editor, server logs. Device auth uses Ed25519 keys,
  nonces and short-lived sessions.
- **Migrations at startup** — numbered SQL files in `migrations/`, applied once.
- **Plugins** — signed WebAssembly components with capability-scoped settings,
  encrypted secrets, KV storage, network allowlists, record hooks, crons and
  dynamic public/authenticated/admin routes. Installed and managed from Studio's
  **Settings → Plugins** tab; see the Plugins docs.

Not implemented yet: view collections, email change, a browser-based admin UI.

## Architecture

| Path | What it is |
| --- | --- |
| `crates/app` | Binary `lazypock` (`serve`, `healthcheck`), config, startup, graceful shutdown |
| `crates/api` | HTTP server (axum): health, records, files |
| `crates/core` | Shared types: config, errors, filter parser, auth |
| `crates/db` | Pool, schema, collections, records, rules, migrations |
| `crates/files` | Storage abstraction and image variants |
| `crates/grpc` | gRPC `Studio` service (`proto/studio.proto`) |
| `studio` | SvelteKit + Tailwind Studio UI |
| `studio/src-tauri` | Tauri shell: gRPC client, key storage, project list |

## Requirements

- Rust — edition 2024 (1.85+)
- Postgres 16+
- Bun 1.x, plus the [Tauri prerequisites](https://tauri.app/start/prerequisites/)
  for the Studio app

## Quick start

```sh
# 1. Point the server at a database
cat > .env <<'EOF'
LAZYPOCK_DATABASE_URL=postgresql://postgres:postgres@127.0.0.1:5432/lazypock
EOF

# 2. Create the database, then start the server
createdb lazypock
cargo run
```

On first start the server prints a one-time **setup token**. Paste it into Studio
to create a device key. Run Studio:

```sh
cd studio
bun install
bun run tauri dev
```

`serve` binds two ports: HTTP on `0.0.0.0:8000` and gRPC on `0.0.0.0:7700`.
Migrations run automatically at startup.

## Configuration

Read from the environment, with `.env` loaded if present.

| Variable | Default | Meaning |
| --- | --- | --- |
| `LAZYPOCK_DATABASE_URL` | — (required) | Postgres connection string |
| `LAZYPOCK_LISTEN_ADDR` | `0.0.0.0:8000` | HTTP listener |
| `LAZYPOCK_GRPC_ADDR` | `0.0.0.0:7700` | gRPC listener for Studio |
| `LAZYPOCK_POOL_SIZE` | `5` | DB connections (max 64) |
| `LAZYPOCK_STATE_FILE` | `lazypock-state.json` | Device keys, setup token, sessions (mode 0600) |
| `LAZYPOCK_FILES_DIR` | `files` | Upload directory, unless Server > Storage sets one |
| `LAZYPOCK_LOG_LEVEL` | `info` | `trace` \| `debug` \| `info` \| `warn` \| `error` |
| `LAZYPOCK_LOG_FORMAT` | `text` | `text` \| `json` |
| `LAZYPOCK_SESSION_TTL_DAYS` | `30` | Idle timeout of a sign-in, restarted on use |
| `LAZYPOCK_SESSION_MAX_DAYS` | `90` | Hard ceiling on one sign-in, however active; `0` for none |
| `LAZYPOCK_ALLOWED_ORIGINS` | `http://localhost:1420,http://localhost:5173` | Comma-separated browser origins allowed to call the API |
| `LAZYPOCK_TRUSTED_PROXIES` | (empty) | Comma-separated proxies whose `X-Forwarded-For`/`-Proto` are believed, as addresses or CIDRs |
| `LAZYPOCK_DEV_LOG_AUTH_MAIL` | `false` | Log the body of auth mail (tokens included) instead of withholding it when SMTP is off |
| `LAZYPOCK_PLUGIN_KEYS` | (empty) | Comma-separated base64 32-byte Ed25519 public keys that may sign plugin bundles |
| `LAZYPOCK_PLUGIN_KEY` | (empty) | Base64 32-byte key encrypting plugin secrets at rest |
| `LAZYPOCK_ALLOW_UNSIGNED_PLUGINS` | `false` | `1` accepts unsigned plugin bundles for local development only |

Outgoing auth mail (SMTP host, port, credentials, sender) is configured in Studio under
Server > Mail and stored in the database. With SMTP off nothing is sent and the token is
kept out of the log; `LAZYPOCK_DEV_LOG_AUTH_MAIL=true` logs the body on a development
machine. OAuth2 providers (client id, secret, issuer, scope) are under Server > Auth and
stored in the database. The CORS allowlist lives under Server > General and file storage
(this server's disk or an S3-compatible bucket) under Server > Storage; all apply
without a restart. Auth flows, rate limits and the session model are described in
[auth](/auth/).

## HTTP API

| Method | Path |
| --- | --- |
| `GET` | `/api/health` |
| `GET` | `/api/collections/{collection}/records` — `page`, `perPage`, `filter`, `sort` |
| `POST` | `/api/collections/{collection}/records` |
| `GET` | `/api/collections/{collection}/records/{id}` |
| `PATCH` | `/api/collections/{collection}/records/{id}` |
| `DELETE` | `/api/collections/{collection}/records/{id}` |
| `GET` | `/api/realtime` — SSE; `collection=posts,notes`, `connectionId` |
| `POST` / `GET` | `/api/files` |
| `GET` / `DELETE` | `/api/files/{name}` |
| `GET` | `/api/files/{name}/{size}` |
| `GET` | `/api/files/{collection}/{record}/{field}/{name}[/{size}]` |
| `POST` | `/api/collections/{collection}/auth-with-password` — `email` (or `identity`) + `password` |
| `POST` | `/api/collections/{collection}/auth-request-otp` — `email`, mails a sign-in code |
| `POST` | `/api/collections/{collection}/auth-with-otp` — `code` |
| `POST` | `/api/collections/{collection}/auth-mfa-enroll` · `-confirm` · `-disable` |
| `POST` | `/api/collections/{collection}/auth-with-mfa` — `mfaToken`, `code` (TOTP or recovery) |
| `GET` | `/api/collections/{collection}/auth-oauth2/{provider}` — `redirect`, sends the browser to the provider |
| `GET` / `POST` | `/api/oauth2/{provider}/callback` — the provider's redirect URI |
| `POST` | `/api/collections/{collection}/auth-refresh` |
| `POST` | `/api/collections/{collection}/auth-sign-out` |
| `GET` | `/api/collections/{collection}/auth-session` |
| `POST` | `/api/collections/{collection}/auth-request-verification` |
| `POST` | `/api/collections/{collection}/auth-confirm-verification` — `token` |
| `POST` | `/api/collections/{collection}/auth-request-password-reset` — `email` |
| `POST` | `/api/collections/{collection}/auth-confirm-password-reset` — `token`, `password` |

Sign-up is a `POST` on the records endpoint with `email`, `password` and
`passwordConfirm`: the password is hashed server-side, never stored or returned as
sent. Changing a password through `PATCH` asks for `oldPassword` and ends the account's
other sessions. A sign-in answers `{ "token": …, "record": … }` and also sets an `HttpOnly`
session cookie, so a browser client needs no script-visible token.

Responses share one envelope: `{ "code": 200, "message": "", "data": … }`.
Uploads are capped at 32 MiB. Every records request may send
`Authorization: Bearer <token>`; without one the rules treat it as anonymous, so a
collection whose rules say nothing is still closed. A cookie-authenticated write
must also carry an `Origin` from `LAZYPOCK_ALLOWED_ORIGINS` (the CSRF check).

Realtime is `text/event-stream`: each event's `event:` is `create`, `update` or
`delete`, and `data:` is `{"collection": …, "id": …, "record": …}`. `record`
is the affected row (the old row for a delete), omitted when the row is too large
for a Postgres notification. Subscribe with an optional
comma-separated `collection` filter and a device's own `connectionId`; send the
same value as `X-Connection-Id` on writes. A writer's own stream then skips its
changes, while another device's connection receives them. Writes with no
connection id (Studio, SQL) are delivered to every stream. A collection opts out
with `options.realtime: false`; the Server settings in Studio turn realtime off
globally.

`lazypock healthcheck` calls `GET /api/health` on the running server and exits
non-zero when it is unhealthy (for example, the database is unreachable).

## Development

```sh
cargo check
cargo test                       # unit tests
cd studio && bun run check       # Svelte/TS type check
```

The live tests (`crates/api/tests`, `crates/db/tests/live.rs`,
`crates/grpc/tests/files.rs`) need Postgres and skip themselves when it is not
running:

```sh
docker run --rm -p 55432:5432 \
  -e POSTGRES_PASSWORD=postgres -e POSTGRES_DB=lazypock_test postgres:16
export LAZYPOCK_TEST_DATABASE_URL=postgresql://postgres:postgres@127.0.0.1:55432/lazypock_test
cargo test
```

## License

MIT
