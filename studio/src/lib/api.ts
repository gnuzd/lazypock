import { invoke, type Channel } from "@tauri-apps/api/core";

export type Project = { name: string; url: string };
export type HealthInfo = { version: string; configured: boolean; apiPort: number };

/** Host metrics; byte counts are exact, `cpu` is 0..100. */
export type OverviewInfo = {
  cpu: number;
  memoryUsed: number;
  memoryTotal: number;
  diskUsed: number;
  diskTotal: number;
  uptimeSecs: number;
};
export type SessionInfo = { deviceId: string; deviceName: string; expiresAt: number };
export type DeviceInfo = { deviceId: string; deviceName: string; publicKey: string };

export type AiConfig = {
  /** OpenAI-compatible root, e.g. `https://api.openai.com/v1`. */
  baseUrl: string;
  model: string;
  /** Whether a key is stored; the value never leaves the app. */
  hasKey: boolean;
  /** Extra request headers as a JSON object. */
  headers: string;
};

export type RuleSet = {
  listRule: string | null;
  viewRule: string | null;
  createRule: string | null;
  updateRule: string | null;
  deleteRule: string | null;
};

export type Field = {
  id: string;
  name: string;
  type: string;
  required: boolean;
  unique: boolean;
  system: boolean;
  hidden: boolean;
  options: Record<string, unknown>;
  position: number;
};

export type Collection = {
  id: string;
  name: string;
  type: string;
  /** Auth collections carry their switches here (`allowSignup`, ...). */
  options: Record<string, unknown>;
  rules: RuleSet;
  fields: Field[];
};

export type NewField = {
  /** Empty for a field the collection does not have yet. */
  id: string;
  name: string;
  type: string;
  required: boolean;
  unique: boolean;
  hidden: boolean;
  options: Record<string, unknown>;
};

export type NewCollection = {
  name: string;
  type: string;
  fields: NewField[];
  rules: RuleSet;
  options: Record<string, unknown>;
};

export type RecordRow = Record<string, unknown>;

export type FileRules = {
  /** `null` = nobody but the studio, `""` = everyone, anything else = a filter. */
  read: string | null;
  write: string | null;
};

/** Outgoing auth mail. The password is written but never read back. */
/** Where file bytes live: local disk, or an S3-compatible bucket. */
export type StorageSetting = {
  backend: "local" | "s3";
  /** The local root; empty means the directory the server was started with. */
  dir: string;
  endpoint: string;
  region: string;
  bucket: string;
  accessKeyId: string;
  /** Only ever sent in; the server replies with `hasSecret`. */
  secretAccessKey: string;
  prefix: string;
  /** A bucket or CDN URL reads are sent to; empty means a presigned URL. */
  publicBaseUrl: string;
  forcePathStyle: boolean;
  /** Seconds a presigned read stays valid; 0 turns presigning off. */
  presignTtl: number;
  hasSecret: boolean;
};

export type MailSettings = {
  senderName: string;
  senderAddress: string;
  smtpEnabled: boolean;
  host: string;
  port: number;
  username: string;
  /** Whether a password is stored; the value never leaves the server. */
  hasPassword: boolean;
};

/** A sign-in provider. The endpoints are the server's; only id and secret are set. */
export type Oauth2Provider = {
  /** `google`, `github`, or a name for an issuer-based provider. */
  name: string;
  clientId: string;
  /** Only ever sent in; the server replies with `hasClientSecret`. */
  clientSecret: string;
  hasClientSecret: boolean;
  /** e.g. `https://appleid.apple.com`; empty for google and github. */
  issuer: string;
  /** Space separated; empty takes the provider's default. */
  scope: string;
};

export type Oauth2Settings = {
  providers: Oauth2Provider[];
};

/** A table the server keeps for itself, read-only. */
export type SystemTable = {
  name: string;
  rows: number;
  columns: { name: string; type: string }[];
};

/** A table and its columns, for the SQL editors' completion. */
export type SqlTable = {
  name: string;
  columns: { name: string; type: string }[];
};

/** One statement's outcome; `rows` keeps NULL as `null`. */
export type SqlResult = {
  columns: string[];
  rows: (string | null)[][];
  /** Rows selected, or rows modified by a write. */
  affected: number;
  /** True when the server kept only the first rows. */
  truncated: boolean;
};

export type RunSqlReply = {
  results: SqlResult[];
  durationMs: number;
};

export type HooksSetting = {
  /** The TypeScript the Studio edits and shows back. */
  source: string;
  /** The CommonJS the server runs; empty when the source is already plain JS. */
  compiled: string;
  /** A disabled program is stored but never run. */
  enabled: boolean;
};

