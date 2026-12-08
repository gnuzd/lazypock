import { toast } from "./utils/toast.svelte";
import { api, type Collection, type DeviceInfo, type HealthInfo, type LogEntry, type Project, type RuleSet, type SessionInfo } from "./api";

export type Route = "welcome" | "connect" | "main";
export type Section = "collections" | "gallery" | "logs" | "settings";
export type SettingsPane = "project" | "server" | "device";
export type Step = "checking" | "signing" | "enroll";
export type RuleKey = keyof RuleSet;

export type Toast = { id: number; message: string; kind: "info" | "error" };

let nextToast = 0;

class Studio {
  route = $state<Route>("welcome");
  projects = $state<Project[]>([]);
  loaded = $state(false);
  project = $state<Project | null>(null);
  section = $state<Section>("collections");
  collection = $state<string | null>(null);
  settingsPane = $state<SettingsPane>("project");
  step = $state<Step>("checking");
  health = $state<HealthInfo | null>(null);
  device = $state<DeviceInfo | null>(null);
  session = $state<SessionInfo | null>(null);
  error = $state("");
  busy = $state(false);
  collections = $state<Collection[]>([]);
  collectionsLoaded = $state(false);
  logs = $state<LogEntry[]>([]);

  constructor() {
    void this.boot();
  }

  /// Where HTTP lives: the project URL is the gRPC port, the API answers on its own.
  get apiBase(): string {
    const url = this.project?.url ?? "";
    const port = this.health?.apiPort;
    if (!url || !port) return url;
    try {
      const base = new URL(url);
      base.port = String(port);
      return base.origin;
    } catch {
      return url;
    }
  }

  get currentCollection(): Collection | null {
    return this.collections.find((c) => c.name === this.collection) ?? null;
  }

  async boot() {
    try {
      this.projects = await api.listProjects();
    } catch (error) {
      this.error = String(error);
    }
    this.loaded = true;
  }

  async addProject(name: string, url: string): Promise<Project> {
    this.projects = await api.addProject(name, url);
    const added = this.projects.find((project) => project.name === name.trim());
    if (!added) throw new Error("The project was saved but could not be read back.");
    toast.success(`${added.name} added.`);
    return added;
  }

  async removeProject(url: string) {
    const name = this.projects.find((project) => project.url === url)?.name ?? "Project";
    this.projects = await api.removeProject(url);
    toast.success(`${name} removed.`);
  }

  async open(project: Project) {
    this.project = project;
    this.error = "";
    this.busy = true;
    // No route change yet: an enrolled device signs in and lands on Main, and
    // painting Connect on the way there is a blink. `check` routes only when
    // the device has to act (enroll) or something failed.
    await this.check();
    this.busy = false;
  }

  backToWelcome() {
    this.route = "welcome";
    this.error = "";
  }

  async check() {
    const project = this.project;
    if (!project) return;
    this.step = "checking";
    this.error = "";
    this.health = null;
    this.device = null;
    try {
      this.health = await api.health(project.url);
      this.device = await api.projectDevice(project.url);
      if (this.device) {
        this.step = "signing";
        await this.signIn();
      } else {
        this.step = "enroll";
      }
    } catch (error) {
      this.error = String(error);
    }
    // Connect is for a device that has something to do, or an error to read.
    if (this.route !== "main") this.route = "connect";
  }

  async signIn() {
    const project = this.project;
    if (!project) return;
    this.step = "signing";
    this.busy = true;
    this.error = "";
    try {
      this.session = await api.signIn(project.url);
      this.enterMain();
    } catch (error) {
      this.error = String(error);
      if (/not enrolled/i.test(this.error)) {
        this.device = null;
        this.step = "enroll";
      }
    } finally {
      this.busy = false;
    }
  }

  async enroll(setupToken: string, deviceName: string) {
    const project = this.project;
    if (!project) return;
    this.busy = true;
    this.error = "";
    try {
      this.session = await api.enroll(project.url, setupToken, deviceName);
      this.device = await api.projectDevice(project.url);
      toast.success(`This device is enrolled as ${this.session.deviceName}.`);
      this.enterMain();
    } catch (error) {
      this.error = String(error);
      this.step = "enroll";
    } finally {
      this.busy = false;
    }
  }

  enterMain() {
    this.route = "main";
    this.section = "collections";
    this.settingsPane = "project";
    void this.loadCollections();
  }

  async loadCollections() {
    const project = this.project;
    if (!project) return;
    try {
      this.collections = await api.listCollections(project.url);
      if (this.collection && !this.collections.some((c) => c.name === this.collection)) {
        this.collection = null;
      }
    } catch (error) {
      this.error = String(error);
    } finally {
      this.collectionsLoaded = true;
    }
  }

  show(section: Section) {
    this.section = section;
    // The Collections rail button doubles as "back to the overview".
    if (section === "collections") this.collection = null;
    if (section === "logs") void this.startLogs();
  }

  async startLogs() {
    const project = this.project;
    if (!project) return;
    this.logs = [];
    try {
      await api.watchLogs(project.url, (entry) => {
        this.logs = [...this.logs.slice(-499), entry];
      });
    } catch (error) {
      toast.error(String(error));
    }
  }

  async saveProject(name: string, url: string) {
    const previous = this.project;
    try {
      this.projects = await api.addProject(name, url);
      const saved = this.projects.find((project) => project.name === name.trim());
      if (!saved) throw new Error("The project was saved but could not be read back.");
      this.project = saved;
      toast.success("Project saved.");
      if (!previous || previous.url !== saved.url) {
        this.busy = true;
        await this.check();
        this.busy = false;
      }
    } catch (error) {
      this.error = String(error);
    }
  }

  async forgetDevice() {
    const project = this.project;
    if (!project) return;
    try {
      await api.forgetDevice(project.url);
      this.device = null;
      this.session = null;
      toast.success("The device key was removed.");
    } catch (error) {
      this.error = String(error);
    }
  }

  async disconnect() {
    const project = this.project;
    if (project) await api.signOut(project.url).catch(() => {});
    this.project = null;
    this.session = null;
    this.health = null;
    this.device = null;
    this.collections = [];
    this.collectionsLoaded = false;
    this.logs = [];
    this.error = "";
    this.route = "welcome";
  }
}

export const app = new Studio();
