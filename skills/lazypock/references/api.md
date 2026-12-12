# REST API

Everything is under `/api` on the HTTP port (default `8000`). One envelope always:

```json
{ "code": 200, "message": "OK", "data": { } }
```

An error keeps the shape, puts the HTTP status in `code`, sets `data: {}`, and never
leaks an internal `5xx` message. A `401` clears the session cookie.

Authenticate with `Authorization: Bearer lzu_…` or the `lazypock_session` cookie.
Without a token the request is anonymous; rules decide what that means. A stale
token is `401` — the client should sign in again, not retry anonymously.

## Health

```http
GET /api/health
```

`data` is `{version}`; `data.unavailable` appears when a dependency is unhealthy.

## Records

```http
GET    /api/collections/{collection}/records
POST   /api/collections/{collection}/records
GET    /api/collections/{collection}/records/{id}
PATCH  /api/collections/{collection}/records/{id}
DELETE /api/collections/{collection}/records/{id}
```

### List

| Query | Default | Meaning |
| --- | --- | --- |
| `page` | `1` | 1-based page |
| `perPage` | `30` | clamped to `1..200` |
| `filter` | — | filter expression (same grammar as rules) |
| `sort` | — | comma list, `-` for descending: `-created,title` |
| `fields` | — | columns to return; `id` is always included |
| `expand` | — | `author`, `author.name`, comma list, or `*` |

```json
{ "code": 200, "message": "OK", "data": {
  "page": 1, "perPage": 30, "totalItems": 137,
  "items": [ { "id": "…", "created": "…", "updated": "…", "title": "…" } ] } }
```

`totalItems` is counted under the same filter and rules as the rows.

### Get, create, update, delete

- `GET …/{id}?expand=author` → the record, or `404` when the view rule hides it.
- `POST` body is the record's fields. System fields are ignored. On an auth
  collection a `password` key is hashed; a sign-up with `allowSignup: false` is
  `403`; a duplicate email is `400`.
- `PATCH` is partial. A password change from the account's own session also needs
  `oldPassword`; every other session is revoked.
- `DELETE` → `{"deleted": true}` and revokes an auth record's sessions.
- A write may send `X-Connection-Id`; the realtime stream with that id skips the echo.

`?expand=author` puts the related record in `record.expand.author` and leaves
`record.author` as the id. A dotted name narrows columns. A related record the caller
may not view expands to `null`.

## End-user auth

All routes are scoped to one auth collection:

```http
POST /api/collections/{c}/auth-with-password
POST /api/collections/{c}/auth-request-otp
POST /api/collections/{c}/auth-with-otp
POST /api/collections/{c}/auth-refresh
POST /api/collections/{c}/auth-sign-out
GET  /api/collections/{c}/auth-session
POST /api/collections/{c}/auth-request-verification
POST /api/collections/{c}/auth-confirm-verification
POST /api/collections/{c}/auth-request-password-reset
POST /api/collections/{c}/auth-confirm-password-reset
POST /api/collections/{c}/auth-mfa-enroll|-confirm|-disable|auth-with-mfa
GET  /api/collections/{c}/auth-oauth2/{provider}
GET/POST /api/oauth2/{provider}/callback
```

Sign-in answers `{token, record}` and sets the cookie. Details, codes, TTLs and
provider setup are in `auth.md`.

## Files

```http
POST   /api/files                                  multipart upload
GET    /api/files                                  library list (page, perPage)
GET    /api/files/{name}                           library file
GET    /api/files/{name}/{size}                    WxH WebP variant (1..4000)
GET    /api/files/{collection}/{record}/{field}/{name}[/{size}]
DELETE /api/files/{name}
```

Upload parts: `file` (required, ≤ 32 MiB) plus `collection`, `record`, `field`
together to attach it to a record, or none for a library upload. Two of three is a
`400`. The response is `{id, name, mime, size, width, height, url}`; a record's file
field stores `name`. Variants are generated on first request and cached. With S3
presigning enabled the route may answer `307` to the object URL.

Reads are evaluated **anonymously**: a caller-dependent rule hides every file.
Deleting refuses while any record still names the file.

## Realtime

```http
GET /api/realtime?collection=posts,notes&connectionId=abc123
Accept: text/event-stream
```

Events are `create`, `update`, `delete`; `data` is
`{"collection","id","record"}`; `record` is omitted when the row is too large
(~6.5 kB). Pass the same `connectionId` (or `X-Connection-Id`) on writes to skip your
own changes.

**No rules, no masking** — the raw row goes to every subscriber. Disable per
collection with `options.realtime: false`.

## Schema

```http
GET /api/collections
```

Needs an API key (`Authorization: Bearer lazypock_…` or `?api_key=`) or an enrolled
Studio device. It is the SDK's type source and carries the rules. An API key can
make only this call.

## Client example

```js
const API = "http://localhost:8000";

async function listPosts(token, filter = "") {
  const q = new URLSearchParams({ page: "1", perPage: "20", sort: "-created" });
  if (filter) q.set("filter", filter);
  const res = await fetch(`${API}/api/collections/posts/records?${q}`, {
    headers: token ? { Authorization: `Bearer ${token}` } : {},
  });
  const body = await res.json();
  if (!res.ok) throw new Error(body.message || res.statusText);
  return body.data;
}

async function signIn(email, password) {
  const res = await fetch(`${API}/api/collections/users/auth-with-password`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ identity: email, password }),
  });
  const body = await res.json();
  if (!res.ok) throw new Error(body.message);
  return body.data; // { token, record } — store the token
}
```

For TypeScript, use the published `lazypock-ts` SDK and an API key to generate types
from `GET /api/collections`. The SDK is a thin wrapper: the REST routes above are the
whole contract.

## Limits worth knowing

- Upload size 32 MiB; image variant sides 1–4000 px.
- `perPage` max 200; list is paginated, never unbounded.
- Rate limits apply to auth routes (see `auth.md`); over-limit is `429` with
  `Retry-After`.
- No batch/bulk endpoint: loop over records, or use CSV/backup import for bulk seeds.
