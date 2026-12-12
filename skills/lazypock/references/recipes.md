# Recipes

Copy a block into `schema.json`, or create the collections one at a time over gRPC /
the Assistant. Then seed records whose ids exist. All rule strings are the exact
filter grammar; `null`/absent is locked, `""` is public.

## Social app

Audience: public profiles, posts with visibility, comments, likes, follows.

### users (auth)

```json
{
  "name": "users", "type": "auth", "options": {},
  "rules": {
    "listRule": "", "viewRule": "", "createRule": "",
    "updateRule": "id = @request.auth.id", "deleteRule": null
  },
  "fields": [
    { "name": "name", "type": "text", "required": true, "options": { "max": 80 } },
    { "name": "handle", "type": "text", "required": true, "unique": true,
      "options": { "pattern": "^[a-z0-9_]{3,20}$" } },
    { "name": "bio", "type": "text", "options": { "multiline": true, "max": 500 } },
    { "name": "avatar", "type": "file", "options": { "mimeTypes": ["image/*"], "maxSize": 2097152 } },
    { "name": "role", "type": "select", "options": { "values": ["member", "moderator"] }, "hidden": true }
  ]
}
```

`createRule: ""` is the public sign-up. `deleteRule` locked: people close their
account through the app, not by deleting the row.

### follows

```json
{
  "name": "follows", "type": "base", "options": { "realtime": true },
  "rules": {
    "listRule": "", "viewRule": "",
    "createRule": "@request.auth.id != '' && follower = @request.auth.id",
    "updateRule": null, "deleteRule": "follower = @request.auth.id"
  },
  "fields": [
    { "name": "follower", "type": "relation", "required": true,
      "options": { "collectionName": "users", "displayField": "handle" } },
    { "name": "following", "type": "relation", "required": true,
      "options": { "collectionName": "users", "displayField": "handle" } }
  ]
}
```

There is no unique pair index, so have the client check before creating a second
follow row.

### posts

```json
{
  "name": "posts", "type": "base", "options": { "realtime": true },
  "rules": {
    "listRule": "visibility = 'public' || author = @request.auth.id",
    "viewRule": "visibility = 'public' || author = @request.auth.id",
    "createRule": "@request.auth.id != '' && author = @request.auth.id",
    "updateRule": "author = @request.auth.id",
    "deleteRule": "author = @request.auth.id"
  },
  "fields": [
    { "name": "author", "type": "relation", "required": true,
      "options": { "collectionName": "users", "displayField": "handle" } },
    { "name": "title", "type": "text", "options": { "max": 200 } },
    { "name": "body", "type": "editor", "required": true },
    { "name": "visibility", "type": "select", "required": true,
      "options": { "values": ["public", "followers", "private"] } },
    { "name": "cover", "type": "file", "options": { "mimeTypes": ["image/*"] } },
    { "name": "tags", "type": "select",
      "options": { "values": ["news", "guide", "question"], "maxSelect": 5 } },
    { "name": "like_count", "type": "number", "options": { "onlyInt": true } }
  ]
}
```

`followers` visibility cannot be expressed in a rule (rules cannot join `follows`).
Either treat it as signed-in-only (`@request.auth.id != ''`) or keep the follower
feed server-side. `like_count` is denormalised; update it from a hook or cron.

### comments / likes

```json
{
  "name": "comments", "type": "base",
  "rules": {
    "listRule": "", "viewRule": "",
    "createRule": "@request.auth.id != '' && author = @request.auth.id",
    "updateRule": "author = @request.auth.id",
    "deleteRule": "author = @request.auth.id"
  },
  "fields": [
    { "name": "post", "type": "relation", "required": true,
      "options": { "collectionName": "posts", "displayField": "title" } },
    { "name": "author", "type": "relation", "required": true,
      "options": { "collectionName": "users", "displayField": "handle" } },
    { "name": "body", "type": "text", "required": true, "options": { "max": 2000 } }
  ]
}
```

```json
{
  "name": "likes", "type": "base",
  "rules": {
    "listRule": "", "viewRule": "",
    "createRule": "@request.auth.id != '' && user = @request.auth.id",
    "updateRule": null,
    "deleteRule": "user = @request.auth.id"
  },
  "fields": [
    { "name": "post", "type": "relation", "required": true,
      "options": { "collectionName": "posts", "displayField": "title" } },
    { "name": "user", "type": "relation", "required": true,
      "options": { "collectionName": "users", "displayField": "handle" } }
  ]
}
```

### Seed

