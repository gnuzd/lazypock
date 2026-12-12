---
name: lazypock
description: Build apps on a Lazypock backend — design base/auth collections and SQL-filter access rules, seed records, and configure SMTP, CORS, cron jobs, storage, hooks and auth providers. Use when a user asks to build a product (social, ecommerce, SaaS, community, internal tool) with Lazypock, to add collections or rules, to import/export a Lazypock database, or to change Lazypock server settings.
---

# Lazypock

Lazypock is a small backend: collections (tables) with typed fields and per-operation
**rules**, a records REST API, end-user auth, files, realtime SSE, one JavaScript hook
program, cron jobs, and a desktop Studio. Postgres underneath; rules compile to
row-level security policies, so the database enforces access, not the HTTP handler.

Two surfaces, never confuse them:

| Port | Protocol | Used for |
| --- | --- | --- |
| `8000` | HTTP `/api/*` | app traffic: records, auth, files, realtime, health |
| `7700` | gRPC (`proto/studio.proto`) | administration: schema, settings, crons, backup, Studio |

There is **no admin REST API**. Schema and server settings are writable only through
the Studio's gRPC service or a backup import.

## Mental model

- A **collection** is a table. `base` holds app data; `auth` holds people who can sign
  in (it adds `email`, `verified`, `password_hash`, `token_key`).
- Every collection has `id`, `created`, `updated` and up to 100 user fields.
- Each collection has five rules (`list`, `view`, `create`, `update`, `delete`) plus
  `manage` on `auth`. A rule is:
  - **absent** — owner only (the Studio device); the API can do nothing,
  - **`""`** — everyone, including anonymous requests,
  - **a filter expression** — whoever a matching row passes the filter for.
- Rules only see columns of their own collection. Relation paths (`author.email`) work
  in API `filter=`, not in rules.
- The HTTP request carries an optional session token. Without one the caller is
  anonymous; `@request.auth.id != ''` is the idiomatic "signed in" test. A stale
  token is `401`, not anonymous.
- Realtime and file reads have separate, weaker guarantees — read
  [rules.md](references/rules.md) before enabling either.

## Workflow

1. **Design the data model** — list collections, field types, relations, and which
   side owns each relation. Use `references/collections.md` and the patterns in
   `references/recipes.md`.
2. **Write the rules** — for every collection decide list/view/create/update/delete
   explicitly; absent means locked. Start closed, open one operation at a time. Use
   `references/rules.md`.
3. **Choose auth** — one `auth` collection per audience (`users` for customers,
   `members`/`staff` for internal people). Decide sign-up, password reset, OAuth2,
   OTP and MFA. Use `references/auth.md`.
4. **Apply the schema** — pick a path from `references/apply.md`:
   - in the Studio Assistant or over gRPC (live, validates rules immediately),
   - a backup zip (`schema.json` + `data/*.ndjson`) imported in the Studio,
   - click-by-click Studio instructions when no credentials are available.
5. **Seed data** — create records through the same paths; auth records must not carry
   `password_hash` (it is never imported). Passwords are set by `password` on create,
   or by the reset flow.
6. **Configure the server** — SMTP, CORS allowlist, storage, realtime, hooks, cron
   jobs, OAuth2 providers. Use `references/server-settings.md`.
7. **Verify** — read the schema back, run a record list/create as each audience, and
   test the flows the product depends on (sign-up, sign-in, file upload, cron run).

## Hard rules

- Never widen a rule to `""` to "make it work" — that is public, including anonymous.
- Give each auth audience its own collection; a session is scoped to one auth
  collection for its auth routes, but the same token is accepted on every collection
  where the rules let it through.
- `realtime` publishes the raw row with **no rules and no field masking**, including
  `password_hash` on auth collections. Set `options.realtime: false` on anything not
  public.
- File access is evaluated **anonymously**, so a rule testing `@request.auth.id !=
  ''` hides every file. Use rules that do not depend on the caller.
- `autodate` and `password` are not usable as ordinary user fields (`password` is
  reserved to auth collections). `view` collections do not exist.
- A rule naming a missing column or a relation path is rejected on save. Fix the
  field first.
- Cron SQL runs as the database owner, bypassing rules and hooks. Treat it as an
  escape hatch and keep it idempotent; run a single API node.
- Deleting a collection drops its table. There is no undo.

## Apply paths at a glance

| Path | Needs | Best for |
| --- | --- | --- |
| Studio gRPC (Assistant / `CreateCollection`, `SetCors`, …) | enrolled device key | live changes, immediate rule validation |
| Backup zip import | a file the user can pick in Studio | reproducible scaffolds, bulk seeds, moving data |
| Studio UI instructions | a human | demos, locked-down environments |

Full RPC names, the archive layout and the exact payload shapes are in
`references/apply.md`.

## Reference map

- [collections.md](references/collections.md) — field types, options, limits, relations, design patterns
- [rules.md](references/rules.md) — rule semantics, filter grammar, macros, common policies, leak warnings
- [auth.md](references/auth.md) — auth collections, sessions, OTP, MFA, OAuth2, passwords
- [server-settings.md](references/server-settings.md) — SMTP, CORS, storage, realtime, hooks, crons, API keys
- [api.md](references/api.md) — REST routes, envelope, list/filter/sort/expand, files, SSE
- [apply.md](references/apply.md) — gRPC calls, backup zip format, import rules, Studio steps
- [recipes.md](references/recipes.md) — worked social and ecommerce schemas with rules and seeds
