# Applying a design

Three paths. Choose the one the user can actually complete; all three end in the same
server-side validation.

1. **Live over the Studio's gRPC** — the Assistant screen, or a script driving the
   Studio's Tauri commands / gRPC service with an enrolled device key.
2. **A backup zip imported in Studio** — for a reproducible scaffold or a bulk seed.
3. **Studio UI instructions** — when no key or file path is available.

There is no admin REST route. Do not try `POST /api/collections`.

## 1. Live over gRPC

Admin calls need a **Studio session**: the device enrolls once with the one-time setup
token (`Enroll`), keeps an Ed25519 private key, then mints a 15-minute session by
signing `nonce\nurl\ntimestamp` (`Nonce` → `Session`). Every call carries
`authorization: Bearer <session>` metadata. Port is `7700` and the transport is
plaintext h2c unless a TLS terminator sits in front.

If you are working from inside Lazypock's Studio Assistant, you do not manage keys:
the app already holds them and exposes the same calls as tools. If you are an
external agent, ask the operator to run the steps in the Studio, or to import a zip.

### RPC catalog

| Area | Calls |
| --- | --- |
| Health / host | `Health`, `Overview` |
| Collections | `ListCollections`, `CreateCollection`, `UpdateCollection` |
| Records | `ListRecords`, `GetRecord`, `CreateRecord`, `UpdateRecord`, `DeleteRecord` |
| Files | `ListFiles`, `UploadFile`, `ReadFile`, `DeleteFile`, `GetFileRules`, `SetFileRules` |
| Mail | `GetMailSettings`, `SetMailSettings` |
| OAuth2 | `GetOauth2`, `SetOauth2` |
| CORS / realtime / storage | `GetCors`/`SetCors`, `GetRealtime`/`SetRealtime`, `GetStorage`/`SetStorage`/`TestStorage` |
| Hooks | `GetHooks`, `SetHooks`, `TestHook` |
| Cron | `ListCrons`, `GetCron`, `CreateCron`, `UpdateCron`, `DeleteCron`, `RunCron`, `PreviewCron` |
| Backup | `ExportBackup` (stream out), `ImportBackup` (stream in) |
| Keys / logs / system | `ListApiKeys`/`CreateApiKey`/`RevokeApiKey`, `ListLogs`/`WatchLogs`/`ClearLogs`, `ListSystemTables` |

`GetX` for a setting with a secret returns only a `has…` flag; send the secret to
change it.

### Create a collection

Proto `Collection`:

```json
{
  "name": "posts",
  "type": "base",
  "optionsJson": "{\"realtime\":false}",
  "rules": {
    "listRule": "",
    "viewRule": "",
    "createRule": "@request.auth.id != '' && author = @request.auth.id",
    "updateRule": "author = @request.auth.id",
    "deleteRule": "author = @request.auth.id"
  },
  "fields": [
    { "name": "title", "type": "text", "required": true, "options": { "max": 160 } },
    { "name": "author", "type": "relation", "required": true,
      "options": { "collectionName": "users", "displayField": "name" } },
    { "name": "body", "type": "editor" }
  ]
}
```

Notes:

- `optionsJson` is the collection options as a **string**; omit it to keep the
  current value on update.
- `rules` keys are camelCase. `null`/omitted means **locked**, `""` means public.
  `manageRule` exists on auth collections.
- Field keys: `name`, `type`, `required`, `unique`, `hidden`, `options`, `position`.
  Do not send `system` fields; they are ignored. A field without an `id` is new.
- `UpdateCollection` matches fields by `id`: a missing id adds a field, an id not
  listed **drops** it, and a changed `name` renames. Type/flags of an existing field
  are ignored (a column type cannot change in place). `newName` renames the
  collection. There is no delete-collection RPC in this version — use an import with
  `deleteMissing`, or drop the table as owner.
- `CreateRecord` body is a JSON object string. It supports an explicit `id` of
  **15 ASCII alphanumeric characters**; omit it for a generated one. `created` and
  `updated` are server-owned.

The Studio's Tauri commands accept friendlier shapes (an `options` object instead of
`optionsJson`); the Assistant uses those. Either way the server validates rules
against the collection's own fields before running DDL.

### Server settings payloads

```json
// SetCors
{ "origins": ["https://app.example.com", "http://localhost:5173"] }

// SetMailSettings (password sent separately; empty keeps the stored one)
{ "senderName": "Acme", "senderAddress": "no-reply@example.com",
  "smtpEnabled": true, "host": "smtp.example.com", "port": 587,
  "username": "no-reply@example.com" }

// SetOauth2 — the list is the whole configuration; a provider left out is removed
{ "providers": [
  { "name": "google", "clientId": "…", "clientSecret": "…", "issuer": "", "scope": "" },
  { "name": "apple", "clientId": "…", "clientSecret": "…",
    "issuer": "https://appleid.apple.com", "scope": "name email" }
] }

// CreateCron
{ "name": "nightly-cleanup", "expression": "0 3 * * *", "timezone": "UTC",
  "enabled": true, "action": "sql",
  "config": { "statement": "update posts set featured = false where created < now() - interval '30 days'" } }
```