```jsonl
{"id":"u1v2w3x4y5z6a7b","email":"ada@example.com","name":"Ada","handle":"ada","role":"moderator"}
{"id":"a1b2c3d4e5f6g7h","author":"u1v2w3x4y5z6a7b","title":"Hello","body":"First post","visibility":"public","like_count":0}
```

Auth rows seeded without a password cannot sign in until a reset/OAuth2 sign-in. To
give the demo user a password, create the record with `"password": "…"` through the
create path instead of the zip.

## Ecommerce

Audience: customers browse published products, manage a cart and see their orders;
staff write products and orders.

### customers (auth)

```json
{
  "name": "customers", "type": "auth", "options": {},
  "rules": {
    "listRule": null, "viewRule": "id = @request.auth.id", "createRule": "",
    "updateRule": "id = @request.auth.id", "deleteRule": null
  },
  "fields": [
    { "name": "name", "type": "text", "required": true },
    { "name": "phone", "type": "text", "options": { "max": 32 } },
    { "name": "default_address", "type": "json" }
  ]
}
```

### staff (auth)

```json
{
  "name": "staff", "type": "auth", "options": { "allowSignup": false },
  "rules": {
    "listRule": "role = 'admin'", "viewRule": "id = @request.auth.id",
    "createRule": null, "updateRule": "id = @request.auth.id", "deleteRule": null,
    "manageRule": "role = 'admin'"
  },
  "fields": [
    { "name": "name", "type": "text", "required": true },
    { "name": "role", "type": "select", "required": true,
      "options": { "values": ["admin", "ops"] } }
  ]
}
```

`manageRule` lets an admin see and change other staff rows. For product/order
writes, expose them only to `staff` sessions through rules that check
`@request.auth.collectionName = 'staff'` — or, simpler, leave writes locked and let
staff use the Studio.

### products

```json
{
  "name": "products", "type": "base", "options": { "realtime": true },
  "rules": {
    "listRule": "status = 'published'", "viewRule": "status = 'published'",
    "createRule": null, "updateRule": null, "deleteRule": null
  },
  "fields": [
    { "name": "title", "type": "text", "required": true },
    { "name": "slug", "type": "text", "required": true, "unique": true },
    { "name": "description", "type": "editor" },
    { "name": "price", "type": "number", "required": true, "options": { "min": 0 } },
    { "name": "currency", "type": "select", "required": true,
      "options": { "values": ["USD", "EUR", "VND"] } },
    { "name": "stock", "type": "number", "options": { "onlyInt": true, "min": 0 } },
    { "name": "status", "type": "select", "required": true,
      "options": { "values": ["draft", "published", "archived"] } },
    { "name": "images", "type": "file",
      "options": { "mimeTypes": ["image/*"], "maxSelect": 8 } },
    { "name": "meta", "type": "json" }
  ]
}
```

### carts / cart_items

```json
{
  "name": "carts", "type": "base",
  "rules": {
    "listRule": "customer = @request.auth.id", "viewRule": "customer = @request.auth.id",
    "createRule": "@request.auth.id != '' && customer = @request.auth.id",
    "updateRule": "customer = @request.auth.id",
    "deleteRule": "customer = @request.auth.id"
  },
  "fields": [
    { "name": "customer", "type": "relation", "required": true,
      "options": { "collectionName": "customers", "displayField": "name" } },
    { "name": "status", "type": "select", "required": true,
      "options": { "values": ["open", "ordered", "abandoned"] } }
  ]
}
```

```json
{
  "name": "cart_items", "type": "base",
  "rules": {
    "listRule": "customer = @request.auth.id", "viewRule": "customer = @request.auth.id",
    "createRule": "@request.auth.id != '' && customer = @request.auth.id",
    "updateRule": "customer = @request.auth.id",
    "deleteRule": "customer = @request.auth.id"
  },
  "fields": [
    { "name": "cart", "type": "relation", "required": true,
      "options": { "collectionName": "carts" } },
    { "name": "customer", "type": "relation", "required": true,
      "options": { "collectionName": "customers", "displayField": "name" } },
    { "name": "product", "type": "relation", "required": true,
      "options": { "collectionName": "products", "displayField": "title" } },
    { "name": "quantity", "type": "number", "required": true,
      "options": { "onlyInt": true, "min": 1 } },
    { "name": "unit_price", "type": "number", "required": true }
  ]
}
```

`customer` is duplicated onto the line on purpose: a rule sees one table, so
`customer = @request.auth.id` is the only owner check available.

### orders / order_items

