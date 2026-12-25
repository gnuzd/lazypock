-- Plugin tables follow the system-table convention: every table has both
-- `created` and `updated` timestamps.

alter table _plugins add column if not exists created timestamptz not null default now();
alter table _plugin_kv add column if not exists created timestamptz not null default now();
alter table _plugin_settings add column if not exists created timestamptz not null default now();
alter table _plugin_secrets add column if not exists created timestamptz not null default now();
