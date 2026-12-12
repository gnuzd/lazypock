---
title: AI and agents
description: Build a Lazypock backend from a chat — the agent skill, the Studio Assistant, and what both are allowed to touch.
---

Lazypock ships instructions an AI can read before it writes a schema: which field
types exist, how the five rules are evaluated, and how to apply a design. There are
two ways to use them.

## The agent skill

`skills/lazypock/` in the repository is an [Agent Skill](https://agentskills.io):
a `SKILL.md` the agent loads when the task is Lazypock, plus references it opens only
when it needs them.

```
skills/lazypock/
├── SKILL.md                    what Lazypock is, the workflow, hard rules
└── references/
    ├── collections.md          field types, options, relations, design patterns
    ├── rules.md                what each rule means, the filter grammar, gotchas
    ├── auth.md                 auth collections, sessions, OAuth2, MFA, keys
    ├── server-settings.md      SMTP, CORS, storage, realtime, hooks, cron, env
    ├── api.md                  /api routes and response shapes
    ├── apply.md                live gRPC, the backup zip format, UI steps
    └── recipes.md              full social and ecommerce schemas with seeds
```

Install it where your agent looks for skills — copy the folder, do not symlink it
into a repo you later delete:

```sh
# Claude Code, and any agent that reads ~/.claude/skills
mkdir -p ~/.claude/skills && cp -R skills/lazypock ~/.claude/skills/

# pi and other Agent-Skills readers
mkdir -p ~/.agents/skills && cp -R skills/lazypock ~/.agents/skills/
```

Or point the agent at the files directly and let it fetch them:

- `https://raw.githubusercontent.com/gnuzd/lazypock/main/skills/lazypock/SKILL.md`
- `https://raw.githubusercontent.com/gnuzd/lazypock/main/skills/lazypock/references/rules.md`
- …and the rest of `references/` beside it.

A request then reads like “build a social app with Lazypock”: the agent designs the
collections, writes the rules, seeds records, and hands back a backup zip, gRPC calls
or exact Studio steps. It does not invent an admin REST API — there isn’t one.

## The Studio Assistant

Studio has an **Assistant** rail entry. It chats with any OpenAI-compatible
`/chat/completions` endpoint — OpenAI, OpenRouter, Groq, a local gateway — and acts
through the Studio’s own gRPC session, so it can create collections, write records
and change server settings with the same permissions you have in the UI.

Set it up under **Provider**: base URL, model, API key, optional extra headers. The
key is stored in the app’s data directory with `0600` permissions and is never sent
back to the webview. Requests go straight from your Mac to the provider.

What it can do today:

| Area | Actions |
| --- | --- |
| Collections | list, create, update fields/rules/options, rename |
| Records | list, create, update, delete (delete asks first) |
| Mail | read (secrets masked), save SMTP host/port/user/password/sender |
| CORS | read, replace the origin list |
| Auth | read and replace OAuth2 providers |
| Storage | read, update local/S3 |
| Hooks | read, deploy TypeScript (compiled in the app) |
| Realtime | read, toggle |
| Cron | list, create, update, delete, run now, preview |
| Backup | preview, export, import (asks first; `deleteMissing` spelled out) |

Every destructive call shows a native confirmation before it runs. The assistant
cannot read a stored password or secret; it can only replace it.

### What to expect

- The assistant works on the **open project**. Disconnect and the tools have nowhere
  to go.
- It is not a general chat: the provider's model does the reasoning and sees the
  schema it reads through tools, not your whole database.
- Rules are evaluated by the server on every write, so a mistake is rejected on
  save. The assistant is told to verify with `list_collections` rather than assume.
- Long runs stop after a bounded number of tool rounds; ask it to continue.

## Which one to use

Use the **skill** when the agent writes code in your repo or works through the gRPC
API and a backup file. Use the **Studio Assistant** when you want the schema,
settings and seed data changed on the running server without leaving the app. Both
follow the same rule semantics; the skill is the fuller reference.
