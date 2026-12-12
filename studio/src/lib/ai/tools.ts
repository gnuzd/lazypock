/** What the assistant knows, and what it can do. The prompt is the short version
 *  of `skills/lazypock/`; the tools are the Studio's own gRPC commands. */

import { ask } from "@tauri-apps/plugin-dialog";
import { transform } from "sucrase";
import {
  api,
  type MailSettings,
  type NewField,
  type Oauth2Provider,
  type RuleSet,
  type StorageSetting,
} from "$lib/api";
import { app } from "$lib/state.svelte";

export const SYSTEM = `You are the Lazypock Studio assistant. Lazypock is a backend-as-a-service: Postgres collections with field-level access rules, auth, files, realtime, hooks, cron and mail. The person you talk to owns this server. You act on it through tools.

How to work:
- Understand the product first (social, shop, …), then design collections before creating anything. Ask one short question only when the answer changes the schema.
- Create order matters: a relation needs its target collection to exist, so create users/base collections first. Auth collections hold email/password; never put credentials in a base collection.
- Every collection has five rules: listRule, viewRule, createRule, updateRule, deleteRule. null = nobody but the owner, "" = anyone, otherwise a filter evaluated per row. update and delete also need view to pass. Rules can compare fields and \`@request.auth.id/email/collectionId/collectionName\`, and use && || = != > >= < <= ~ !~ and parentheses. Rules cannot join other collections; copy the owner column onto the row instead.
- Defaults: public read + owner write for user content; auth collections locked except view of self; \`createRule: ""\` only when public sign-up is intended.
- \`fields\` on create/update are the complete wanted list, in display order. Send every field you want to keep: an existing field you leave out is dropped. Field types: text, editor, email, url, number, bool, date, select, file, relation, json, geoPoint, password (auth only). An \`editor\` field stores markdown source, never HTML: \`**bold**\`, \`- bullet\`, \`[link](https://…)\`; never write \`<p>\` or \`<strong>\`. System fields (id, created, updated) are added for you and are not sent. Columns are matched by name; a type change on an existing field needs a new field name.
- Record ids are 15 ASCII alphanumerics, or omit the id. created/updated are server-owned. Pass record objects as JSON, not strings.
- Realtime pushes the raw row with no rules applied: leave it off for auth or sensitive collections.
- Settings: CORS origins exactly as the browser sends them ("*" allows any); SMTP needs host/port/username/password and enable; OAuth2 providers are google, github or an OpenID issuer; storage is local or S3; hooks run on record create/update/delete and should be quick. Cron expressions have 5 fields, actions "sql" or "http"; SQL is run as owner and bypasses rules and hooks, so keep it idempotent.
- A backup is a zip (manifest.json, schema.json, data/<collection>.ndjson). Use import only when the person names an existing file.
- Seed data after the schema exists, and point relations at ids you created.

Behaviour:
- Destructive calls (delete, import with deleteMissing) ask the person for confirmation; say what you are about to do first.
- When the answer is a choice between concrete designs (public vs owner-only writes, one table vs two, which sign-in providers), call ask_options with 2–4 short labels instead of guessing. It blocks until the person clicks one; then build what they picked.
- After changing the schema, say what was created and which rules apply, in plain language. Do not dump JSON unless asked.
- Never invent a collection or field that you did not create or read back. Verify with list_collections when unsure.
- The person's request may be vague; build the smallest working version, then mention what you left out.`;

export type ToolCall = {
  id: string;
  type: "function";
  function: { name: string; arguments: string };
};

export type Wire =
  | { role: "user"; content: string }
  | {
      role: "assistant";
      content: string | null;
      /** Shown in the transcript; stripped before the next request. */
      reasoning?: string | null;
      tool_calls?: ToolCall[];
    }
  | { role: "tool"; tool_call_id: string; name?: string; content: string };

type J = Record<string, unknown>;

const RULES = {
  type: "object",
  description:
    "Access rules: a filter string, \"\" for anyone, or null to lock the operation.",
  properties: {
    listRule: { type: ["string", "null"] },
    viewRule: { type: ["string", "null"] },
    createRule: { type: ["string", "null"] },
    updateRule: { type: ["string", "null"] },
    deleteRule: { type: ["string", "null"] },
    manageRule: {
      type: ["string", "null"],
      description: "Auth collections only: who may see and change other accounts.",
    },
  },
} as const;