export type HookTest = {
  /** False when the program never defined the event's function. */
  handled: boolean;
  /** The record the hook returned; empty when it returned nothing. */
  recordJson: string;
  logs: string[];
};

export type FileItem = {
  id: string;
  /** The stored name; a record `file` field holds exactly this. */
  name: string;
  mime: string;
  size: number;
  /** 0 when the file is not an image. */
  width: number;
  height: number;
  /** Path on the server, e.g. `/api/files/abc.png`. */
  url: string;
};

export type FilesPage = {
  page: number;
  perPage: number;
  totalItems: number;
  items: FileItem[];
};

export type RecordsPage = {
  page: number;
  perPage: number;
  totalItems: number;
  /** One object per record, keyed by column name. */
  items: RecordRow[];
};

/** One stored API key; the raw value is only returned when it is created. */
export type ApiKey = {
  id: string;
  /** RFC 3339, UTC. */
  created: string;
  /** RFC 3339, UTC; `null` when the key does not expire. */
  expiresAt: string | null;
  revoked: boolean;
};

/** One scheduled job. Timestamps are RFC 3339, UTC; `null` when not applicable. */
export type PluginItem = {
  id: string;
  name: string;
  version: string;
  api: number;
  sha256: string;
  enabled: boolean;
  /** The verified manifest TOML. */
  manifest: string;
};

export type CronJob = {
  id: string;
  name: string;
  expression: string;
  timezone: string;
  enabled: boolean;
  /** `http` or `sql`. */
  action: string;
  /** The action's settings, as stored: a JSON object string. */
  config: string;
  /** `ok`, `error`, or `null` before the first run. */
  lastStatus: string | null;
  lastError: string | null;
  lastDurationMs: number | null;
  lastRunAt: string | null;
  nextRunAt: string | null;
  created: string;
  updated: string;
};

/** What the editor saves. Every field is the form's value. */
export type CronInput = {
  name: string;
  expression: string;
  timezone: string;
  enabled: boolean;
  action: string;
  config: Record<string, unknown>;
};

/** One collection as a backup file describes it. */
export type BackupCollection = {
  name: string;
  type: string;
  records: number;
};

/** A backup file's manifest, read before anything is restored. */
export type BackupPreview = {
  /** RFC 3339, UTC. */
  createdAt: string;
  records: number;
  files: number;
  collections: BackupCollection[];
};

export type ImportResult = {
  collectionsCreated: number;
  collectionsUpdated: number;
  recordsCreated: number;
  recordsUpdated: number;
  files: number;
  /** What was left alone, one line each. */
  notes: string[];
};

export type CreatedApiKey = {
  /** The raw key. Shown once, at creation. */
  key: string;
  item: ApiKey;
};

/** One recorded `/api/*` request. */
export type LogRow = {
  id: number;
  method: string;
  path: string;
  status: number;
  durationMs: number;
  ip: string;
  userAgent: string;
  referer: string;
  collection: string;
  /** RFC 3339, UTC. */
  created: string;
  /** RFC 3339, UTC; equals `created` for an untouched log row. */
  updated: string;
};

export type LogsPage = {
  page: number;
  perPage: number;
  totalItems: number;
  items: LogRow[];
};

export type AiDelta = {
  /** The visible answer as it arrives. */
  content?: string;
  /** The model's reasoning, when the provider streams it. */
  reasoning?: string;
};