`SetStorage` fields: `backend` (`local`/`s3`), `dir`, `endpoint`, `region`,
`bucket`, `accessKeyId`, `secretAccessKey` (empty keeps stored), `prefix`,
`publicBaseUrl`, `forcePathStyle`, `presignTtl`. Call `TestStorage` before saving an
S3 config.

`SetHooks` takes `{source, compiled, enabled}`. `source` is what the editor shows;
`compiled` is the CommonJS the sandbox runs (TypeScript stripped with a transpiler,
`export function` → `exports.…`).

## 2. Backup zip

One zip. The importer reads `manifest.json` first, then `schema.json`, then the data.

```
lazypock-backup.zip
├── manifest.json            format, version, per-collection counts
├── schema.json              {"collections": [ … ]}
├── data/<collection>.ndjson one JSON object per line
└── files.ndjson             media-library rows (optional, no bytes)
```

### manifest.json

```json
{
  "format": "lazypock-archive",
  "version": 1,
  "createdAt": "2026-12-11T10:00:00Z",
  "collections": [{ "name": "posts", "type": "base", "records": 137 }],
  "files": 0
}
```

`format` must be exactly `lazypock-archive` and `version` may not exceed 1.

### schema.json

```json
{ "collections": [
  {
    "name": "posts",
    "type": "base",
    "options": { "realtime": false },
    "rules": {
      "listRule": "",
      "viewRule": "",
      "createRule": "@request.auth.id != '' && author = @request.auth.id",
      "updateRule": "author = @request.auth.id",
      "deleteRule": "author = @request.auth.id"
    },
    "fields": [
      { "name": "title", "type": "text", "required": true, "options": { "max": 160 } },
      { "name": "author", "type": "relation", "required": true,
        "options": { "collectionName": "users", "displayField": "name" } }
    ]
  }
] }
```

Field `unique` is the key (not `unique: true` on `options`). Omit system fields and
auth credential columns; the importer skips them if present and notes it.

### data/<collection>.ndjson

One JSON object per line. **Each record needs an `id`** of 15 ASCII alphanumeric
characters (generate them; the importer skips an id-less row). `created`/`updated`
are removed and rewritten. Relations hold target ids, files hold stored file names.

```jsonl
{"id":"a1b2c3d4e5f6g7h","title":"Hello","author":"u1v2w3x4y5z6a7b","created":"2026-01-01T00:00:00Z"}
{"id":"b2c3d4e5f6g7h8i","title":"Second","author":"u1v2w3x4y5z6a7b"}
```

Do **not** put `password_hash` or `token_key` in an auth record; credentials are never
imported. To seed a demo sign-in, use a `password` field in the record (it is hashed
by the create path) or rely on the reset/OAuth2 flow.

### Import behaviour

- Collections/fields the archive omits are **kept** unless `deleteMissing` is ticked.
  With it on, user collections and fields absent from the archive are dropped;
  records the archive omits are never deleted.
- `_`-prefixed tables, `id`/`created`/`updated`, and auth credential columns are
  skipped and reported in `notes`.
- Records go through the same validation and hooks as a normal write, as the owner.
  Read `notes`; it lists everything not applied.
- On a different server the hooks there run and may rewrite the seeded rows.
- File bytes are not in the archive (`files.ndjson` is rows only).

### Producing it

```sh
mkdir -p build/data
# write build/manifest.json, build/schema.json, build/data/*.ndjson
(cd build && zip -qr ../lazypock-backup.zip manifest.json schema.json data)
```

In the Studio: Settings → Import / Export → choose the zip → review the manifest →
Import (tick "delete missing" only when the archive is the full intended schema).

## 3. Studio UI steps

| Task | Where | What to do |
| --- | --- | --- |
| Create a collection | Collections → `+` | Name, type `base`/`auth`, add fields in order, set the five rules, Save |
| Edit rules | Collections → collection → Rules | Each operation is a filter expression or empty; Save |
| Turn off realtime | collection → Fields/options | Realtime switch off |
| Allow sign-up | auth collection → Fields | Allow sign-up switch |
| Seed records | Records | Create record, fill fields, Save |
| Import a database | Settings → Import / Export | Pick zip, read the manifest, Import |
| Export | Settings → Import / Export | Download zip |
| SMTP | Settings → Server → Mail | Host, port, user, password, sender, enable, Save |
| CORS | Settings → Server → General | Add each origin exactly as the browser sends it |
| Storage | Settings → Server → Storage | Local or S3; Test; Save |
| OAuth2 | Settings → Server → Auth | Add provider, client id/secret, issuer, scope; copy callback URL |
| Cron | Settings → Cron | New job, expression, timezone, action, config; Run now to test |
| Hooks | Event hooks | Write TypeScript, Run against a sample, Deploy |
| API key | Settings → API keys | Create, copy once |

## Verifying the apply

1. `ListCollections` (or the Collections screen) shows the fields and rules you
   intended; a rejected rule means the field name/type is wrong.
2. Call `GET /api/collections/{c}/records` **without** a token — only what should be
   public comes back.
3. Sign in as a real user and repeat: the owner-scoped filters return only their rows.
4. `POST` / `PATCH` as that user, then as another user, then anonymously.
5. If SMTP is on, run a real sign-up + verification; if cron is used, `RunCron` and
   read `last_status`.
6. If realtime is on, confirm the collection is safe to publish raw rows.
