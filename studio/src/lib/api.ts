import { Channel, invoke } from "@tauri-apps/api/core";

export type Project = { name: string; url: string };
export type HealthInfo = { version: string; configured: boolean };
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

export type LogEntry = {
  atMs: number;
  level: "info" | "warn" | "error";
  method: string;
  path: string;
  status: number;
  durationMs: number;
  message: string;
};

export const api = {
  listProjects: () => invoke<Project[]>("list_projects"),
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

  watchLogs: (url: string, onLog: (entry: LogEntry) => void) => {
    const channel = new Channel<LogEntry>();
    channel.onmessage = onLog;
    return invoke<void>("watch_logs", { url, onEvent: channel });
  },
};
