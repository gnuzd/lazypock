---
title: Studio
description: The Tauri desktop app — enrolment, projects, and what each screen does.
---

The Studio is a SvelteKit UI inside a Tauri shell. It is **not** served by the
server: there is no admin URL, no `/_/` route, and the HTTP port only answers
`/api/*`. The app opens a gRPC connection to `proto/studio.proto` and keeps the
device key on the machine.

```
studio (Tauri, Rust)  ──gRPC + Ed25519 signed nonce──▶  lazypock :7700
     │
     └── SvelteKit UI (invoke(), no HTTP client)
```

![The Studio at launch: recent servers on one side, add a project on the other](/studio/studio-projects.jpg)

## Install it

The release page carries the built installers: `.dmg` for macOS, the `.msi`/`.exe`
setup for Windows, `.AppImage` and `.deb` for Linux. Each release builds them from
the same tag as the server, so the two versions match. The macOS builds are
unsigned, so Gatekeeper refuses the first launch: clear the quarantine flag.

```sh
sudo xattr -cr /Applications/studio.app
```

## Run it from source

```sh
cd studio
bun install
bun run tauri dev     # development
bun run tauri build   # a native bundle
```

`bun run build` alone produces a static SPA, which will start but cannot reach a
server — every command goes through Tauri's `invoke`, so it needs the Rust shell.

## Enrolment

1. The server prints a one-time **setup token** on first start.
2. In the Studio, enter the server URL (the gRPC address, e.g.
   `http://localhost:7700`), a project name and that token.
3. The Studio generates an Ed25519 key pair, sends the public key, and forgets the
   token.

After that, every 15-minute session is minted by signing `nonce\nurl\ntimestamp`
with the private key. The session token is renewed automatically, 30 seconds before
it expires; if the server restarts, the Studio re-signs a fresh nonce. The device's
public key is shown under Settings → Server → General so it can be recognised later.

`projects.json` in the app data directory holds the project list and one key per
project URL. A URL is normalised (trailing slash, default port) so the same server
typed two ways is one project.

TLS: an `https://` URL gets the platform's root certificates. A self-signed
certificate is not accepted.

## Screens

### Overview

Server resources (CPU, memory, disk, uptime) sampled from the health RPC, recent
request volume, and the collection list.

### Collections

The schema editor. Create a collection, pick `base` or `auth`, then add fields:
`text`, `editor`, `email`, `url`, `number`, `bool`, `date`, `select`, `file`,
`relation`, `json`, `geoPoint`, `autodate` and `password`.

![A collection's fields, with realtime and the rules tab behind](/studio/studio-collection.jpg)

Field options cover the common cases — required, unique, hidden, a select's values,
`maxSelect`, `onlyInt`, a relation's target collection. `id`, `created` and
`updated` are system fields and cannot be removed. A collection is limited to 100
fields.

Each collection has five rules plus `manage`. An `auth` collection also gets two
switches on the editor's **Fields** tab: **Allow sign-up** and **Allow password
reset** (both on unless turned off). Saving validates every rule against the
collection's own fields before the DDL runs, so a filter that names a missing
column is rejected in the editor.

There is no undo: deleting a collection drops its table.

### Records

![Records in a paginated table, filtered with the API's own syntax](/studio/studio-records.jpg)

A paginated table with an inline editor for each field type. Relations and files get
a picker; JSON gets a code editor. Filters and sorts are typed in the same grammar
the API uses, with the collection's field names suggested.

### Gallery

The media library: upload, preview, copy a URL, delete. Files attached to records
are visible from the record's field instead.

### Event hooks

A TypeScript editor for the project's hook program, a record picker for a test
payload, and a Run button that executes it against one record without touching the
database. The editor compiles TypeScript to the CommonJS shape the QuickJS runtime
expects; a compile error is shown before deployment. See [Hooks](/hooks/).

### Logs

One row per handled `/api/*` request — method, path, status, duration, IP, user
agent, referer and collection. Live-streamed while open, and clearing is one click.
The retention dropdown (Off / 7 / 30 / 90 days) is stored, but nothing prunes yet:
the setting is recorded for the cleaner that has not been built, so clear the log by
hand.

### Settings

A project has one settings page with these tabs:

| Tab | Contents |
| --- | --- |
| General | Project name and admin URL (labels only), server version, setup state, REST API port, file access rules, realtime switch, CORS allowlist; the device's public key |
| Mail | SMTP host, port, username, password, sender name and address; with SMTP off nothing is mailed and the body is withheld from the log (`LAZYPOCK_DEV_LOG_AUTH_MAIL=true` logs it on a development machine) |
| Auth | Sign-in providers, added one at a time from a list (Google and GitHub have their endpoints in the server; Apple, Microsoft, Keycloak and any other OpenID issuer are reached through discovery, and only those need an issuer typed in). No provider is on until it is added: the row shows the callback URL to register at the provider, an empty client id turns it off, Remove takes it out. Mailed codes live under Mail, the second factor is per user |
| Storage | Local directory or S3-compatible bucket, with a Test button that writes, reads and removes one object |
| API keys | Create and revoke keys for the SDK's schema read; the value is shown once |
| Import / Export | Download a backup zip; import one, optionally deleting what the archive does not mention |
| Cron | Scheduled SQL or HTTP jobs, their last status, and the next runs |
| System | The tables the server keeps for itself (`_settings`, `_files`, `_otps`, …), their columns and row counts — read-only, for when a number looks wrong |
| Plugins | Install a plugin bundle (or manifest + wasm + optional signature), enable, pause or delete plugins, and edit their scoped settings and secrets. Installed plugins start disabled. See [Plugins](/plugins/) |
| SQL console | Not built yet |

## Notes

- The Studio is a single-user tool: whoever holds the device key has full owner
  access. There is no per-operator role inside it.
- Everything the Studio writes goes through the same code paths as the API, except
  schema changes, which are DDL executed as the owner.
- Log rows record the socket peer address. Behind a reverse proxy every row shows
  the proxy's IP; `X-Forwarded-For` is not trusted yet.
