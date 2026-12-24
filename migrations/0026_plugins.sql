-- Wasm component plugins, their scoped key/value store, settings and secrets.
--
-- Only the engine's owner role may touch these tables. Everything a plugin can
-- read or write is mediated by the host and scoped by plugin_id. Secrets are
-- stored encrypted by the server (plugin_id is bound as AEAD associated data);
-- the database never sees plaintext plugin secrets from this schema alone.

create table if not exists _plugins (
    id         text primary key,
    name       text not null,
    version    text not null,
    api        integer not null check (api = 1),
    manifest   text not null,
    wasm       bytea not null,
    sha256     text not null,
    signature  bytea,
    enabled    boolean not null default false,
    created    timestamptz not null default now(),
    updated    timestamptz not null default now()
);

create table if not exists _plugin_kv (
    plugin_id  text not null references _plugins(id) on delete cascade,
    key        text not null,
    value      bytea not null,
    updated    timestamptz not null default now(),
    primary key (plugin_id, key)
);

create table if not exists _plugin_settings (
    plugin_id  text not null references _plugins(id) on delete cascade,
    key        text not null,
    value      text not null,
    updated    timestamptz not null default now(),
    primary key (plugin_id, key)
);

create table if not exists _plugin_secrets (
    plugin_id  text not null references _plugins(id) on delete cascade,
    key        text not null,
    value_enc  bytea not null,
    updated    timestamptz not null default now(),
    primary key (plugin_id, key)
);

revoke all on table _plugins, _plugin_kv, _plugin_settings, _plugin_secrets
    from lazypock_anon, lazypock_authenticated;
