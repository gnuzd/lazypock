---
title: Get started
description: Installing the server and the Studio, the first run, the one-time setup token, and connecting them.
---

## Install

Every [release](https://github.com/gnuzd/lazypock/releases) attaches a prebuilt
server binary per platform, the Studio installers, and a container image. Pick one:

### Download a binary

```sh
# linux-x86_64, linux-arm64, macos-arm64 or windows-x86_64
curl -LO https://github.com/gnuzd/lazypock/releases/latest/download/lazypock-linux-x86_64.tar.gz
tar -xzf lazypock-linux-x86_64.tar.gz

# needs a Postgres 16+ of its own; migrations are built into the binary
LAZYPOCK_DATABASE_URL=postgresql://postgres:postgres@127.0.0.1:5432/lazypock \
  ./lazypock-linux-x86_64/lazypock serve
```

The archive holds one file: the server. Nothing else is installed. It writes
`lazypock-state.json` and uploads next to itself unless `LAZYPOCK_STATE_FILE` and
`LAZYPOCK_FILES_DIR` say otherwise.

### Run the container

The repo's [`compose.yml`](https://github.com/gnuzd/lazypock/blob/main/compose.yml)
runs the image with a `postgres:16` beside it:

```sh
curl -LO https://raw.githubusercontent.com/gnuzd/lazypock/main/compose.yml
docker compose up -d
```

That publishes the API on `:8000` and the Studio's gRPC on `:7700`, and the
server applies the migrations itself on first start. The image runs as an
unprivileged user with `/data` as its working directory, so the state file and
uploads land on the `lazypock-data` volume. `latest` and the release version
(`ghcr.io/gnuzd/lazypock:0.30.0`) are the two tags published. Its healthcheck is
the `lazypock healthcheck` subcommand. The Postgres password in `compose.yml` is
the local default; change it before exposing the node.

### Install the Studio

The release page carries the desktop app: `.dmg` for macOS, `.msi`/`.exe` setup for
Windows, `.AppImage` and `.deb` for Linux. Install it and point it at your server
(see [Connect](#connect)); the Studio is only an administration client, so it is
optional. The macOS build is unsigned, so clear the quarantine flag before the
first launch (`sudo xattr -cr /Applications/studio.app`).

## Run from source

Requires Rust 1.85+ (edition 2024) plus PostgreSQL 16+; the Studio additionally
needs Bun 1.x and the
[Tauri prerequisites](https://tauri.app/start/prerequisites/).

```sh
git clone https://github.com/gnuzd/lazypock && cd lazypock

cp .env.example .env
createdb lazypock
cargo run
```

`cargo run` with no subcommand is `serve`. It:

1. loads `lazypock-state.json` (creating it, mode `0600`, if missing),
2. probes the database and applies pending migrations (`migrations/`, compiled in),
3. loads the schema cache, storage, CORS allowlist, realtime switch and hooks,
4. binds HTTP on `0.0.0.0:8000` and gRPC on `0.0.0.0:7700`.

If the database is unreachable or a migration fails, the server exits instead of
serving against a half-migrated database.

## Enrol the Studio

On the first start, with no device enrolled, the log prints:

```
no device is enrolled yet

  Enroll the studio with this one-time setup token:

    <token>

  It is spent on first use and never printed again. It is kept in lazypock-state.json.
```

Paste that token into the Studio (see [Studio](/studio/)). The Studio generates an
Ed25519 key pair, keeps the private key on the machine and sends only the public
key. Every later session is minted by signing a nonce, so the setup token is never
needed again — and never valid again.

## Connect

The Studio's "Server URL" is the **gRPC** address (`http://localhost:7700`), not
the REST API. The two ports serve different protocols:

| Port | Default | Talks |
| --- | --- | --- |
| HTTP | `8000` | `/api/*` — records, auth, files, realtime, health |
| gRPC | `7700` | the Studio (`proto/studio.proto`) |

## Configuration

All configuration is environment variables, with `.env` loaded when present.

| Variable | Default | Meaning |
| --- | --- | --- |
| `LAZYPOCK_DATABASE_URL` | — (required) | Postgres connection string; the password is redacted in logs |
| `LAZYPOCK_LISTEN_ADDR` | `0.0.0.0:8000` | HTTP listener |
| `LAZYPOCK_GRPC_ADDR` | `0.0.0.0:7700` | gRPC listener for the Studio |
| `LAZYPOCK_POOL_SIZE` | `5` | Database pool size (at most 64) |
| `LAZYPOCK_STATE_FILE` | `lazypock-state.json` | Enrolled devices, setup token, live sessions (`0600`) |
| `LAZYPOCK_FILES_DIR` | `files` | Upload directory when no storage backend is configured |
| `LAZYPOCK_SESSION_TTL_DAYS` | `30` | Idle timeout of an end-user sign-in, restarted on every request |
| `LAZYPOCK_SESSION_MAX_DAYS` | `90` | Hard ceiling on one sign-in, however active; `0` for none |
| `LAZYPOCK_ALLOWED_ORIGINS` | `http://localhost:1420,http://localhost:5173` | Comma-separated browser origins allowed to call the API |
| `LAZYPOCK_TRUSTED_PROXIES` | (empty) | Comma-separated proxies whose `X-Forwarded-For`/`-Proto` are believed, as addresses or CIDRs |
| `LAZYPOCK_DEV_LOG_AUTH_MAIL` | `false` | Log the body of auth mail (tokens included) instead of withholding it when SMTP is off |
| `LAZYPOCK_PLUGIN_KEYS` | (empty) | Comma-separated base64-encoded 32-byte Ed25519 public keys trusted to sign plugin bundles |
| `LAZYPOCK_PLUGIN_KEY` | (empty) | Base64-encoded 32-byte key that encrypts plugin secrets at rest; without it, secret storage is unavailable |
| `LAZYPOCK_ALLOW_UNSIGNED_PLUGINS` | `false` | Set to `1` only for local development: accepts unsigned plugin bundles and logs a warning |
| `LAZYPOCK_LOG_LEVEL` | `info` | `trace`, `debug`, `info`, `warn`, `error` |
| `LAZYPOCK_LOG_FORMAT` | `text` | `text` or `json` |

Two of these seed a value that Studio can later change without a restart: the CORS
allowlist (Settings → Server → General) and the storage backend (Settings → Server → Storage). A saved
setting wins over the environment.

## Health

```sh
curl -s localhost:8000/api/health
# {"code":200,"message":"OK","data":{"version":"0.30.0"}}
```

`data.unavailable` is added when a dependency is unhealthy. The binary also has a
`healthcheck` subcommand that exits non-zero, for container probes.

## Next

- [Studio](/studio/) — the desktop app
- [REST API](/rest-api/) — records, auth, files, realtime
- [Rules](/rules/) — who may do what, and how it is enforced
