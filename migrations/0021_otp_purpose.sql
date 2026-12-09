-- 0021_otp_purpose.sql
--
-- `_otps` recorded which collection and record a token belonged to, but not which
-- flow minted it. Every kind of token was therefore interchangeable: a confirmation
-- link mailed to prove an address could be pasted into the password-reset confirm
-- and set a password. `purpose` names the flow, and the confirm lookup leads with it,
-- so a token only ever satisfies the flow that minted it.
--
-- The value is written by the server, never by a client.

alter table _otps
    add column if not exists purpose text not null default 'verification';

comment on column _otps.purpose is
    'The flow that minted the token: verification, password_reset, email_change.';

-- The old unique index cannot tell two flows' tokens apart; replace it in place so
-- there is still exactly one confirm lookup per token.
drop index if exists _otps_token_idx;

create unique index if not exists _otps_token_idx
    on _otps (collection_ref, purpose, password_hash);

comment on index _otps_token_idx is
    'The confirm lookup: one indexed read per token, scoped to its flow.';

-- Re-requesting a flow replaces the previous token, so a record holds one per flow.
create index if not exists _otps_record_purpose_idx
    on _otps (collection_ref, record_ref, purpose);
