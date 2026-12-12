# Server settings

Everything here lives in the database (`_settings`) and is changed in the Studio,
applied without a restart. Only the CORS seed and the storage directory seed come
from the environment, and a saved setting wins over the environment.

## SMTP (auth mail)

Studio → Server → Mail. Fields: host, port, username, password, sender name, sender
address, and the `smtpEnabled` switch (off means nothing is mailed and the body is
withheld from the log).

- Auth mail is verification, password reset, sign-in codes and OTP codes. Without
  SMTP none of those flows can deliver.
- Port 25 is plaintext, so credentials on port 25 are refused unless the relay is on
  this machine or a private network. Use 465/587 (implicit/explicit TLS) for a real
  relay.
- `LAZYPOCK_DEV_LOG_AUTH_MAIL=true` logs the body (tokens included) when SMTP is off.
- The mail is sent after the HTTP answer, so a slow relay cannot hang the request;
  a restart in between loses that one message.
- Test with a real sign-up + verification before launch.

## CORS

Studio → Server → General. A comma list of browser origins allowed to call `/api`
(e.g. `https://app.example.com,http://localhost:5173`). Matching is exact:
scheme + host + port, case-insensitive, one trailing slash ignored; no wildcard
subdomains. A single `*` allows every origin — avoid it once credentials exist.

Cookie-authenticated writes also require an allowed `Origin`; this is the CSRF
defence. Bearer-token writes do not depend on it, but a browser preflight still
needs the origin allowed. The same allowlist validates OAuth2 `redirect` targets.

Seed: `LAZYPOCK_ALLOWED_ORIGINS` (default `http://localhost:1420,http://localhost:5173`).

## Storage (files)

Studio → Server → Storage.

**Local disk** — a directory, default `files` (`LAZYPOCK_FILES_DIR`). Must be writable
by the server process. The only backend needing no credentials.

**S3-compatible** — endpoint, region, bucket, access key id, secret access key,
prefix, `forcePathStyle` (MinIO/R2), `publicBaseUrl` (CDN in front of the bucket),
`presignTtl` seconds (`0` disables presigning; at most 7 days). Leave the secret
empty on save to keep the stored one. **Test** writes, reads and removes one probe
object before saving.

Switching backends does not move existing bytes: copy them first or keep the old
backend configured until the objects are migrated.

File rules (read/write for the media library) are server-wide, not per collection.
Record files use the record's `viewRule`, evaluated **anonymously**. See
`../references/rules.md`.

## Realtime

`GET /api/realtime` is an SSE stream of create/update/delete events. Two switches:

- server-wide in Studio → Server → General (turning it off refuses new subscribes
  with `403 realtime is disabled` and ends open streams within 15 s),
- per collection with `options.realtime: false`.

**No rules and no field masking** are applied: the raw row is published. Turn
realtime off on auth collections and anything with hidden columns. Writes may carry
`X-Connection-Id`, and the stream with the same id skips its own writes.

## Hooks

One JavaScript program per project, run inside every create/update/delete, in a
QuickJS sandbox (16 MiB, 500 ms, no modules, no network, no filesystem). Studio →
Event hooks edits TypeScript and deploys the compiled CommonJS.

```js
exports.onRecordCreate = function (event) { return event.record; };
exports.onRecordUpdate = function (event) { return event.record; };
exports.onRecordDelete = function (event) { };
```

Return a record to store that instead, return nothing to keep it, throw to refuse the
write (`400` with the message). `event` is
`{ event, collection, record, auth: { id, email, collectionId, collectionName, claims } }`.
`auth` is all-empty for anonymous. Rewriting system fields has no effect.

- Every write pays the hook's runtime. Keep it small; move slow work to a cron job.
- A compile error makes every write fail with `500` until fixed or hooks disabled.
- The hook also runs for Studio writes, cron-created rows and backup imports.
- There is no `$http`, `$app`, `require` or `import` at runtime.

Deploying a hook from a script/agent means writing both `source` (TypeScript for the
editor) and `compiled` (CommonJS the server runs) and setting `enabled`.

## Cron jobs

Studio → Settings → Cron. A job is `{name, expression, timezone, enabled, action,
config}`.

