# Collections and fields

A collection is one Postgres table plus its metadata. Two types exist:

| Type | Adds | Use for |
| --- | --- | --- |
| `base` | nothing | content, orders, products, settings rows |
| `auth` | `email`, `verified`, credentials, sessions | people who sign in |

`view` is parsed but rejected: there are no SQL view collections yet.

## Names

Collection and field names are Postgres identifiers, validated once:

- start with a lowercase ASCII letter,
- then letters, digits or `_` (`firstName` is fine; `first_name` is conventional),
- at most 63 bytes, not `_`-prefixed, not `pg_`/`lazypock_` prefixed.

Use plural snake_case for collections (`posts`, `order_items`), bare snake_case for
fields (`author`, `published_at`). A relation field should read as the thing it
points at (`author`, not `author_id`).

## Built-in fields

Every collection has `id` (text, unique), `created` and `updated` (`autodate`).
They are always present, cannot be removed, and are ignored in writes. An `auth`
collection also owns `email`, `verified`, `password_hash`, `token_key`; do not
declare or seed the last two.

## Field types

| Type | Column | Filterable | Main options |
| --- | --- | --- | --- |
| `text` | `text` | yes (text) | `multiline`, `min`, `max`, `pattern`, `autogeneratePattern`, `help` |
| `editor` | `text` | yes | same as text; the column holds **markdown source**, never HTML |
| `email` | `text` | yes | `exceptDomains`, `onlyDomains` |
| `url` | `text` | yes | `exceptDomains`, `onlyDomains` |
| `number` | `double precision`; `bigint` with `onlyInt` | yes | `min`, `max`, `onlyInt` |
| `bool` | `boolean` | yes | — |
| `date` | `timestamptz` | yes | — (send ISO 8601, e.g. `2026-01-31T10:00:00Z`) |
| `select` | `text`, or `text[]` when `maxSelect > 1` | single only | `values`, `maxSelect` |
| `file` | `text`, or `text[]` when `maxSelect > 1` | single only | `maxSize` (bytes), `mimeTypes`, `maxSelect` |
| `relation` | `text`, or `text[]` when `maxSelect > 1` | single only | `collectionName`, `displayField`, `maxSelect` |
| `json` | `jsonb` | only against `null` | `maxSize` |
| `geoPoint` | `jsonb` (`{lon, lat}`) | only against `null` | — |

Not usable as user fields: `autodate` (only the system `created`/`updated`) and
`password` (reserved to auth collections; credentials are managed by the auth
routes). A collection has at most **100** user fields and a field cannot be named
after a system or auth column.

Common flags: `required` (NOT NULL), `unique` (unique index), `hidden` (kept out of
responses and filters), `options.indexed` (plain index for sorting/lookups),
`options.presentable` (the Studio shows it in relation pickers).

Example field list:

```json
[
  { "name": "title", "type": "text", "required": true, "options": { "max": 160 } },
  { "name": "slug", "type": "text", "required": true, "unique": true },
  { "name": "body", "type": "editor" },
  { "name": "status", "type": "select", "required": true,
    "options": { "values": ["draft", "published", "archived"] } },
  { "name": "author", "type": "relation", "required": true,
    "options": { "collectionName": "users", "displayField": "name" } },
  { "name": "cover", "type": "file", "options": { "mimeTypes": ["image/*"] } },
  { "name": "tags", "type": "select", "options": { "values": ["news", "guide"], "maxSelect": 5 } },
  { "name": "published_at", "type": "date" },
  { "name": "meta", "type": "json" }
]
```

## Collection options

`options` is a JSON object, all keys optional:

| Key | Default | Meaning |
| --- | --- | --- |
| `allowSignup` | `true` | `false` closes `POST …/records` with a password, and password sign-up |
| `allowPasswordReset` | `true` | `false` closes `auth-request-password-reset` (`403`) |
| `realtime` | `true` | `false` stops writes emitting realtime events for this collection |

`allowSignup`/`allowPasswordReset` only matter on `auth` collections.

## Relations

A `relation` stores the target record's **id** (or an array of ids). The target
collection is named in `options.collectionName`; `displayField` is only a Studio
convenience. Rules:

- Rules cannot follow a relation (`author.email` is rejected in a rule). If a rule
  needs to test the related record's column, copy it onto this row (denormalise) or
  use a `manage` rule.
- API `filter=` can follow one path for reads (`author.email`), but expansion is the
  normal way to return related data (`?expand=author`).
- Deleting a referenced record is not blocked by the server; delete the dependents
  first or accept dangling ids.

## Design patterns

Start from the audience and the write path. Every collection needs its five rules
decided, even if the answer is "absent" (locked).

**Social / community**

| Collection | Type | Key fields | Rules sketch |
| --- | --- | --- | --- |
| `users` | auth | `name`, `handle` (unique), `bio`, `avatar` (file) | `list`/`view` public; `create` `""` (sign-up); `update` `id = @request.auth.id`; `delete` locked |
| `posts` | base | `author`→users, `body`, `visibility` select, `like_count` number | `list`/`view` `visibility = 'public' \|\| author = @request.auth.id`; `create` `@request.auth.id != '' && author = @request.auth.id`; `update`/`delete` `author = @request.auth.id` |
| `comments` | base | `post`→posts, `author`→users, `body` | `list`/`view` public; `create` signed-in and `author = @request.auth.id`; `update`/`delete` `author = @request.auth.id` |
| `likes` | base | `post`→posts, `user`→users | `list` public; `create` signed-in and `user = @request.auth.id`; `delete` `user = @request.auth.id` |

**Ecommerce**

| Collection | Type | Key fields | Rules sketch |
| --- | --- | --- | --- |
| `customers` | auth | `name`, `phone` | `create` `""`; `update` `id = @request.auth.id`; reads locked or owner-only |
| `products` | base | `title`, `slug`, `price` number, `stock` number, `status` select, `images` file | `list`/`view` `status = 'published'`; writes locked (owner/Studio or `manage` for staff) |
| `carts` | base | `customer`→customers, `status` select | `list`/`view`/`create`/`update`/`delete` `customer = @request.auth.id` |
| `cart_items` | base | `cart`→carts, `product`→products, `quantity` number | Same owner check through `cart` is not possible in a rule; denormalise `customer` onto the row and filter on it |
| `orders` | base | `customer`→customers, `status` select, `total` number, `address` json | `list`/`view` `customer = @request.auth.id`; `create` signed-in; `update`/`delete` locked (staff via a separate `staff` auth collection and `manage`) |
| `order_items` | base | `order`→orders, `product`→products, `unit_price` number, `quantity` number | `customer` denormalised; same owner check |

Denormalising the owner onto child rows is the standard Lazypock move: a rule sees
one table, so `cart_items.customer = @request.auth.id` beats hoping to traverse
`cart.customer`.

**Internal tool** — one `staff` auth collection with `role` select and a `manage`
rule like `role = 'admin'`; every other collection leaves rules absent and exposes
data only through server code or the Studio.

## Checklist before applying

- [ ] Every collection's type is correct (`auth` only for people who sign in).
- [ ] Every field name is a valid identifier and not a system/auth name.
- [ ] Every relation names a collection that exists.
- [ ] Every collection has all five rules decided; absent is a deliberate "locked".
- [ ] `realtime: false` on collections whose rows are not public.
- [ ] Field lengths, select values, file MIME limits and number ranges are set.
- [ ] The seed records include owner ids that actually exist.
