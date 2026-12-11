---
title: Rules and access
description: How a collection's rules become Postgres policies, and the filter grammar they share with the API.
---

Every collection has five rules and, on `auth` collections, a sixth (`manage`).
A rule is one of three things:

| Value | Meaning |
| --- | --- |
| absent | Nobody but the owner (the Studio device) |
| `""` (empty string) | Everyone, including anonymous requests |
| a filter | Whoever a matching row passes the filter for |

Rules are not checked in Rust. Saving a collection compiles each rule into a
Postgres policy and rebuilds the table's policies from scratch, so a rule that stops
applying really stops applying.

## How a request is authorised

Each API request runs in one transaction:

```sql
set local request.auth.id = '…';
set local request.auth.email = '…';
set local request.auth.collection_id = '…';
set local request.auth.collection_name = 'users';
set local request.auth.claims = '{…}';
set local request.action = 'list';      -- list | view | create | update | delete
set local role lazypock_authenticated;  -- or lazypock_anon
```

`set local` means every value dies with the transaction, so a pooled connection
never carries one request's identity into the next — it is safe behind PgBouncer in
transaction mode. The three roles are:

| Role | Used for |
| --- | --- |
| owner (the connection's user) | migrations, schema changes, backups, Studio internals — no RLS |
| `lazypock_authenticated` | a request with a valid session for an auth collection |
| `lazypock_anon` | everything else |

Policies are created `to lazypock_anon, lazypock_authenticated` only. The owner
bypasses RLS entirely, which is why every internal path that must see everything
runs as owner and the request path never does.

### Why list and view are separate

Postgres OR-combines permissive policies, so a public `viewRule` would silently
widen a filtered `listRule` if both were plain `SELECT` policies. Both get a
`request.action` guard:

```sql
create policy "lazypock_list" on "posts" for select
  to lazypock_anon, lazypock_authenticated
  using (current_setting('request.action', true) = 'list' and (author = auth.uid()::text));
```

An `update` or `delete` also needs a `SELECT` policy to find the row it is about to
write, so each of those rules gets a second, guarded `SELECT` mirror. A row you may
edit is a row you can find; a row you may not edit is invisible to the write.

`createRule` is the `WITH CHECK` of an `INSERT`, `updateRule` the `USING` **and**
`WITH CHECK` of an `UPDATE`, `deleteRule` the `USING` of a `DELETE`. The `manage`
rule becomes a `FOR ALL` policy, which is how a "manager" can see and change other
people's records in an auth collection.

## Filter grammar

The same grammar is used by rules, by `?filter=` on the API, and by the Studio's
filter box.

```
filter    = expr
expr      = term (("&&" | "||") term)*
term      = group | "(" expr ")"
comparison = operand cmp_op operand
cmp_op    = "=" | "!=" | ">" | ">=" | "<" | "<=" | "~" | "!~"
```

- `&&` binds tighter than `||`: `a && b || c` is `(a && b) || c`. Parenthesise when
  in doubt.
- `~` is a case-sensitive `contains` (`LIKE '%value%'`, with `%` and `_` in the
  value escaped); `!~` is its negation.
- Strings use single or double quotes with `\` escapes: `'it\'s'`. Numbers may be
  negative and fractional. `true`, `false` and `null` are literals.

### Operands

| Operand | Example | Notes |
| --- | --- | --- |
| Field | `title`, `author` | Must exist in the collection; `system` fields (`id`, `created`, `updated`) are allowed |
| Relation | `author.email` | Only in API reads, not in rules — a rule sees one table |
| `@request.auth.id` | | The signed-in record's id; `''` when anonymous |
| `@request.auth.email` | | Masked: see below |
| `@request.auth.collectionId` | | The auth collection's id |
| `@request.auth.collectionName` | | e.g. `users` |
| `@request.auth.<claim>` | `@request.auth.role` | Any other column of the signed-in record |
| `@now` | `expires > @now` | `now()` |

`@request.auth.id != ''` is the idiomatic "signed in" test, because the value is an
empty string, never `null`, for an anonymous request.

### Masked email

An auth collection's `email` column is compared through a mask unless the field's
`emailVisibility` is set or the row is the caller's own. So
`email = @request.auth.email` matches only when the emails really are equal, and a
filter cannot be used to confirm an address. The same mask applies to `sort` and to
returned rows.

### Validation

Rules are dry-run when the collection or its rules are saved: a filter that names a
missing column, compares incompatible types, or uses a relation path is rejected
with the reason, and nothing is written. The API returns `400` for a bad `filter=`
with the same message.

## CORS

Only the origins in the allowlist may make browser requests, and cookie-authenticated
writes must come from one. The allowlist seeds from `LAZYPOCK_ALLOWED_ORIGINS` and
the Studio (Settings → General → Cross-origin requests) overrides it at runtime.
Matching is an exact, case-insensitive comparison of scheme + host + port, with a
trailing slash ignored; there is no subdomain match. One entry, `*`, allows every
origin — it is the one way to open the API to any page.

## What rules do not cover

- **Realtime** publishes the raw row. See the warning in [Realtime](/rest-api/#realtime).
- **File bytes** are checked when served (record view rule, or the library's
  `files.rules`), not when uploaded. A leaked URL therefore stops working as soon as
  the rule stops matching, because the check happens per request.
- **The schema** (`GET /api/collections`) is gated by an API key, not by rules.