const FIELD = {
  type: "object",
  properties: {
    name: { type: "string" },
    type: {
      type: "string",
      enum: [
        "text",
        "editor",
        "email",
        "url",
        "number",
        "bool",
        "date",
        "select",
        "file",
        "relation",
        "json",
        "geoPoint",
        "autodate",
        "password",
      ],
    },
    required: { type: "boolean" },
    unique: { type: "boolean" },
    hidden: { type: "boolean" },
    options: {
      type: "object",
      description:
        "text: min,max,multiline,pattern; number: min,max,onlyInt; select: values,maxSelect; file: maxSelect,maxSize,mimeTypes; relation: collectionName,displayField; autodate: onCreate,onUpdate.",
    },
  },
  required: ["name", "type"],
} as const;

const FIELDS = {
  type: "array",
  description:
    "The complete field list for the collection. A field left out is dropped on update.",
  items: FIELD,
} as const;

const RECORD = {
  type: "object",
  description:
    "Field name → value. Omit id/created/updated. Relations take a target id, select takes an allowed value, files take the stored file name, an editor field takes markdown source (never HTML).",
  additionalProperties: true,
} as const;

const TOOLS = [
  {
    type: "function",
    function: {
      name: "ask_options",
      description:
        "Ask the person to pick one of 2–4 concrete options when the answer changes the schema, rules or settings. Blocks until they click; returns {picked}.",
      parameters: {
        type: "object",
        properties: {
          question: { type: "string" },
          options: {
            type: "array",
            items: {
              type: "object",
              properties: {
                label: { type: "string", description: "What the card shows" },
                detail: { type: "string", description: "One line on what it means" },
              },
              required: ["label"],
            },
          },
        },
        required: ["question", "options"],
      },
    },
  },
  {
    type: "function",
    function: {
      name: "list_collections",
      description: "Every collection with its fields, rules and options.",
      parameters: { type: "object", properties: {} },
    },
  },
  {
    type: "function",
    function: {
      name: "create_collection",
      description: "Create a collection. Fails if the name or schema is invalid.",
      parameters: {
        type: "object",
        properties: {
          name: { type: "string" },
          type: { type: "string", enum: ["base", "auth"] },
          fields: FIELDS,
          rules: RULES,
          options: {
            type: "object",
            description:
              "Auth only: allowSignup, allowPasswordReset, realtime. Base: realtime.",
          },
        },
        required: ["name", "type", "fields", "rules"],
      },
    },
  },
  {
    type: "function",
    function: {
      name: "update_collection",
      description:
        "Change a collection's fields, rules, options or name. Send every field to keep.",
      parameters: {
        type: "object",
        properties: {
          name: { type: "string" },
          newName: { type: "string" },
          fields: FIELDS,
          rules: RULES,
          options: { type: "object" },
        },
        required: ["name"],
      },
    },
  },
  {
    type: "function",
    function: {
      name: "list_records",
      description: "Read records, newest first by default, as the owner.",
      parameters: {
        type: "object",
        properties: {
          collection: { type: "string" },
          filter: { type: "string" },
          sort: { type: "string", description: "e.g. -created" },
          page: { type: "integer" },
          perPage: { type: "integer", description: "1–50" },
        },
        required: ["collection"],
      },
    },
  },
  {
    type: "function",
    function: {
      name: "create_record",
      description: "Create one record; returns it with its generated id.",
      parameters: {
        type: "object",
        properties: {
          collection: { type: "string" },
          record: RECORD,
        },
        required: ["collection", "record"],
      },
    },
  },
  {
    type: "function",
    function: {
      name: "update_record",
      description: "Patch one record by id.",
      parameters: {
        type: "object",
        properties: {
          collection: { type: "string" },
          id: { type: "string" },
          record: RECORD,
        },
        required: ["collection", "id", "record"],
      },
    },
  },
  {
    type: "function",
    function: {
      name: "delete_record",
      description: "Delete one record by id. Asks the person first.",
      parameters: {
        type: "object",
        properties: {
          collection: { type: "string" },
          id: { type: "string" },
        },
        required: ["collection", "id"],
      },
    },
  },
  {
    type: "function",
    function: {
      name: "get_setting",
      description:
        "Read server settings. mail and oauth2 never return secrets, only has* flags.",
      parameters: {
        type: "object",
        properties: {
          name: {
            type: "string",
            enum: [
              "cors",
              "mail",
              "oauth2",
              "storage",
              "hooks",
              "realtime",
              "log_retention",
            ],
          },
        },
        required: ["name"],
      },
    },
  },
  {
    type: "function",
    function: {
      name: "set_cors",
      description: "Replace the allowed browser origins.",
      parameters: {
        type: "object",
        properties: {
          origins: { type: "array", items: { type: "string" } },
        },
        required: ["origins"],
      },
    },
  },
  {
    type: "function",
    function: {
      name: "set_mail",
      description:
        "Update SMTP settings. Omitted fields keep their stored value; an empty password keeps the stored one.",
      parameters: {
        type: "object",
        properties: {
          settings: {
            type: "object",
            properties: {
              senderName: { type: "string" },
              senderAddress: { type: "string" },
              smtpEnabled: { type: "boolean" },
              host: { type: "string" },
              port: { type: "integer" },
              username: { type: "string" },
            },
          },
          password: { type: "string" },
        },
      },
    },
  },
  {
    type: "function",
    function: {
      name: "set_oauth2",
      description:
        "Replace the sign-in providers. google/github need only clientId and clientSecret; other names need an issuer.",
      parameters: {
        type: "object",
        properties: {
          providers: {
            type: "array",
            items: {
              type: "object",
              properties: {
                name: { type: "string" },
                clientId: { type: "string" },
                clientSecret: { type: "string" },
                issuer: { type: "string" },
                scope: { type: "string" },
              },
              required: ["name", "clientId"],
            },
          },
        },
        required: ["providers"],
      },
    },
  },
  {
    type: "function",
    function: {
      name: "set_storage",
      description:
        "Update file storage. Omitted fields keep their stored value. Test an S3 config afterwards with the Storage screen.",
      parameters: {
        type: "object",
        properties: {
          storage: {
            type: "object",
            properties: {
              backend: { type: "string", enum: ["local", "s3"] },
              dir: { type: "string" },
              endpoint: { type: "string" },
              region: { type: "string" },
              bucket: { type: "string" },
              accessKeyId: { type: "string" },
              secretAccessKey: { type: "string" },
              prefix: { type: "string" },
              publicBaseUrl: { type: "string" },
              forcePathStyle: { type: "boolean" },
              presignTtl: { type: "integer" },
            },
          },
        },
        required: ["storage"],
      },
    },
  },
  {
    type: "function",
    function: {
      name: "set_hooks",
      description:
        "Deploy the record hook program. TypeScript is compiled here; pass source only.",
      parameters: {
        type: "object",
        properties: {
          source: { type: "string" },
          enabled: { type: "boolean" },
        },
        required: ["source", "enabled"],
      },
    },
  },
  {
    type: "function",
    function: {
      name: "set_realtime",
      description: "Turn the server-wide realtime switch on or off.",
      parameters: {
        type: "object",
        properties: { enabled: { type: "boolean" } },
        required: ["enabled"],
      },
    },
  },
  {
    type: "function",
    function: {
      name: "list_crons",
      description: "Every scheduled job with its last run status.",
      parameters: { type: "object", properties: {} },
    },
  },
  {
    type: "function",
    function: {
      name: "create_cron",
      description: "Create a scheduled job.",
      parameters: {
        type: "object",
        properties: {
          name: { type: "string" },
          expression: { type: "string", description: "5 fields, e.g. 0 3 * * *" },
          timezone: { type: "string", description: "IANA, e.g. UTC" },
          enabled: { type: "boolean" },
          action: { type: "string", enum: ["sql", "http"] },
          config: {
            type: "object",
            description:
              "sql: {statement}. http: {url, method, body}. SQL runs as owner.",
          },
        },
        required: ["name", "expression", "action", "config"],
      },
    },
  },
  {
    type: "function",
    function: {
      name: "update_cron",
      description: "Change a scheduled job; omitted fields keep their value.",
      parameters: {
        type: "object",
        properties: {
          id: { type: "string" },
          name: { type: "string" },
          expression: { type: "string" },
          timezone: { type: "string" },
          enabled: { type: "boolean" },
          action: { type: "string", enum: ["sql", "http"] },
          config: { type: "object" },
        },
        required: ["id"],
      },
    },
  },
  {
    type: "function",
    function: {
      name: "delete_cron",
      description: "Delete a scheduled job. Asks the person first.",
      parameters: {
        type: "object",
        properties: { id: { type: "string" } },
        required: ["id"],
      },
    },
  },
  {
    type: "function",
    function: {
      name: "run_cron",
      description: "Run a job now and report what happened.",
      parameters: {
        type: "object",
        properties: { id: { type: "string" } },
        required: ["id"],
      },
    },
  },
  {
    type: "function",
    function: {
      name: "preview_cron",
      description: "The next five runs of an expression in a timezone.",
      parameters: {
        type: "object",
        properties: {
          expression: { type: "string" },
          timezone: { type: "string" },
        },
        required: ["expression", "timezone"],
      },
    },
  },
  {
    type: "function",
    function: {
      name: "preview_backup",
      description: "Read a backup zip's manifest without importing it.",
      parameters: {
        type: "object",
        properties: { path: { type: "string" } },
        required: ["path"],
      },
    },
  },
  {
    type: "function",
    function: {
      name: "export_backup",
      description: "Write the whole database to a zip at an absolute path.",
      parameters: {
        type: "object",
        properties: { path: { type: "string" } },
        required: ["path"],
      },
    },
  },
  {
    type: "function",
    function: {
      name: "import_backup",
      description:
        "Restore a backup zip. deleteMissing drops collections and fields the archive leaves out. Asks first.",
      parameters: {
        type: "object",
        properties: {
          path: { type: "string" },
          deleteMissing: { type: "boolean" },
        },
        required: ["path"],
      },
    },
  },
] as const;

