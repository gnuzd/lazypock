---
title: Backup and restore
description: The archive format, what is exported, and what an import will and will not do.
---

A backup is one zip. It is produced by the Studio (Settings → Import / Export) and
restored from the same place; there is no HTTP route for it.

## The archive

```
lazypock-backup.zip
├── manifest.json            format, version, per-collection row counts
├── schema.json              {"collections": […]} — definitions, no records
├── data/<collection>.ndjson one JSON object per line, one line per record
└── files.ndjson             the media library rows, no bytes
```

`manifest.json` is written first, so the Studio previews an archive by reading one
entry instead of unpacking the whole thing:

```json
{
  "format": "lazypock-archive",
  "version": 1,
  "createdAt": "2026-12-11T10:00:00Z",
  "collections": [{ "name": "posts", "type": "base", "records": 137 }],
  "files": 24
}
```

Export streams: counts first (they go into the manifest), then each collection page
by page. Only one page of one collection is in memory at a time, so a large table is
slow rather than fatal.

## What is in a backup

| Included | Not included |
| --- | --- |
| Collection definitions, fields, rules | File **bytes** — `files.ndjson` holds the rows, not the objects |
| Records, including auth users | `password_hash`, `token_key` — credentials are never exported |
| Media library rows | Server settings (mail, storage, CORS, hooks source, cron jobs) |
| | Logs |

An imported auth user has no password: they must use password reset before they can
sign in again. Files referenced by imported records have no bytes until the blobs
are copied separately — from the same storage backend, or by exporting the files
directory next to the archive.

## Import

The import reads `schema.json` and `data/`, then writes through the same code path a
normal create goes: validation, hooks and rules apply, executed as the owner.
Fields and collections are created and updated to match the archive.

Two rules make it safe:

1. **An import deletes only what it was asked to.** A collection or field the archive
   does not mention is left alone, unless **delete missing** is ticked.
2. **An import never touches the server's own machinery.** `_`-prefixed tables,
   `id`, `created`, `updated` and an auth collection's credential columns are
   reported and skipped, never applied.

The result is a report:

```
collections_created  1
collections_updated  3
records_created      137
records_updated      9
files                24
notes                skipped field "password_hash" in collection "users"
```

`notes` is the list of everything that was deliberately not applied — read it.

## Things to know

- An import into a **different** server re-runs hooks and validates against that
  server's current schema, so a hook that rewrites records changes the restored data.
- `delete_missing` drops collections and fields. It does not drop records: a record
  the archive omits is left where it is.
- The archive is a zip of JSON, not a Postgres dump. It restores data and schema, not
  function definitions, triggers, indexes you added by hand, or the `_sessions` /
  `_logs` history.
- The format is versioned (`"version": 1`). An archive from a newer version is
  refused rather than half-applied.