```json
{
  "name": "orders", "type": "base", "options": { "realtime": false },
  "rules": {
    "listRule": "customer = @request.auth.id", "viewRule": "customer = @request.auth.id",
    "createRule": "@request.auth.id != '' && customer = @request.auth.id",
    "updateRule": null, "deleteRule": null
  },
  "fields": [
    { "name": "customer", "type": "relation", "required": true,
      "options": { "collectionName": "customers", "displayField": "name" } },
    { "name": "number", "type": "text", "required": true, "unique": true },
    { "name": "status", "type": "select", "required": true,
      "options": { "values": ["pending", "paid", "shipped", "cancelled"] } },
    { "name": "total", "type": "number", "required": true },
    { "name": "address", "type": "json", "required": true }
  ]
}
```

```json
{
  "name": "order_items", "type": "base",
  "rules": {
    "listRule": "customer = @request.auth.id", "viewRule": "customer = @request.auth.id",
    "createRule": "@request.auth.id != '' && customer = @request.auth.id",
    "updateRule": null, "deleteRule": null
  },
  "fields": [
    { "name": "order", "type": "relation", "required": true,
      "options": { "collectionName": "orders", "displayField": "number" } },
    { "name": "customer", "type": "relation", "required": true,
      "options": { "collectionName": "customers" } },
    { "name": "product", "type": "relation", "required": true,
      "options": { "collectionName": "products", "displayField": "title" } },
    { "name": "quantity", "type": "number", "required": true, "options": { "onlyInt": true } },
    { "name": "unit_price", "type": "number", "required": true }
  ]
}
```

Order status changes belong to staff. Options: run them from the Studio, or add a
`staff` check to `updateRule` — but a rule cannot tell "the caller is staff" from a
`customers` session unless `manageRule`/a role column on `customers` exists. A
common compromise: `updateRule: ""` is **wrong**; instead keep it locked and drive
fulfilment from a cron/hook SQL statement or the Studio.

### Seed

```jsonl
{"id":"p1r2o3d4u5c6t7s","title":"Linen shirt","slug":"linen-shirt","price":49,"currency":"USD","stock":12,"status":"published","meta":{"material":"linen"}}
{"id":"p2r3o4d5u6c7t8s","title":"Wool cap","slug":"wool-cap","price":25,"currency":"USD","stock":30,"status":"published"}
{"id":"c1u2s3t4o5m6e7r","name":"Grace","phone":"+15550100"}
```

## Cron examples

```json
{ "name": "unfeature-old", "expression": "0 3 * * *", "timezone": "UTC",
  "enabled": true, "action": "sql",
  "config": { "statement": "update posts set featured = false where featured and created < now() - interval '30 days'" } }

{ "name": "abandon-carts", "expression": "0 */6 * * *", "timezone": "UTC",
  "enabled": true, "action": "sql",
  "config": { "statement": "update carts set status = 'abandoned' where status = 'open' and updated < now() - interval '2 days'" } }

{ "name": "ping-status", "expression": "*/15 * * * *", "timezone": "UTC",
  "enabled": true, "action": "http",
  "config": { "url": "https://status.example.com/ping", "method": "POST", "body": "{\"app\":\"shop\"}" } }
```

Cron SQL bypasses rules and hooks; keep it idempotent. The HTTP action has no custom
headers — put a token in the URL.

## Hook example

Stamps a slug and refuses a non-owner delete. Deploy both `source` and `compiled`.

```ts
type Event = {
  event: "record.create" | "record.update" | "record.delete"
  collection: string
  record: Record<string, unknown>
  auth: { id: string; email: string; collectionName: string; claims: Record<string, unknown> }
}

export function onRecordCreate(event: Event): Record<string, unknown> {
  const record = event.record
  if (!record.slug && record.title) {
    record.slug = String(record.title).toLowerCase()
      .replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "")
  }
  return record
}
```

The server version is the same code with `exports.onRecordCreate = function (event) {…}`.

## Launch checklist

- [ ] Every collection's five rules are deliberate; nothing public unless intended.
- [ ] Auth collections and their audience are separated; sign-up switches set.
- [ ] SMTP configured, verification/reset tested end to end.
- [ ] CORS origins are the real app origins (no `*` with cookies).
- [ ] `realtime: false` on auth/order-like collections.
- [ ] Files: MIME/size limits set; read rule does not depend on the caller.
- [ ] Cron expressions previewed; SQL is idempotent; one API node.
- [ ] Hooks tested against a sample; no long work inside a write.
- [ ] Seed ids exist and relations point at them.
