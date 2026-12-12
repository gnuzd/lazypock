# Auth

An `auth` collection is a normal collection whose records can sign in. It adds
`email`, `verified`, `password_hash` and `token_key`; credentials are never returned
by any read and never exported.

## Which collections

Use one auth collection per audience and name it for the person:

- `users` — customers / public members,
- `members` — a community's people,
- `staff` — internal operators (often paired with a `role` select and a `manage`
  rule).

A session belongs to one auth collection: presenting a `users` token to `members`
auth routes is `401 sign in to this collection first`. The same token still
authenticates records on every other collection, where rules decide reach. Rules are
the real boundary.

## Collection options

| Key | Default | Effect |
| --- | --- | --- |
| `allowSignup` | `true` | `false` refuses `POST …/records` carrying `password` (`403`) |
| `allowPasswordReset` | `true` | `false` refuses password-reset requests (`403`) |

Both are on unless written `false`. Turn sign-up off for staff collections and create
those accounts from the Studio.

## Sign-up

Sign-up is a plain create on the records route:

```http
POST /api/collections/users/records
Content-Type: application/json

{ "email": "ada@example.com", "password": "at-least-8-chars", "name": "Ada" }
```

The server hashes `password` into `password_hash` (argon2id) and drops it from the
row. Minimum 8 and maximum 128 characters. A duplicate email is `400`; sign-up while
`allowSignup` is false is `403`. `verified` starts `false`.

**Do not seed credentials.** A backup excludes `password_hash`/`token_key`; imported
users must set a password through the reset flow. To seed a demo user, create the
record with a `password` through the API/Studio (owner write), or leave it
passwordless and use OTP/OAuth2.

## Sessions

Sign-in answers `{ "token": "lzu_…", "record": {…} }` and also sets the
`lazypock_session` cookie (`HttpOnly`, `SameSite=Lax`, `Path=/`, `Secure` behind
`X-Forwarded-Proto: https`).

- Send `Authorization: Bearer lzu_…` from any client; browsers can rely on the
  cookie and need no script-visible token.
- Cookie-authenticated **writes** require an `Origin` in the CORS allowlist (CSRF).
- Idle timeout `LAZYPOCK_SESSION_TTL_DAYS` (30) restarts on use; hard ceiling
  `LAZYPOCK_SESSION_MAX_DAYS` (90, `0` for none).
- `auth-refresh` rotates the token and revokes the old one. A repeat after a
  ten-second grace revokes the whole family — treat a token as single-use.
- A stale token is `401`, never anonymous. Only a request with no token is anonymous.
- Sign-out always answers `204` and clears the cookie.

## Routes

| Route | Body / notes |
| --- | --- |
| `POST …/auth-with-password` | `{identity or email, password}` → session, or `{mfaToken}` if a second factor is armed |
| `POST …/auth-request-otp` | `{email}`; mails a 12-hex code, `204` even for unknown addresses |
| `POST …/auth-with-otp` | `{code}`; 15-minute, single-use; replaces password sign-in |
| `POST …/auth-refresh` | live token in, new token out |
| `GET …/auth-session` | `{record}` or `401` |
| `POST …/auth-sign-out` | `204` always |
| `POST …/auth-request-verification` | session required; mails a 24-hour token |
| `POST …/auth-confirm-verification` | `{token}`; no session needed |
| `POST …/auth-request-password-reset` | `{email}`; `204` always, rate limited |
| `POST …/auth-confirm-password-reset` | `{token, password, passwordConfirm}`; revokes all sessions |
| `POST …/auth-mfa-enroll` → `-confirm` | session required; returns TOTP secret, then ten recovery codes |
| `POST …/auth-with-mfa` | `{mfaToken, code}`; TOTP or a recovery code |
| `POST …/auth-mfa-disable` | `{password}`; session alone is not enough |
| `GET …/auth-oauth2/{provider}?redirect=…` | start an OAuth2 sign-in |
| `GET`/`POST /api/oauth2/{provider}/callback` | provider returns here |

Changing a password through `PATCH` on the record requires `oldPassword` from the
account's own session; a wrong one is the sign-in `401`. Every other session is
revoked. Deleting an auth record revokes its sessions.

## OAuth2

`google` and `github` endpoints are built in. Any other provider is named by its
OpenID issuer (`https://appleid.apple.com`,
`https://login.microsoftonline.com/{tenant}/v2.0`, a Keycloak realm) and discovered
from `{issuer}/.well-known/openid-configuration`.

Configure in Studio → Server → Auth: client id, client secret, issuer, scope. The
provider's app registration needs
`{public server address}/api/oauth2/{provider}/callback` as its redirect URI. The
server builds it from `Host` and `X-Forwarded-Proto`, so behind a proxy it must see
the public host.

The flow is authorization-code + PKCE. The session comes back in the URL
**fragment**: `#auth=lzu_…`, `#mfa=lzu_…`, or `#error=…`. `redirect` must be an
allowed CORS origin. Accounts are matched by the `_external_auths` link first, then
by a verified email; a provider sharing no email is refused. Apple needs
`scope=name email` and posts its callback instead of redirecting.

## MFA

Per account: a TOTP app (SHA-1, 6 digits, 30 s, one step of drift) and ten
single-use recovery codes. Once confirmed, password/OTP sign-in answers
`{ "mfaToken": … }` and `auth-with-mfa` spends it. Recovery codes are a last resort;
when they run out the password reset is the way back. Use MFA for staff/admin
collections, not for consumer sign-up unless the product asks for it.

## Rate limits and mail

| Key | Limit |
| --- | --- |
| one email + one IP | 10 attempts / 15 min |
| one email, any IP | 100 / 15 min |
| one IP | 30 / 15 min |
| mails to one email | 3 / hour |

Over-limit is `429` with `Retry-After`. Counters are in process memory: a restart
clears them, and multiple API nodes keep separate counts. Run one node.

Auth mail needs SMTP. With SMTP off nothing is sent and the token is withheld from
the log; on a dev machine set `LAZYPOCK_DEV_LOG_AUTH_MAIL=true` to log the body.
Configure SMTP in Studio → Server → Mail (see `server-settings.md`).

## API keys vs sessions

`lazypock_…` keys are only for `GET /api/collections` (SDK type generation). They
carry no record id, so `@request.auth.*` is empty, and they cannot read records,
files or logs. They are not admin credentials.

## Auth checklist

- [ ] One auth collection per audience, with a unique `email` (system) and a `name`.
- [ ] `allowSignup`/`allowPasswordReset` decided per collection.
- [ ] `create` rule on the auth collection: `""` for public sign-up, absent for staff.
- [ ] `update` rule `id = @request.auth.id` so people can edit their own profile.
- [ ] SMTP configured before shipping verification/reset; test with a real address.
- [ ] Staff collections: sign-up off, `manage` gated by `role`, MFA recommended.
- [ ] OAuth2 redirect URLs registered at the provider, CORS origin added.
