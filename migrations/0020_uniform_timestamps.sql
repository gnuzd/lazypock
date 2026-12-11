-- 0020_uniform_timestamps.sql
--
-- Every system table now ends in the same pair: `created` and `updated`, like
-- _collections/_fields and the record tables the DDL builds. The tables added
-- later used `created_at`/`updated_at`, or carried only one of the two; rename
-- and fill in the rest.

alter table _files rename column created_at to created;
alter table _files rename column updated_at to updated;

alter table _external_auths rename column created_at to created;
alter table _external_auths rename column updated_at to updated;

alter table _auth_origins rename column created_at to created;
alter table _auth_origins rename column updated_at to updated;

alter table _otps rename column created_at to created;
alter table _otps rename column updated_at to updated;

alter table _import_snapshots rename column created_at to created;
alter table _file_deletions rename column created_at to created;

-- Append-only tables get `updated` too, so every table reads the same; it stays
-- at the insert time unless something bumps it.
alter table _settings add column if not exists created timestamptz not null default now();
alter table _sessions add column if not exists updated timestamptz not null default now();
alter table _file_outbox add column if not exists updated timestamptz not null default now();
alter table _rt_log add column if not exists updated timestamptz not null default now();
alter table _logs add column if not exists updated timestamptz not null default now();
alter table _audit add column if not exists updated timestamptz not null default now();
alter table _api_keys add column if not exists updated timestamptz not null default now();
alter table _import_snapshots add column if not exists updated timestamptz not null default now();
alter table _file_deletions add column if not exists updated timestamptz not null default now();
alter table _file_refs add column if not exists created timestamptz not null default now();
alter table _file_refs add column if not exists updated timestamptz not null default now();
