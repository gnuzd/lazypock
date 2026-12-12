---
title: REST API
description: Every /api route — envelope, records, auth, files, realtime, health.
---

Everything is under `/api` and answers JSON in one envelope:

```json
{ "code": 200, "message": "OK", "data": { } }
```

An error keeps the shape and puts the HTTP status in `code`; `data` is `{}`. A `401`
also clears the session cookie. `5xx` never carries the internal message.

Requests may authenticate with a session token, in either of two ways:

- `Authorization: Bearer <token>` — for any client
- the `lazypock_session` cookie — set by the sign-in routes, `HttpOnly`,
  `SameSite=Lax`, and `Secure` when the request arrived over `X-Forwarded-Proto:
  https`

Cookie-authenticated **writes** also require an `Origin` that is in the allowlist
(CSRF). Bearer writes do not.

## Health

```http
GET /api/health
```

```json
{ "code": 200, "message": "OK", "data": { "version": "0.30.0" } }
```

`data.unavailable` appears when a dependency is unhealthy.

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
| `perPage` | `30` | Rows per page, clamped to `1..200` |
| `filter` | — | [Filter expression](/rules/#filter-grammar) |
| `sort` | — | Comma-separated columns, `-` for descending: `-created,title` |
| `fields` | — | Comma-separated columns to return; `id` is always included |
| `expand` | — | Relations to fill in: `author` or `author.name`, comma-separated, `*` for all |

```json
{
  "code": 200,
  "message": "OK",
  "data": {
    "page": 1,
    "perPage": 30,
    "totalItems": 137,
    "items": [ { "id": "…", "created": "…", "updated": "…", "title": "…" } ]
  }
}
```

`totalItems` is counted under the same filter and rules as the rows, so it is the
number the caller may page through — not the table's size.

### Get one

`GET /api/collections/posts/records/{id}?expand=author` — `data` is the record. A row
the view rule hides is a `404`, the same answer as a bad id.

### Create and update

The body is the record's fields. System fields (`id`, `created`, `updated`) are
ignored. On an `auth` collection, a `password` key is hashed into `password_hash`
and never stored in clear; sending it to a collection whose `options.allowSignup` is
`false` is a `403`. A duplicate email is refused (`400`).

`PATCH` accepts a partial record. `DELETE` answers `{"deleted": true}`.

Changing the password of an `auth` record asks for the current one: a `PATCH` that
carries `password` from that account's own session must send `oldPassword` too, and a
missing one is a `400` while a wrong one is the same `401` sign-in gives. The account
that just changed its password stays signed in; every other session of it is revoked.
A `PATCH` made by somebody else (an admin rule, the Studio) needs no old password and
ends them all. `DELETE` of an `auth` record revokes its sessions as well.

A write may carry `X-Connection-Id: <id>`; the realtime stream with that connection
id will not echo the change.

### Expand

`expand=author` puts the related record in `record.expand.author` and leaves
`record.author` as the id. A dotted name narrows the columns: `expand=author.name`
gives `{ "id": …, "name": … }`. A related record the caller may not view expands to
`null`. Asking for both `author` and `author.name` is a `400`.

## End-user auth

All routes are scoped to one `auth` collection.

```http
POST /api/collections/{c}/auth-with-password
POST /api/collections/{c}/auth-request-otp
POST /api/collections/{c}/auth-with-otp
POST /api/collections/{c}/auth-mfa-enroll
POST /api/collections/{c}/auth-mfa-confirm
POST /api/collections/{c}/auth-mfa-disable
POST /api/collections/{c}/auth-with-mfa
POST /api/collections/{c}/auth-refresh
POST /api/collections/{c}/auth-sign-out
GET  /api/collections/{c}/auth-session
POST /api/collections/{c}/auth-request-verification
POST /api/collections/{c}/auth-confirm-verification
POST /api/collections/{c}/auth-request-password-reset
POST /api/collections/{c}/auth-confirm-password-reset
GET  /api/collections/{c}/auth-oauth2/{provider}
GET  /api/oauth2/{provider}/callback
POST /api/oauth2/{provider}/callback
```

### Sign in

```http
POST /api/collections/users/auth-with-password
Content-Type: application/json

{ "identity": "ada@example.com", "password": "…" }
```

`identity` (or `email`) and `password`. `data` is `{ "token": "lzu_…", "record": {…} }`
and a `Set-Cookie` carries the same token. An account with a confirmed second factor
gets `{ "mfaToken": "lzu_…", "mfaRequired": true }` instead: see below.

Failure is `401 invalid email or password` whether the address is unknown or the
password is wrong — and both paths run a password hash, so they take the same time.
Sign-in is rate limited per email and per IP: `10` attempts per 15 minutes for one
email, `30` per IP; the over-limit answer is `429` with `Retry-After`.

Sign-up is a plain record `POST` with a `password` field.

### Sign in with a code

```http
POST /api/collections/users/auth-request-otp
Content-Type: application/json

{ "email": "ada@example.com" }
```

Mails a 12-character code and answers `204` whether or not the address exists. The
code lives 15 minutes, is single-use, and replaces any older one for the account.

```http
POST /api/collections/users/auth-with-otp
Content-Type: application/json

{ "code": "A1B2C3D4E5F6" }
```

Spends the code and answers exactly what `auth-with-password` answers: `data` is
`{ "token": "lzu_…", "record": {…} }` plus the cookie. Case, spaces and dashes in
the code are ignored. A wrong, spent or expired code is `401 invalid or expired
sign-in code`. Attempts are counted per IP (`30` per 15 minutes), since the code
alone names the account. An account with a confirmed second factor gets the
`mfaToken` challenge here too, exactly as it does for a password.

### OAuth2

```http
GET /api/collections/users/auth-oauth2/google?redirect=https://app.example.com
```

Sends the browser to the provider's consent screen. `redirect` must be an origin the
CORS setting allows — it is where the session is going to be handed out, so the same
list decides both. `google` and `github` are built in; any other `{provider}` needs a
client id, secret and OpenID issuer in the Studio first, and the provider's app
registration must list `{server}/api/oauth2/{provider}/callback` as its redirect URI.
Issuer-based providers are asked for `response_mode=form_post`, which is why the
callback takes a form `POST` as well as the usual query — Apple answers that way.

The provider sends the browser back to that callback, and the server sends it on to
`redirect` with the outcome in the **fragment** — never in the query, never in the
`Location` that a log would keep:

| Fragment | Meaning |
| --- | --- |
| `#auth=lzu_…` | a session token, the same one `auth-with-password` answers |
| `#mfa=lzu_…` | the account has a second factor: spend it with `auth-with-mfa` |
| `#error=…` | percent-encoded reason, e.g. `access_denied` |

The flow is authorization-code with PKCE; the `state` and its verifier live in
`_auth_origins` between the two requests and are spent on the way back. An account is
found by its link in `_external_auths` first, then by email — so the address the
provider vouches for must be verified, and a provider that shares none gets a `400`
rather than an account without an email. A first sign-in creates the record with no
password: the provider is the credential until one is set.

### Second factor

A TOTP app (`otpauth://` URI) plus ten single-use recovery codes, per account. The
secret is shared with the app and stored as it is; the codes are stored as SHA-256.
Nothing here is reachable without the account's own session, except the last step.

```http
POST /api/collections/users/auth-mfa-enroll
Authorization: Bearer lzu_…
```

`data` is `{ "secret": "MFRGG…", "uri": "otpauth://totp/lazypock:ada@example.com?secret=…" }`.
Calling it again before confirmation starts over; once confirmed it is `400 a second
factor is already set up`.

```http
POST /api/collections/users/auth-mfa-confirm
Authorization: Bearer lzu_…

{ "code": "123456" }
```

Proves the app holds the secret and arms the factor. `data` is `{ "recoveryCodes":
["A1B2-C3D4", …] }` — ten codes, shown this once. A wrong code is `401 invalid
second-factor code`. Attempts are counted per account (`10` per 15 minutes).

```http
POST /api/collections/users/auth-with-mfa
Content-Type: application/json

{ "mfaToken": "lzu_…", "code": "123456" }
```

Spends a challenge from `auth-with-password` or `auth-with-otp` and answers a
session. `code` is the six digits, or a recovery code — case, spaces and dashes are
ignored either way. The challenge lives 5 minutes, works once (a wrong code spends
it), and a recovery code works once. Wrong codes and spent challenges are `401`.

```http
POST /api/collections/users/auth-mfa-disable
Authorization: Bearer lzu_…

{ "password": "…" }
```

Needs the password as well as a live session — a stolen session must not be able to
shed the factor that would have contained it. `204`, after which the password alone
signs in again.

### Refresh

`POST …/auth-refresh` needs a live session for **this** collection and answers a
brand-new token and the record. The old token stops working — sessions rotate, one
at a time. A stale token is `401 the session has expired; sign in again`.

### Session

`GET …/auth-session` answers `{ "record": {…} }` for the current session, or `401`.

### Sign out

`POST …/auth-sign-out` always answers `204`, even for a dead token, and clears the
cookie.

### Verification

`POST …/auth-request-verification` needs a session, mails a token to the account's
address and answers `204`. `POST …/auth-confirm-verification` with
`{"token": "…"}` spends it — no session needed, the token is the proof — and answers
`204`. Tokens live 24 hours and are single-use.

### Password reset

`POST …/auth-request-password-reset` with `{"email": "…"}` answers `204` whether or
not the address exists, so it cannot be used to enumerate accounts. It is rate
limited like sign-in and is refused (`403`) when the collection's
`options.allowPasswordReset` is `false`.

`POST …/auth-confirm-password-reset` with
`{"token": "…", "password": "…", "passwordConfirm": "…"}` sets the password and ends
every session of that account. Answers `204`.

## Files

```http
POST   /api/files                     upload
GET    /api/files                     list the library (page, perPage)
DELETE /api/files/{name}              delete a library file
GET    /api/files/{name}              serve a library file
GET    /api/files/{name}/{size}       serve a variant
GET    /api/files/{collection}/{record}/{field}/{name}
GET    /api/files/{collection}/{record}/{field}/{name}/{size}
```

Upload is `multipart/form-data`:

| Part | Meaning |
| --- | --- |
| `file` | the bytes — required, at most 32 MiB |
| `collection`, `record`, `field` | all three together attach the file to that record field; omit all three for a library upload |

```json
{ "code": 200, "message": "OK",
  "data": { "id": "…", "name": "cat.png", "mime": "image/png", "size": 8123,
            "width": 400, "height": 300, "url": "/api/files/…" } }
```

Serving a record's file re-checks that record's view rule and that the field still
holds that name; the short `/api/files/{name}` path serves library files only.
Deleting refuses while any record still names the file.

A `{size}` suffix is `WxH` (1–4000 each) and returns a WebP cropped to exactly that
size, generated on first request. Variants are cached; the original keeps its own
MIME type.

## Realtime

```http
GET /api/realtime?collection=posts,notes&connectionId=abc123
Accept: text/event-stream
```

`collection` is a comma list (absent: every enabled collection). `connectionId` may
also arrive as the `X-Connection-Id` header — pass the same value on writes to have
your own stream skip them.

```
id: 1842
event: update
data: {"collection":"posts","id":"9x2…","record":{…}}
```

`event` is `create`, `update` or `delete`. `record` is present for `create` and
`update`. `id` is the change log row, so it increases monotonically.

The stream ends when realtime is switched off in the Studio (checked every 15
seconds); a new subscribe is then refused with `403 realtime is disabled`. A row
larger than about 6.5 kB arrives without `record`; the event still names the id.

:::danger
**Realtime applies no rules and no field masking.** It publishes the raw database
row to every subscriber of the collection — every field, hidden or not, and on an
`auth` collection that includes `password_hash` and `token_key`.

A collection whose rows are not for public eyes must be closed with
`options.realtime: false` (Studio: the Realtime switch on the collection). Treat
the realtime feed as trusted-delivery only.
:::

## Schema

```http
GET /api/collections
```

The collection definitions, for SDK type generation. A collection's definition
carries its rules, so this route needs an **API key** (`Authorization: Bearer
lazypock_…`, or `?api_key=`) or an enrolled Studio device. An API key can make this
one read and nothing else.
