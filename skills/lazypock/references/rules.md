# Rules and access

Rules are the only gate on `/api/*` record requests. They are compiled to Postgres
row-level security policies when a collection is saved; the Rust handler never
re-checks them. If a rule stops applying, the policy no longer exists.

## The three rule values

| Value | Meaning |
| --- | --- |
| absent | Nobody but the owner (the Studio device). An API caller gets `403`/`404`. |
| `""` | Everyone, including anonymous requests. |
| a filter | Whoever a matching row passes the filter for. |

Every collection has `list`, `view`, `create`, `update`, `delete`. `auth`
collections add `manage` (`FOR ALL`), which is how a staff/manager rule can see and
change other people's rows.

**Both `list` and `view` must be set for reads**: the list route uses `list`; get,
expand and writes use `view`. A public `view` with absent `list` is not listable.

**`update` and `delete` also need `view` to locate the row.** A row you may not view
is a row you cannot edit — it answers `404`, not `403`.

## What a request sees

Each request runs in one transaction with local settings:

```sql
set local request.auth.id = '…';
set local request.auth.email = '…';
set local request.auth.collection_id = '…';
set local request.auth.collection_name = 'users';
set local request.auth.claims = '{…}';
set local request.action = 'list';      -- list | view | create | update | delete
set local role lazypock_authenticated;  -- or lazypock_anon
```

Three roles exist: the owner (migrations, backups, Studio internals — no RLS), and
the request roles `lazypock_authenticated` / `lazypock_anon`. Policies are attached
to the two request roles only. `set local` dies with the transaction, so a pooled
connection never leaks identity.

## Filter grammar

The same grammar is used by rules, by `?filter=` on the API and by the Studio's
filter box.

```
filter     = expr
expr       = term (("&&" | "||") term)*
term       = comparison | "(" expr ")"
comparison = operand cmp_op operand
cmp_op     = "=" | "!=" | ">" | ">=" | "<" | "<=" | "~" | "!~"
```

- `&&` binds tighter than `||`; parenthesise anything non-obvious.
- `~` is case-sensitive `contains` (`LIKE '%value%'`, `%`/`_` escaped), `!~` its
  negation.
- Strings: single or double quotes, `\` escapes (`'it\'s'`). Numbers may be negative
  or fractional. `true`, `false`, `null` are literals.
- JSON fields compare only with `null`.

### Operands

| Operand | Example | Notes |
| --- | --- | --- |
| field | `title`, `author` | must exist on this collection; system fields are allowed |
| relation path | `author.email` | API reads only, **never in a rule** |
| `@request.auth.id` | | signed-in record id; `''` when anonymous |
| `@request.auth.email` | | masked (see below) |
| `@request.auth.collectionId` | | the auth collection's id |
| `@request.auth.collectionName` | `users` | |
| `@request.auth.<column>` | `@request.auth.role` | any other column of the signed-in record |
| `@now` | `expires > @now` | `now()` |

`@request.auth.id != ''` is the idiomatic signed-in test: anonymous is the empty
string, never `null`.

### Masked email

An auth collection's `email` is returned and compared through a mask unless the
field has `emailVisibility` or the row belongs to the caller. So
`email = @request.auth.email` only matches a real equality, and a filter cannot be
used to confirm someone's address. This applies to `sort` and returned rows too.

### Validation

A rule is dry-run when the collection is saved. A missing column, incompatible type,
or relation path is rejected and nothing is written. A bad `?filter=` is `400` with
the same message.

## Common policies

| Goal | Rule |
| --- | --- |
| Public read | `list: ""`, `view: ""` |
| Signed-in read | `list: "@request.auth.id != ''"`, `view: "@request.auth.id != ''"` |
| Owner only | `author = @request.auth.id` |
| Members of one collection | `@request.auth.collectionName = 'members'` |
| Role gate | `@request.auth.role = 'admin'` |
| Staff manage (auth collection) | `manage: "@request.auth.role = 'admin'"` |
| Owner writes, public reads | `list`/`view` `""`; `create` `@request.auth.id != '' && author = @request.auth.id`; `update`/`delete` `author = @request.auth.id` |
| Published only | `status = 'published'` |
| Not expired | `expires_at > @now` |
| Own row or public | `visibility = 'public' \|\| author = @request.auth.id` |
| Unique handle on sign-up | `create: ""` on `users`; uniqueness is the field's `unique` flag |

Remember: `create` is checked against the new row (`WITH CHECK`), so write it as
"what the row must look like", e.g. `author = @request.auth.id`, not "who may call".

## What rules do **not** cover

- **Realtime** publishes the raw row to every subscriber with no rules and no masking
  — including `password_hash`/`token_key` on auth collections. Disable with
  `options.realtime: false` unless the rows are public.
- **File reads** are evaluated as an **anonymous** request. A rule that tests
  `@request.auth.id != ''` hides every file. Record files re-check the record's
  `viewRule`; library files use the server-wide `files` read rule.
- **Schema** (`GET /api/collections`) is gated by an API key, not by rules.
- **Cron SQL** runs as the owner, bypassing rules and hooks.
- **Hooks** run after rules allow the write; a hook sees the caller as `auth`.

## CORS (adjacent, not a rule)

Browser requests must come from an allowed origin. The allowlist seeds from
`LAZYPOCK_ALLOWED_ORIGINS` and the Studio setting overrides it. Matching is exact
(scheme + host + port, case-insensitive, trailing slash ignored); `*` alone opens it
to every origin. Cookie-authenticated writes additionally require an allowed
`Origin` (CSRF).

## Debugging a `403`/`404`

1. Is the caller signed in? Check `auth-session`, and that the token belongs to this
   collection's auth collection for auth routes.
2. Does the rule exist at all? Absent (`null` in the Studio) is locked, not public.
3. Does the filter reference a column the caller can see? Hidden columns are not
   filterable and not returned.
4. For `update`/`delete`: does the `view` rule also match the row?
5. For files: the read is anonymous, so caller-dependent rules fail by design.
