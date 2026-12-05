import { api, type Collection, type DeviceInfo, type HealthInfo, type LogEntry, type Project, type RuleSet, type SessionInfo } from "./api";

export type Route = "welcome" | "connect" | "main";
export type Section = "collections" | "logs" | "settings";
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
  toasts = $state<Toast[]>([]);

  constructor() {
    void this.boot();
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

  toast(message: string, kind: "info" | "error" = "info") {
    const id = ++nextToast;
    this.toasts = [...this.toasts, { id, message, kind }];
    setTimeout(() => this.dismiss(id), 3800);
  }

  dismiss(id: number) {
    this.toasts = this.toasts.filter((toast) => toast.id !== id);
  }

  async addProject(name: string, url: string): Promise<Project> {
    this.projects = await api.addProject(name, url);
    const added = this.projects.find((project) => project.name === name.trim());
    if (!added) throw new Error("The project was saved but could not be read back.");
    this.toast(`${added.name} added.`);
    return added;
  }

  async removeProject(url: string) {
    const name = this.projects.find((project) => project.url === url)?.name ?? "Project";
    this.projects = await api.removeProject(url);
    this.toast(`${name} removed.`);
  }

  async open(project: Project) {
    this.project = project;
    this.error = "";
    this.route = "connect";
    await this.check();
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
      this.toast(`This device is enrolled as ${this.session.deviceName}.`);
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
      if (!this.collection || !this.collections.some((c) => c.name === this.collection)) {
        this.collection = this.collections[0]?.name ?? null;
      }
    } catch (error) {
      this.error = String(error);
    } finally {
      this.collectionsLoaded = true;
    }
  }

  show(section: Section) {
    this.section = section;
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
      this.toast(String(error), "error");
    }
  }

  async saveProject(name: string, url: string) {
    const previous = this.project;
    try {
      this.projects = await api.addProject(name, url);
      const saved = this.projects.find((project) => project.name === name.trim());
      if (!saved) throw new Error("The project was saved but could not be read back.");
      this.project = saved;
      this.toast("Project saved.");
      if (!previous || previous.url !== saved.url) {
        this.route = "connect";
        await this.check();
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
      this.toast("The device key was removed.");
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