export const api = {  listProjects: () => invoke<Project[]>("list_projects"),

  aiConfig: () => invoke<AiConfig>("ai_config"),
  /** An empty key keeps the stored one. */
  saveAiConfig: (baseUrl: string, model: string, apiKey: string, headers: string) =>
    invoke<AiConfig>("set_ai_config", { baseUrl, model, apiKey, headers }),
  /** One streamed completion; deltas arrive on `channel`, the whole message returns. */
  aiChat: (body: Record<string, unknown>, channel: Channel<AiDelta>) =>
    invoke<Record<string, unknown>>("ai_chat", { body, channel }),
  addProject: (name: string, url: string) =>
    invoke<Project[]>("add_project", { name, url }),
  removeProject: (url: string) => invoke<Project[]>("remove_project", { url }),
  projectDevice: (url: string) => invoke<DeviceInfo | null>("project_device", { url }),
  forgetDevice: (url: string) => invoke<void>("forget_device", { url }),

  health: (url: string) => invoke<HealthInfo>("health", { url }),
  overview: (url: string) => invoke<OverviewInfo>("overview", { url }),
  enroll: (url: string, setupToken: string, deviceName: string) =>
    invoke<SessionInfo>("enroll", { url, setupToken, deviceName }),
  signIn: (url: string) => invoke<SessionInfo>("sign_in", { url }),
  signOut: (url: string) => invoke<void>("sign_out", { url }),

  listCollections: (url: string) => invoke<Collection[]>("list_collections", { url }),
  createCollection: (url: string, collection: NewCollection) =>
    invoke<Collection>("create_collection", { url, collection }),
  updateCollection: (
    url: string,
    name: string,
    newName: string | null,
    rules: RuleSet,
    fields: NewField[],
    options: Record<string, unknown>,
  ) =>
    invoke<Collection>("update_collection", {
      url,
      name,
      newName,
      rules,
      fields,
      options,
    }),
  deleteCollection: (url: string, name: string) =>
    invoke<boolean>("delete_collection", { url, name }),
  listRecords: (
    url: string,
    collection: string,
    options: { filter?: string; sort?: string; page?: number; perPage?: number } = {},
  ) =>
    invoke<RecordsPage>("list_records", {
      url,
      collection,
      filter: options.filter ?? "",
      sort: options.sort ?? "",
      page: options.page ?? 1,
      perPage: options.perPage ?? 30,
    }),
  getRecord: (url: string, collection: string, id: string) =>
    invoke<RecordRow>("get_record", { url, collection, id }),
  createRecord: (url: string, collection: string, body: RecordRow) =>
    invoke<RecordRow>("create_record", { url, collection, body }),
  updateRecord: (url: string, collection: string, id: string, body: RecordRow) =>
    invoke<RecordRow>("update_record", { url, collection, id, body }),
  deleteRecord: (url: string, collection: string, id: string) =>
    invoke<boolean>("delete_record", { url, collection, id }),

  /** Uploads the library holds: files no record owns yet, newest first. */
  listFiles: (url: string, page = 1, perPage = 60) =>
    invoke<FilesPage>("list_files", { url, page, perPage }),
  uploadFile: async (url: string, file: File) => {
    const bytes = new Uint8Array(await file.arrayBuffer());
    return invoke<FileItem>("upload_file", {
      url,
      filename: file.name,
      mimeType: file.type || "application/octet-stream",
      data: toBase64(bytes),
    });
  },
  /** Removes a library file; the server refuses while a record still names it. */
  deleteFile: (url: string, name: string) => invoke<boolean>("delete_file", { url, name }),
  /** Who may list and read library uploads, and who may upload or delete them. */
  fileRules: (url: string) => invoke<FileRules>("get_file_rules", { url }),
  saveFileRules: (url: string, rules: FileRules) =>
    invoke<FileRules>("set_file_rules", { url, rules }),

  listLogs: (
    url: string,
    page = 1,
    perPage = 100,
    filter: { method?: string; statusClass?: number; collection?: string } = {},
  ) =>
    invoke<LogsPage>("list_logs", {
      url,
      page,
      perPage,
      method: filter.method ?? "",
      statusClass: filter.statusClass ?? 0,
      collection: filter.collection ?? "",
    }),
  /** Streams new rows into `channel` until `unwatchLogs` is called. */
  watchLogs: (url: string, channel: Channel<LogRow>) =>
    invoke<void>("watch_logs", { url, channel }),
  unwatchLogs: () => invoke<void>("unwatch_logs"),
  clearLogs: (url: string) => invoke<number>("clear_logs", { url }),
  logRetention: (url: string) => invoke<number>("log_retention", { url }),
  setLogRetention: (url: string, days: number) =>
    invoke<number>("set_log_retention", { url, days }),
  realtime: (url: string) => invoke<boolean>("realtime", { url }),
  setRealtime: (url: string, enabled: boolean) =>
    invoke<boolean>("set_realtime", { url, enabled }),

  /** Browser origins allowed to call the API; `*` alone allows any. */
  cors: (url: string) => invoke<string[]>("cors", { url }),
  saveCors: (url: string, origins: string[]) =>
    invoke<string[]>("set_cors", { url, origins }),

  /** Where file bytes live; an empty `secretAccessKey` keeps the stored one. */
  storage: (url: string) => invoke<StorageSetting>("storage", { url }),
  saveStorage: (url: string, storage: StorageSetting) =>
    invoke<StorageSetting>("save_storage", { url, storage }),
  /** Writes, reads and removes one probe object; the error names the failed step. */
  testStorage: (url: string, storage: StorageSetting) =>
    invoke<string | null>("test_storage", { url, storage }),

  /** The record-event hooks, as deployed; the next write runs them. */
  hooks: (url: string) => invoke<HooksSetting>("hooks", { url }),
  saveHooks: (url: string, hooks: HooksSetting) =>
    invoke<HooksSetting>("save_hooks", { url, hooks }),
  /** Runs a program once against `recordJson`, writing nothing. */
  testHook: (
    url: string,
    program: string,
    event: string,
    collection: string,
    recordJson: string,
  ) =>
    invoke<HookTest>("test_hook", {
      url,
      program,
      event,
      collection,
      recordJson,
    }),

  /** Outgoing auth mail; an empty `password` keeps the stored one. */
  mailSettings: (url: string) => invoke<MailSettings>("get_mail_settings", { url }),
  saveMailSettings: (url: string, settings: MailSettings, password: string) =>
    invoke<MailSettings>("set_mail_settings", { url, settings, password }),
  /** Sign-in providers; a provider with an empty `clientId` is off. */
  oauth2: (url: string) => invoke<Oauth2Settings>("get_oauth2", { url }),
  saveOauth2: (url: string, providers: Oauth2Provider[]) =>
    invoke<Oauth2Settings>("set_oauth2", { url, providers }),
  /** The internal tables (`_settings`, `_files`, …) with their columns. */
  systemTables: (url: string) =>
    invoke<SystemTable[]>("list_system_tables", { url }),
  sqlSchema: (url: string) => invoke<SqlTable[]>("sql_schema", { url }),
  runSql: (url: string, statement: string) =>
    invoke<RunSqlReply>("run_sql", { url, statement }),

  /** Keys the SDK generator uses to read the schema. */
  listApiKeys: (url: string) => invoke<ApiKey[]>("list_api_keys", { url }),
  /** `expiresInDays` of 0 means the key never expires. */
  createApiKey: (url: string, expiresInDays: number) =>
    invoke<CreatedApiKey>("create_api_key", { url, expiresInDays }),
  revokeApiKey: (url: string, id: string) =>
    invoke<boolean>("revoke_api_key", { url, id }),

  listCrons: (url: string) => invoke<CronJob[]>("list_crons", { url }),
  getCron: (url: string, id: string) => invoke<CronJob>("get_cron", { url, id }),
  createCron: (url: string, job: CronInput) =>
    invoke<CronJob>("create_cron", { url, job }),
  updateCron: (url: string, id: string, job: CronInput) =>
    invoke<CronJob>("update_cron", { url, id, job }),
  removeCron: (url: string, id: string) =>
    invoke<boolean>("delete_cron", { url, id }),
  runCron: (url: string, id: string) => invoke<CronJob>("run_cron", { url, id }),
  /** The next five runs, so the editor shows the schedule it will save. */
  previewCron: (url: string, expression: string, timezone: string) =>
    invoke<string[]>("preview_cron", { url, expression, timezone }),

  listPlugins: (url: string) => invoke<PluginItem[]>("list_plugins", { url }),
  installPlugin: (url: string, manifest: string, wasm: string, signature: string) =>
    invoke<PluginItem>("install_plugin", { url, manifest, wasm, signature }),
  setPluginEnabled: (url: string, id: string, enabled: boolean) =>
    invoke<PluginItem>("set_plugin_enabled", { url, id, enabled }),
  deletePlugin: (url: string, id: string, purgeCollections = false) =>
    invoke<boolean>("delete_plugin", { url, id, purgeCollections }),
  getPluginSetting: (url: string, id: string, key: string) =>
    invoke<string | null>("get_plugin_setting", { url, id, key }),
  setPluginSetting: (url: string, id: string, key: string, value: string) =>
    invoke<string>("set_plugin_setting", { url, id, key, value }),
  setPluginSecret: (url: string, id: string, key: string, value: string) =>
    invoke<boolean>("set_plugin_secret", { url, id, key, value }),
  deletePluginSecret: (url: string, id: string, key: string) =>
    invoke<boolean>("delete_plugin_secret", { url, id, key }),

  /** Reads a backup file's manifest; changes nothing. */
  previewBackup: (path: string) => invoke<BackupPreview>("preview_backup", { path }),
  /** Streams the whole database into `path`; returns the bytes written. */
  exportBackup: (url: string, path: string) =>
    invoke<number>("export_backup", { url, path }),
  /** Restores a backup; `deleteMissing` drops what the file leaves out. */
  importBackup: (url: string, path: string, deleteMissing: boolean) =>
    invoke<ImportResult>("import_backup", { url, path, deleteMissing }),
};

/** Where images load from: the app serves them over gRPC under this scheme. */
export const FILE_SCHEME = "lz://localhost";

/** A file's URL in the webview; `size` asks for a `WxH` WebP copy. */
export function fileSrc(path: string, size?: string) {
  return `${FILE_SCHEME}${path}${size ? `/${size}` : ""}`;
}

/** The IPC channel carries text more cheaply than an array of bytes. */
function toBase64(bytes: Uint8Array) {
  let binary = "";
  for (let at = 0; at < bytes.length; at += 8192) {
    binary += String.fromCharCode(...bytes.subarray(at, at + 8192));
  }
  return btoa(binary);
}