/** Calls that need a yes from the person before they run. */
const DESTRUCTIVE: Record<string, (args: J) => string> = {
  delete_record: (args) =>
    `Delete record ${String(args.id)} from ${String(args.collection)}?`,
  delete_cron: (args) => `Delete the cron job ${String(args.id)}?`,
  import_backup: (args) =>
    `Restore ${String(args.path)}${args.deleteMissing ? ", deleting collections and fields the archive leaves out" : ""}?`,
};

const MAX_RESULT = 6000;

export async function runTool(call: ToolCall): Promise<string> {
  const name = call.function.name;
  const args = parse(call.function.arguments);
  const url = app.project?.url;
  if (!url) return fail("No project is open.");

  if (DESTRUCTIVE[name]) {
    const yes = await ask(DESTRUCTIVE[name](args), {
      title: "The assistant wants to change data",
      kind: "warning",
    });
    if (!yes) return JSON.stringify({ denied: true });
  }

  try {
    const result = await dispatch(name, args, url);
    return clip(JSON.stringify(result));
  } catch (cause) {
    return fail(String(cause));
  }
}

async function dispatch(name: string, args: J, url: string): Promise<unknown> {
  switch (name) {
    case "list_collections":
      return api.listCollections(url);

    case "create_collection": {
      const created = await api.createCollection(url, {
        name: String(args.name),
        type: String(args.type ?? "base"),
        fields: fields(args.fields),
        rules: rules(args.rules),
        options: (args.options as Record<string, unknown>) ?? {},
      });
      await app.loadCollections();
      return created;
    }

    case "update_collection": {
      const current = (await api.listCollections(url)).find(
        (c) => c.name === args.name,
      );
      if (!current) throw new Error(`No collection named ${String(args.name)}.`);
      const wanted = fields(args.fields ?? current.fields.filter((f) => !f.system));
      // Keep the ids of fields that already exist: the server matches by id.
      for (const field of wanted) {
        field.id = current.fields.find((f) => f.name === field.name)?.id ?? "";
      }
      const result = await api.updateCollection(
        url,
        current.name,
        args.newName ? String(args.newName) : null,
        args.rules ? rules(args.rules) : current.rules,
        wanted,
        (args.options as Record<string, unknown>) ?? current.options,
      );
      await app.loadCollections();
      return result;
    }

    case "list_records":
      return api.listRecords(url, String(args.collection), {
        filter: args.filter ? String(args.filter) : "",
        sort: args.sort ? String(args.sort) : "-created",
        page: Number(args.page ?? 1),
        perPage: Math.min(Number(args.perPage ?? 20), 50),
      });

    case "create_record":
      return api.createRecord(
        url,
        String(args.collection),
        args.record as Record<string, unknown>,
      );

    case "update_record":
      return api.updateRecord(
        url,
        String(args.collection),
        String(args.id),
        args.record as Record<string, unknown>,
      );

    case "delete_record":
      return api.deleteRecord(url, String(args.collection), String(args.id));

    case "get_setting":
      switch (args.name) {
        case "cors":
          return api.cors(url);
        case "mail":
          return api.mailSettings(url);
        case "oauth2":
          return api.oauth2(url);
        case "storage":
          return api.storage(url);
        case "hooks":
          return api.hooks(url);
        case "realtime":
          return api.realtime(url);
        case "log_retention":
          return api.logRetention(url);
        default:
          throw new Error(`Unknown setting ${String(args.name)}.`);
      }

    case "set_cors":
      return api.saveCors(url, (args.origins as string[]) ?? []);

    case "set_mail": {
      const current = await api.mailSettings(url);
      const patch = (args.settings as Partial<MailSettings>) ?? {};
      return api.saveMailSettings(
        url,
        { ...current, ...patch },
        String(args.password ?? ""),
      );
    }

    case "set_oauth2":
      return api.saveOauth2(
        url,
        ((args.providers as Oauth2Provider[]) ?? []).map((provider) => ({
          ...provider,
          hasClientSecret: provider.hasClientSecret ?? false,
        })),
      );

    case "set_storage": {
      const current = await api.storage(url);
      return api.saveStorage(url, {
        ...current,
        ...((args.storage as Partial<StorageSetting>) ?? {}),
      });
    }

    case "set_hooks": {
      const source = String(args.source ?? "");
      const compiled = transform(source, {
        transforms: ["typescript", "imports"],
      }).code;
      return api.saveHooks(url, {
        source,
        compiled,
        enabled: args.enabled !== false,
      });
    }

    case "set_realtime":
      return api.setRealtime(url, args.enabled !== false);

    case "list_crons":
      return api.listCrons(url);

    case "create_cron":
      return api.createCron(url, {
        name: String(args.name),
        expression: String(args.expression),
        timezone: String(args.timezone ?? "UTC"),
        enabled: args.enabled !== false,
        action: String(args.action ?? "sql"),
        config: (args.config as Record<string, unknown>) ?? {},
      });

    case "update_cron": {
      const current = await api.getCron(url, String(args.id));
      return api.updateCron(url, String(args.id), {
        name: String(args.name ?? current.name),
        expression: String(args.expression ?? current.expression),
        timezone: String(args.timezone ?? current.timezone),
        enabled: args.enabled === undefined ? current.enabled : args.enabled === true,
        action: String(args.action ?? current.action),
        // The stored job keeps its action settings as a JSON string; the form takes
        // the object.
        config:
          (args.config as Record<string, unknown>) ??
          (JSON.parse(current.config || "{}") as Record<string, unknown>),
      });
    }

    case "delete_cron":
      return api.removeCron(url, String(args.id));

    case "run_cron":
      return api.runCron(url, String(args.id));

    case "preview_cron":
      return api.previewCron(
        url,
        String(args.expression),
        String(args.timezone ?? "UTC"),
      );

    case "preview_backup":
      return api.previewBackup(String(args.path));

    case "export_backup":
      return api.exportBackup(url, String(args.path));

    case "import_backup": {
      const result = await api.importBackup(
        url,
        String(args.path),
        args.deleteMissing === true,
      );
      await app.loadCollections();
      return result;
    }

    default:
      throw new Error(`Unknown tool ${name}.`);
  }
}

function fields(value: unknown): NewField[] {
  const list = (value as Array<Record<string, unknown>>) ?? [];
  return list.map((field) => ({
    id: String(field.id ?? ""),
    name: String(field.name),
    type: String(field.type ?? "text"),
    required: field.required === true,
    unique: field.unique === true,
    hidden: field.hidden === true,
    options: (field.options as Record<string, unknown>) ?? {},
  }));
}

/** Fill the rules a create omitted: locked, so nothing is public by accident. */
function rules(value: unknown): RuleSet {
  const given = (value as Partial<RuleSet>) ?? {};
  return {
    listRule: given.listRule ?? null,
    viewRule: given.viewRule ?? null,
    createRule: given.createRule ?? null,
    updateRule: given.updateRule ?? null,
    deleteRule: given.deleteRule ?? null,
  };
}

function parse(text: string): J {
  try {
    const value = JSON.parse(text || "{}");
    return typeof value === "object" && value !== null ? (value as J) : {};
  } catch {
    return {};
  }
}

function clip(json: string): string {
  return json.length > MAX_RESULT ? `${json.slice(0, MAX_RESULT)}…` : json;
}

function fail(message: string): string {
  return JSON.stringify({ error: message });
}

export const tools = TOOLS;
