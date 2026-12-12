---
title: Sessions and passwords
description: Token lifecycle, cookies, claims, rate limits and what an auth collection stores.
---

An `auth` collection is a normal collection whose records can sign in. Its columns
include `email`, `verified` and the credentials — `password_hash` and `token_key` —
which are never returned by any read.

Two switches in the collection's options control the doors: `allowSignup` and
`allowPasswordReset`. Both are on unless set to `false`; the Studio shows one switch
each under Fields.

## Sign-up

Sign-up is a plain create:

```http
POST /api/collections/users/records
Content-Type: application/json

{
  "email": "ada@example.com",
  "password": "…",
  "name": "Ada"
}
```

The `password` key is hashed into `password_hash` before the row is written and never
stored in clear. A collection with `allowSignup: false` answers `403`; a duplicate
email is `400`.

The API does not check that the password came from the user — a privileged caller
(Studio, a rule that allows `create`) can set one. `verified` starts `false`; the
address stays unverified until the confirmation route is used.

## Tokens

A session token is `lzu_` followed by 32 random bytes in hex. It is only ever
returned to the client; the database stores SHA-256 of it, so a dump does not hand
out sessions.

- `LAZYPOCK_SESSION_TTL_DAYS` (30) is an **idle timeout**: every authenticated
  request pushes the expiry back, so a session in use does not expire and an idle one
  does. A request that would move the deadline by less than 30 seconds is skipped
  instead of written, so a burst of requests is one row update.
- `LAZYPOCK_SESSION_MAX_DAYS` (90, `0` for none) is the hard ceiling on one sign-in.
  It is counted from the first token of the family and every refresh and rotation is
  capped by it, so a session kept alive by constant use still ends.
- With SMTP off, auth mail is never sent and the body — which is the token — is kept
  out of the log. On a development machine `LAZYPOCK_DEV_LOG_AUTH_MAIL=true` logs it,
  and a server that is not on loopback warns at startup that mail is off. Credentials
  on port 25 are refused unless the relay is on this machine or a private network:
  port 25 speaks plaintext.
- `LAZYPOCK_TRUSTED_PROXIES` (empty) names the proxies whose `X-Forwarded-For` and
  `X-Forwarded-Proto` are believed. A request from anything else has those headers
  ignored and replaced by the address it really came from, so a direct caller cannot
  choose the IP recorded on its session or pretend to be on HTTPS. Behind a reverse
  proxy, list its address or CIDR (`10.0.0.0/8`, `::1`): the header chain is then
  walked from the right, past every trusted hop, and the first address that is not a
  proxy is recorded.
- `auth-refresh` exchanges a live token for a new one and revokes the old, in the
  same *family*. A token that was already rotated is dead — a stolen copy stops
  working the moment the real client refreshes. Replaying one **after** a ten second
  grace window revokes the whole family, so the thief's token dies too; a replay
  inside the window is two tabs refreshing at once and costs only the stale token.
- The prefix makes a token recognisable in a log and unambiguous against a Studio
  device token (bare hex, held in memory).
- Once an hour a housekeeping pass deletes the sessions and email tokens that died
  more than three days ago — kept that long so a replay found late still names its
  family.

A browser keeps the token in the `lazypock_session` cookie: `HttpOnly`,
`SameSite=Lax`, `Path=/`, `Secure` when the request arrived with
`X-Forwarded-Proto: https`. Cookie-authenticated **writes** additionally require an
`Origin` in the CORS allowlist. That is the whole CSRF defence: a page cannot forge
`Origin`, and the browser sends it on every cross-site write. Reads do not check
`Origin`.

A request with a stale token is `401`, not anonymous. Only a request with no token at
all is anonymous. That distinction matters to `@request.auth.id != ''`: a logged-out
client is anonymous, an expired one gets an error and must sign in again.

## Claims

A signed-in request exposes the record it belongs to through the session:

| Macro | Value |
| --- | --- |
| `@request.auth.id` | the record's id, `''` when anonymous |
| `@request.auth.email` | its email, masked (see [Rules](/rules/#masked-email)) |
| `@request.auth.collectionId` | the auth collection's id |
| `@request.auth.collectionName` | e.g. `users` |
| `@request.auth.<column>` | any other visible column, e.g. `@request.auth.role` |

The record is loaded as owner when the session is resolved, so a rule can read a
role column the client itself could not see.

A session belongs to one auth collection. Presenting a `users` token to `members`
routes is `401 sign in to this collection first` — but the same token authenticates
reads and writes on **every other collection**, where the rules decide what it can
reach. That is intentional: rules are the only gate.

## Passwords

- `argon2id`, PHC string, verified on the blocking pool. The parameters are pinned in
  code (64 MiB, three passes, one lane, version 19) instead of following the crate's
  defaults, and a stored hash made with anything weaker is re-hashed on its next
  successful sign-in, so old rows upgrade themselves.
- Minimum 8 characters, maximum 128, checked before argon2 runs: an over-long
  password is refused without hashing it, and a sign-in carrying one is just a `401`.
- An unknown email and a wrong password cost the same work (a dummy hash is verified)
  and return the same `401 invalid email or password`, so timing does not reveal
  which addresses exist.

## Rate limits

| Key | Limit |
| --- | --- |
| one email from one IP | 10 attempts per 15 minutes |
| one email, any IP | 100 attempts per 15 minutes |
| one IP | 30 attempts per 15 minutes |
| mails to one email | 3 per hour |

The over-limit answer is `429` with `Retry-After`. A successful sign-in forgets that
email's failures. Sign-in and reset-request keep separate counters, so flooding the
reset route does not lock an account out of signing in, and the mail budget is what
keeps one address from being flooded with sign-in codes or verification links. The
counters live in the process and hold at most 100 000 keys (the stalest go first), so
a restart clears them and two nodes keep separate counts — move them into Postgres
before running more than one API process.

## One-time tokens

Verification and password reset both mail a token that is stored as SHA-256 and
spends itself on use.

| Token | TTL | Spent by |
| --- | --- | --- |
| verification | 24 hours | `auth-confirm-verification` |
| password reset | 24 hours | `auth-confirm-password-reset` |
| sign-in code | 15 minutes | `auth-with-otp` |
| second-factor challenge | 5 minutes | `auth-with-mfa` |

A reset sets the new password and revokes **every** session of that account. The mail
is sent after the answer is given, so a slow mail server cannot make the request hang
(and a restart in between loses that one message).

Changing a password through `PATCH` on the record asks for the current one as
`oldPassword` first (a missing one is `400`, a wrong one the same `401` as a failed
sign-in), and revokes every other session of the account: the one that made the change
keeps working. Deleting an account's record revokes its sessions too.

A sign-in code is 12 hex characters, mailed by `auth-request-otp` in place of a
password: `auth-with-otp` spends it and answers a session. It names the account, so
the caller does not have to say which one — and the request route answers `204` for
an unknown address too.

With SMTP off (the default) nothing is mailed and the body is withheld from the log,
so the token never lands in a log file; `LAZYPOCK_DEV_LOG_AUTH_MAIL=true` logs it on
a development machine. Mail settings live in the Studio under Settings → Server →
Mail.

## OAuth2

`auth-oauth2/{provider}` hands the browser to the provider and the callback hands it
back to the app with the session in the URL fragment. That makes an external identity
a first factor like a password: the second factor still applies.

`google` and `github` have their endpoints built into the server. Any other provider is
named by its OpenID issuer — `https://appleid.apple.com`, `https://login.microsoftonline.com/{tenant}/v2.0`,
a Keycloak realm — and the server reads `{issuer}/.well-known/openid-configuration`
once per sign-in for the authorize, token and userinfo endpoints. The store behind it
is `_settings`, so no restart is needed after a change; the one request per sign-in is
the price of not caching endpoints that can move.

Apple arrives with three quirks that the generic path covers: it posts the
authorization response instead of redirecting with a query (the callback accepts
both), it publishes no userinfo endpoint (the identity is read from the `id_token`,
whose `aud` and `iss` are checked; the signature is not, because the token was fetched
by us from the token endpoint over TLS), and its client secret is a JWT signed with a
`.p8` key. Paste that JWT in the Studio — it expires within six months, so it is a
field to revisit, not a set-once secret.

Accounts are matched by the `_external_auths` link first and by verified email second,
so a provider account that shares no email is refused. A first sign-in creates the
record without a password.

The client id, secret, issuer and scope per provider are set in the Studio (Server →
Auth), added one at a time from a list of known providers — the name is also the route,
so it is not free text — and stored in the `oauth2` row of `_settings`; the secret is never sent back to a
client, and the list the Studio saves is the whole configuration — a provider left out
of it is removed. Scope defaults to `openid email profile`; Apple wants `name email`.
The app registration at the provider needs `{public server address}/api/oauth2/{provider}/callback`
as its redirect URI: the server builds it from `Host` and `X-Forwarded-Proto`, so
behind a proxy it must see the public host name.

## Second factor

A confirmed second factor changes what the first one buys: the password or mailed
code answers `{ "mfaToken": … }` instead of a session, and `auth-with-mfa` spends
that challenge together with a TOTP code (SHA-1, six digits, 30 seconds, one step of
drift) or one of ten recovery codes. Recovery codes are stored as SHA-256 and die on
use; with none left, an account without its app needs the password reset, which stays
open on purpose.

Enrolment lives behind the account's own session (`auth-mfa-enroll` →
`auth-mfa-confirm`, ten recovery codes shown once). Turning it off needs the password
again, so a stolen session cannot remove the factor. The secret sits in `_mfa` in
plaintext, readable by the schema owner and by no request role.

## API keys

Keys are for machines that only need to read the schema — the SDK's type generator.
They are prefixed `lazypock_`, stored as SHA-256, shown exactly once, and can be
revoked in the Studio.

A key is **not** a superuser: it carries no record id, so `@request.auth.*` is empty
and the only route that accepts it is `GET /api/collections`. It cannot read records,
files or logs.
