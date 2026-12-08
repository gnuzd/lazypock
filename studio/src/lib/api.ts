import { Channel, invoke } from "@tauri-apps/api/core";

export type Project = { name: string; url: string };
export type HealthInfo = { version: string; configured: boolean; apiPort: number };
export type SessionInfo = { deviceId: string; deviceName: string; expiresAt: number };
export type DeviceInfo = { deviceId: string; deviceName: string; publicKey: string };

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
};

export type RecordRow = Record<string, unknown>;

export type FileItem = {
  id: string;
  /** The stored name; a record `file` field holds exactly this. */
  name: string;
  mime: string;
  size: number;
  width: number | null;
  height: number | null;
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

export type LogEntry = {
  atMs: number;
  level: "info" | "warn" | "error";
  method: string;
  path: string;
  status: number;
  durationMs: number;
  message: string;
};

export const api = {  listProjects: () => invoke<Project[]>("list_projects"),
  addProject: (name: string, url: string) =>
    invoke<Project[]>("add_project", { name, url }),
  removeProject: (url: string) => invoke<Project[]>("remove_project", { url }),
  projectDevice: (url: string) => invoke<DeviceInfo | null>("project_device", { url }),
  forgetDevice: (url: string) => invoke<void>("forget_device", { url }),

  health: (url: string) => invoke<HealthInfo>("health", { url }),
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
  ) => invoke<Collection>("update_collection", { url, name, newName, rules, fields }),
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
  listFiles: async (url: string, page = 1, perPage = 60) =>
    unwrap<FilesPage>(
      await fetch(`${origin(url)}/api/files?page=${page}&perPage=${perPage}`),
    ),
  uploadFile: async (url: string, file: File) => {
    const form = new FormData();
    form.append("file", file);
    return unwrap<FileItem>(
      await fetch(`${origin(url)}/api/files`, { method: "POST", body: form }),
    );
  },

  watchLogs: (url: string, onLog: (entry: LogEntry) => void) => {
    const channel = new Channel<LogEntry>();
    channel.onmessage = onLog;
    return invoke<void>("watch_logs", { url, onEvent: channel });
  },
};

/** A file's absolute URL; `size` asks for a `WxH` WebP copy. */
export function fileSrc(url: string, path: string, size?: string) {
  return `${origin(url)}${path}${size ? `/${size}` : ""}`;
}

/** The server answers `{ code, message, data }`, as every REST route does. */
async function unwrap<T>(response: Response): Promise<T> {
  const body = (await response.json().catch(() => null)) as
    | { message?: string; data?: T }
    | null;
  if (!response.ok || !body) {
    throw new Error(body?.message ?? `${response.status} ${response.statusText}`);
  }
  return body.data as T;
}

function origin(url: string) {
  return url.replace(/\/+$/, "");
}
