-- Refresh-token reuse detection, and a ceiling on a session family's life.
--
-- `rotated_at` separates "replaced by /auth-refresh" from a plain sign-out, because
-- only the former is useful to a thief and only the former is worth revoking a family
-- over. `family_started` is copied unchanged through every rotation, so the absolute
-- age of a family survives without a second table.

alter table _sessions add column if not exists rotated_at timestamptz;
alter table _sessions add column if not exists family_started timestamptz;

update _sessions set family_started = created where family_started is null;
alter table _sessions alter column family_started set default now();
alter table _sessions alter column family_started set not null;

-- The replay lookup: a rotated token replayed after the grace window.
create index if not exists _sessions_rotated_idx on _sessions (rotated_at)
    where rotated_at is not null;
