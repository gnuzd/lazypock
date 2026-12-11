---
title: Hooks
description: One JavaScript program per project, run inside every write.
---

A hook is a single program, stored in the database and run on every create, update
and delete. It can rewrite the record before it lands, or throw to refuse the write.
Studio edits it in TypeScript, tests it against a record, and deploys it without a
restart.

## The contract

The program runs as CommonJS and exports up to three functions:

```js
exports.onRecordCreate = function (event) { /* … */ };
exports.onRecordUpdate = function (event) { /* … */ };
exports.onRecordDelete = function (event) { /* … */ };
```

| Return | Effect |
| --- | --- |
| a record object | store that instead of the one that came in |
| `undefined` / nothing | keep the record as it is |
| throws | refuse the write — the caller gets `400` with the thrown message |

A function that is not exported means "not handled": the write goes through
untouched. Nothing is run in the Studio's dry run either, and the panel says so.

## The event

```json
{
  "event": "record.create",
  "collection": "posts",
  "record": { "title": "Hello", "author": "…" },
  "auth": {
    "id": "…",
    "email": "ada@example.com",
    "collectionId": "…",
    "collectionName": "users",
    "claims": { "id": "…", "email": "…", "role": "admin" }
  }
}
```

For `record.delete`, `record` is `{ "id": "…" }` — there is nothing to rewrite, the
return value is ignored.

`auth` is the caller's identity and is all-empty for an anonymous request. `claims`
holds the signed-in record's columns, which is what the rules read as
`@request.auth.<column>`.

## What the sandbox has

QuickJS, one runtime per run:

| Limit | Value |
| --- | --- |
| Memory | 16 MiB |
| Wall clock | 500 ms, then the run is interrupted |
| Modules | none — no `require`, no imports at runtime |

`console.log`, `info`, `debug`, `warn` and `error` append to the run's log, which
lands in the server log next to the request. `warn` and `error` are prefixed.

There is **no** network, no file system, no `$http`, no `$app` — the JavaScript
built-ins and `JSON` are the whole surface. A hook that needs to reach outside is a
cron job's HTTP action, not a hook.

## Writing it in TypeScript

The Studio's editor accepts TypeScript and strips the types with sucrase before
deploying, so what the server stores is plain CommonJS. The starter file types the
event:

```ts
type Event = {
  event: "record.create" | "record.update" | "record.delete"
  collection: string
  record: Record<string, unknown>
  auth: { id: string; email: string; collectionName: string; claims: Record<string, unknown> }
}

export function onRecordCreate(event: Event): Record<string, unknown> | void {
  return { ...event.record, slug: slugify(String(event.record.title ?? "")) }
}
```

`export function …` becomes `exports.…`, which is exactly what the runtime reads.
Any other syntax the transpiler accepts works; `import` does not, because there is no
module loader at run time.

## Example: stamp a slug and a timestamp

```js
exports.onRecordCreate = function (event) {
  var record = event.record;
  if (!record.slug && record.title) {
    record.slug = String(record.title)
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "-")
      .replace(/^-|-$/g, "");
  }
  return record;
};

exports.onRecordUpdate = exports.onRecordCreate;
```

## Example: refuse a write

```js
exports.onRecordDelete = function (event) {
  if (event.auth.claims.role !== "admin") {
    throw new Error("only an admin may delete a post");
  }
};
```

The caller sees `400 onRecordDelete refused the write: only an admin may delete a
post`.

## Behaviour worth knowing

- **Every write pays for the hook.** A 500 ms hook on a hot collection is a 500 ms
  write. Keep it small, or move the work into a cron job.
- **The hook runs inside the write, before it lands.** A throw aborts the
  transaction: no row, no side effects.
- **Rewriting a system field has no effect** — `id`, `created` and `updated` are set
  by the database after the hook returns.
- **A record created by the Studio or a cron job runs the hook too.** There is no
  bypass, apart from writing SQL directly.
- **A compile error refuses every write.** A program that will not compile is an
  internal error, not a skipped hook: creates, updates and deletes on every
  collection start failing with `500` until it is fixed or the hooks are disabled.

## Testing

The Studio's Event hooks screen picks an event, a collection and a sample record,
and runs the current editor contents against it — in a real sandbox, so a timeout or
a memory blow-up shows up before the deploy. The dry run has no caller: `auth` is
anonymous.
