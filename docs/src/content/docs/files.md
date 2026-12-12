---
title: Files and images
description: Uploads, record fields, variants, storage backends and who may read what.
---

A file lives in the media library or in a record field. In both cases the record
holds the file **name**; the bytes are fetched from a URL. A record field typed
`file` with `maxSelect > 1` holds an array of names.

## Upload

```sh
curl -F file=@cat.png \
     -F collection=posts -F record=9x2… -F field=cover \
     -H 'Authorization: Bearer …' \
     localhost:8000/api/files
```

- `file` is required and may be at most **32 MiB**.
- Send `collection`, `record` and `field` together to attach it to that field, or
  none of them for a library upload. Two of three is a `400`.
- The response is `{id, name, mime, size, width, height, url}`.

Stored under `{files dir}/{collection-or-_library}/{id}.{ext}`. The extension keeps
its last ten alphanumeric characters, lowercased; the name itself is generated, so an
upload cannot choose its path.

## Serve

```
/api/files/{name}                                  library file
/api/files/{collection}/{record}/{field}/{name}    record file
…/{size}                                           a variant
```

`{size}` is `WxH`, each side 1–4000: `400x400`, `1200x630`. The first request builds
a WebP copy cropped to exactly that size (a centre crop, so `400x400` and `400x800`
differ) and caches it; the original keeps its own MIME type. Variants inherit the
same access check.

With an S3 backend that has a public base URL or presigning enabled, the route
answers `307` to the object's own URL instead of streaming the bytes. Presigned URLs
expire after the configured TTL (default 15 minutes, at most 7 days).

## Who may read

| Kind | Check |
| --- | --- |
| Library file | the `files` setting's **read** rule, evaluated per file row; absent = Studio only, `""` = everyone |
| Record file | the record's `viewRule`, **and** the field must still hold that name |
| Upload / delete library file | the `files` setting's **write** rule |

The short `/api/files/{name}` path serves library files only, so it can never walk
around a collection rule.

:::caution
File reads are evaluated as an **anonymous** request, signed in or not. A rule that
tests `@request.auth.id != ''` therefore hides the file from everyone, and a record
whose `viewRule` requires a session exposes no files either. Service media with rules
that do not depend on the caller.
:::

Delete refuses while any record still names the file (`the file is still in use`).
Bytes are removed from storage by a queue that retries with a backoff, so a failed
delete leaves the row gone and the object to be retried — never a row pointing at
missing bytes.

## Storage backends

Configured in the Studio (Settings → Server → Storage) and applied without a restart. The
setting wins over `LAZYPOCK_FILES_DIR`.

**Local disk** — a directory, default `files`. The directory must be writable by the
server process; it is the only backend that requires no credentials.

**S3-compatible** — endpoint, region, bucket, access key id, secret access key,
prefix, and two switches: a **public base URL** (a CDN in front of the bucket) and
**force path style** (what MinIO and R2 want). Leave the secret empty to keep the
stored one.

| Field | Notes |
| --- | --- |
| `presignTtl` | seconds; `0` turns presigning off |
| `prefix` | object key prefix, e.g. `acme/` |

**Test** writes, reads and removes one object with the form's values before saving
them, so a broken configuration is rejected instead of stored.

Switching backends does not move existing bytes: rows keep pointing at their old
storage path. Copy the files across before switching, or read them while the old
backend is still configured.

## Presets

There are no named image presets in this version — a preset is just the size suffix.
`cover.png` and `cover.png/400x400` are the same picture, one resized, and a client
needs no second vocabulary for it.

## Limits

| Limit | Value |
| --- | --- |
| Upload size | 32 MiB (HTTP route), the same plus framing over gRPC |
| Variant side | 1–4000 px |
| Extension | at most 10 characters |
| Variants per file | one per distinct size requested |