- Cron expression: 5 fields (`minute hour day month weekday`) or 6 (with seconds),
  evaluated in the job's IANA timezone with DST.
- `action: "sql"` — `config: { "statement": "…" }`, executed as the **owner** in one
  `batch_execute` (several `;`-separated statements allowed). Bypasses rules and
  hooks; no transaction wrapper, so a later failure leaves earlier statements applied.
- `action: "http"` — `config: { "url": "…", "method": "POST", "body": "…" }`.
  `method` defaults to `GET`; a `2xx` is success; 30 s timeout; no custom headers,
  so a token must be in the URL.
- `action: "hook"` is accepted but cannot run — it records an error every time.
- The server ticks every 20 s and runs at most 20 due jobs per tick. The real fire
  time can lag by up to one tick; a failed run waits for the next slot.
- History holds only the last run per job (`last_status`, `last_error`,
  `last_duration_ms`, `last_run_at`).
- Two nodes can claim the same job. Run one API node or keep actions idempotent.

Useful patterns: nightly cleanup (`update posts set featured = false …`), cache
warm-up / webhook ping (`http`), expiring rows (`delete from invites where
expires_at < now()`).

## API keys

Studio → Settings → API keys. `lazypock_…` keys are shown once, stored as SHA-256,
revocable. They can read `GET /api/collections` (schema) and nothing else — no
records, files or logs. Use them for SDK type generation in CI, not as application
credentials.

## Logs

One row per `/api/*` request (method, path, status, duration, IP, user agent,
referer, collection). Streamed in the Studio's Logs screen. The retention dropdown
is stored but nothing prunes yet; clear by hand.

## Environment variables

| Variable | Default | Meaning |
| --- | --- | --- |
| `LAZYPOCK_DATABASE_URL` | — (required) | Postgres connection string |
| `LAZYPOCK_LISTEN_ADDR` | `0.0.0.0:8000` | HTTP listener |
| `LAZYPOCK_GRPC_ADDR` | `0.0.0.0:7700` | Studio gRPC listener |
| `LAZYPOCK_POOL_SIZE` | `5` | DB connections (max 64) |
| `LAZYPOCK_STATE_FILE` | `lazypock-state.json` | device keys, setup token, sessions (0600) |
| `LAZYPOCK_FILES_DIR` | `files` | local upload directory seed |
| `LAZYPOCK_SESSION_TTL_DAYS` | `30` | idle sign-in timeout |
| `LAZYPOCK_SESSION_MAX_DAYS` | `90` (`0` none) | hard ceiling per sign-in |
| `LAZYPOCK_ALLOWED_ORIGINS` | localhost list | CORS seed |
| `LAZYPOCK_TRUSTED_PROXIES` | empty | proxies whose `X-Forwarded-For/-Proto` are believed |
| `LAZYPOCK_DEV_LOG_AUTH_MAIL` | `false` | log auth mail bodies when SMTP is off |
| `LAZYPOCK_LOG_LEVEL` | `info` | `trace`/`debug`/`info`/`warn`/`error` |
| `LAZYPOCK_LOG_FORMAT` | `text` | `text` or `json` |

Behind a reverse proxy, list its address/CIDR in `LAZYPOCK_TRUSTED_PROXIES`, or
every session records the proxy's IP and `Secure` cookies are not set.

## gRPC settings calls

`GetCors`/`SetCors`, `GetMailSettings`/`SetMailSettings`,
`GetOauth2`/`SetOauth2`, `GetStorage`/`SetStorage`/`TestStorage`,
`GetRealtime`/`SetRealtime`, `GetHooks`/`SetHooks`/`TestHook`,
`GetFileRules`/`SetFileRules`, `ListCrons`/`CreateCron`/`UpdateCron`/`DeleteCron`/
`RunCron`/`PreviewCron`, `ListApiKeys`/`CreateApiKey`/`RevokeApiKey`,
`GetLogRetention`/`SetLogRetention`, `ClearLogs`.

Every call carries `authorization: Bearer <studio session>` metadata; only `Health`
and the enrollment handshake do not. A setting with a secret (SMTP password, S3
secret, OAuth client secret) is write-only: the reply carries `hasPassword` /
`hasSecret` / `hasClientSecret`, not the value.
