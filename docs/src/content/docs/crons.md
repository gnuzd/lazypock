---
title: Cron jobs
description: Scheduled SQL statements and HTTP calls, with their history.
---

A cron job is a schedule plus an action. Jobs are stored in the database, edited in
the Studio (Settings → Cron), and fired by the server.

| Field | Meaning |
| --- | --- |
| `name` | unique, what the history refers to the job as |
| `expression` | five- or six-field cron expression |
| `timezone` | IANA name, e.g. `Europe/Berlin` |
| `enabled` | paused jobs keep their schedule but do not fire |
| `action` | `sql` or `http` |
| `config` | the action's settings |

## Expressions

A standard cron expression, evaluated **in the job's timezone**, with daylight
saving taken into account:

```
0 3 * * *        03:00 every day
*/15 * * * *     every 15 minutes
0 9 * * mon-fri  09:00 on weekdays
0 0 1 * *        first of the month, midnight
```

Both five-field (`minute hour day month weekday`) and six-field (with seconds)
forms parse. The Studio's editor shows the next runs as you type, so a schedule that
does not parse or never fires is visible before saving.

Next run times are computed when the job is created, whenever it runs, and when it
is edited — never lazily at fire time from a stale value.

## Actions

### SQL

```json
{ "statement": "update posts set featured = false where featured and created < now() - interval '30 days'" }
```

Executed as the **owner**, so RLS does not apply and DDL/DML both work. It runs in a
single `batch_execute` — several statements separated by `;` are fine. There is no
transaction wrapper: if the third statement fails, the first two stay.

### HTTP

```json
{ "url": "https://example.com/hook", "method": "POST", "body": "{\"ping\":true}" }
```

`method` defaults to `GET`. A `2xx` response is a success; anything else is recorded
as an error with the status. The request times out after 30 seconds. There are no
custom headers yet, so an endpoint that needs a token needs it in the URL.

### Hook

`hook` is accepted when the job is saved but cannot run: a record event hook fires
inside a write, not on a schedule. Such a job records an error every time.

## Running

- The server ticks every **20 seconds** and runs up to **20** due jobs per tick.
- Each run records `last_status` (`ok` or `error`), `last_error`,
  `last_duration_ms` and `last_run_at`, and the schedule moves to the next
  occurrence — so a failed run is not retried until the next slot.
- **Run now** in the Studio executes the action immediately and advances the
  schedule exactly as a scheduled run would.
- Other nodes are not locked out: two processes against one database can both claim
  the same due job. Run the server as a single node, or keep jobs idempotent.

## Notes

- A SQL job bypasses rules and hooks. It is the escape hatch, and it is as dangerous
  as it sounds.
- The 20-second tick means a schedule's real firing time can lag by up to a tick.
- History is one row per job — the last run only. There is no run log yet; the
  server log carries one line per run.
