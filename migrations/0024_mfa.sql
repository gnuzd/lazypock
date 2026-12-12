-- 0024_mfa.sql
--
-- A second factor for one end-user account: a TOTP shared secret, plus the hashes of
-- its recovery codes. `confirmed` is false between `auth-mfa-enroll` (which returns
-- the secret) and `auth-mfa-confirm` (which proves the authenticator app was set
-- up), so an abandoned enrolment never locks the account out — a half-enrolled
-- record still signs in with its password alone.
--
-- Credential-adjacent: the secret *is* a login. Row-level security is enabled here,
-- with no policy, which is default-deny; only the server's owner connection reads
-- it (see the note in 0002_rls.sql on why FORCE is deliberately absent).
--
-- The secret is stored as-is: it is useless without the database, and encrypting it
-- would need a key the process must hold anyway. `shortcut: plaintext TOTP secret,
-- add a KMS-wrapped key if a database dump must not be enough to impersonate users`.

create table if not exists _mfa (
    id             text        primary key,
    collection_ref text        not null,
    record_ref     text        not null,
    -- Base32, no padding: what an authenticator app understands.
    secret         text        not null,
    -- SHA-256 of each recovery code, so a dump does not hand out bypasses.
    recovery       text[]      not null default '{}',
    confirmed      boolean     not null default false,
    created        timestamptz not null default now(),
    updated        timestamptz not null default now()
);

comment on table _mfa is
    'TOTP second factor per auth record, and the hashes of its recovery codes. Credential-adjacent.';

create unique index if not exists _mfa_record_idx
    on _mfa (collection_ref, record_ref);

alter table _mfa enable row level security;
