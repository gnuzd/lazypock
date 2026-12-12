<script lang="ts">
  import { z } from "zod";
  import {
    Check,
    Copy,
    KeyRound,
    Plus,
    RefreshCw,
    Server,
    Trash2,
  } from "@lucide/svelte";
  import {
    api,
    type FileRules,
    type MailSettings,
    type Oauth2Provider,
    type SystemTable,
  } from "$lib/api";
  import ApiKeys from "$lib/components/ApiKeys.svelte";
  import Backup from "$lib/components/Backup.svelte";
  import Cron from "$lib/components/Cron.svelte";
  import RuleField from "$lib/components/RuleField.svelte";
  import SettingRow from "$lib/components/SettingRow.svelte";
  import SettingsCard from "$lib/components/SettingsCard.svelte";
  import Dropdown from "$lib/components/ui/Dropdown.svelte";
  import { app } from "$lib/state.svelte";
  import { toast } from "$lib/utils/toast.svelte";
  import { createForm } from "$lib/utils/form.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import Input from "$lib/components/ui/Input.svelte";
  import Badge from "$lib/components/ui/Badge.svelte";
  import Switch from "$lib/components/ui/Switch.svelte";
  import Storage from "$lib/components/Storage.svelte";

  /** The Server pane's own tabs. Stubs until each feature lands. */
  type ServerTab =
    | "general"
    | "mail"
    | "auth"
    | "system"
    | "storage"
    | "keys"
    | "backup"
    | "cron"
    | "sql";

  const SERVER_TABS: readonly [ServerTab, string][] = [
    ["general", "General"],
    ["mail", "Mail"],
    ["auth", "Auth"],
    ["storage", "Storage"],
    ["keys", "API keys"],
    ["backup", "Import / Export"],
    ["cron", "Cron"],
    ["system", "System"],
    ["sql", "SQL console"],
  ];

  let serverTab = $state<ServerTab>("general");

  // Settings reads best as a bounded column; centering keeps it from hugging
  // the left of a wide window.
  const FRAME = "mx-auto w-full max-w-[880px]";

  const form = createForm(
    z.object({
      name: z.string().trim().min(1, "Give the project a name."),
      url: z.string().trim().min(1, "Give the server an admin URL."),
    }),
    { name: app.project?.name ?? "", url: app.project?.url ?? "" },
    {
      onSubmit: async (values) => {
        const url = /^https?:\/\//i.test(values.url)
          ? values.url
          : `https://${values.url}`;
        await app.saveProject(values.name, url);
      },
    },
  );

  async function checkHealth() {
    if (!app.project) return;
    try {
      app.health = await api.health(app.project.url);
      toast.success("Server is reachable.");
    } catch (cause) {
      toast.error(String(cause));
    }
  }

  let rules = $state<FileRules | null>(null);
  let realtime = $state<boolean | null>(null);
  // One origin per line in the box; the server takes a list.
  let corsOrigins = $state<string | null>(null);
  let mail = $state<MailSettings | null>(null);
  // Port and password are drafts: both are strings in the form, the server takes
  // a number, and an empty password means "keep the stored one".
  let mailPort = $state("");
  let mailPassword = $state("");
  // Sign-in providers, as stored: nothing is shown until one is added.
  let oauth2 = $state<Oauth2Provider[] | null>(null);
  let adding = $state("google");
  let systemTables = $state<SystemTable[] | null>(null);
  let saving = $state(false);

  async function loadOauth2() {
    if (!app.project) return;
    try {
      oauth2 = providerRows(await api.oauth2(app.project.url));
    } catch (cause) {
      toast.error(String(cause));
    }
  }

  /**
   * The providers the server knows how to reach. A name picked here is also the
   * route: `auth-oauth2/{name}`, and for the two built-ins the endpoints.
   */
  const PRESETS = [
    { name: "google", label: "Google" },
    { name: "github", label: "GitHub" },
    {
      name: "apple",
      label: "Apple",
      issuer: "https://appleid.apple.com",
      scope: "name email",
    },
    {
      name: "microsoft",
      label: "Microsoft",
      issuer: "https://login.microsoftonline.com/common/v2.0",
    },
    {
      name: "keycloak",
      label: "Keycloak",
      issuer: "",
      scope: "openid email profile",
    },
    { name: "", label: "Other OpenID Connect…" },
  ];

  function providerRows(settings: {
    providers: Oauth2Provider[];
  }): Oauth2Provider[] {
    return settings.providers.toSorted((a, b) => a.name.localeCompare(b.name));
  }

  /** A name that cannot be spelled differently: it is a URL path segment. */
  const NAME = /^[a-z0-9][a-z0-9_-]*$/;

  function addProvider() {
    if (!oauth2) return;
    const preset = PRESETS.find((p) => p.name === adding);
    if (
      !preset ||
      (oauth2.some((p) => p.name === preset.name) && preset.name !== "")
    ) {
      return;
    }
    oauth2.push({
      name: preset.name,
      clientId: "",
      clientSecret: "",
      hasClientSecret: false,
      issuer: preset.issuer ?? "",
      scope: preset.scope ?? "",
    });
  }

  async function saveOauth2() {
    if (!app.project || !oauth2) return;
    const rows = oauth2.map((p) => ({
      ...p,
      name: p.name.trim().toLowerCase(),
      clientId: p.clientId.trim(),
    }));
    const bad = rows.find((p) => p.name !== "" && !NAME.test(p.name));
    if (bad) {
      toast.error(
        `"${bad.name}" cannot name a provider: lowercase letters, digits, - and _ only.`,
      );
      return;
    }
    saving = true;
    try {
      // A blank row nobody filled in is not a provider; drop it instead of failing.
      const saved = await api.saveOauth2(
        app.project.url,
        rows.filter((p) => p.name !== "" || p.clientId !== ""),
      );
      oauth2 = providerRows(saved);
      toast.success("Sign-in providers saved.");
    } catch (cause) {
      toast.error(String(cause));
    } finally {
      saving = false;
    }
  }

  async function loadSystemTables() {
    if (!app.project || systemTables) return;
    try {
      systemTables = await api.systemTables(app.project.url);
    } catch (cause) {
      toast.error(String(cause));
    }
  }

  async function loadMail() {
    if (!app.project) return;
    try {
      mail = await api.mailSettings(app.project.url);
      mailPort = String(mail.port);
      mailPassword = "";
    } catch (cause) {
      toast.error(String(cause));
    }
  }

  async function saveMail() {
    if (!app.project || !mail) return;
    const port = Number(mailPort.trim());
    if (!Number.isInteger(port) || port < 1 || port > 65535) {
      toast.error("Port is a whole number between 1 and 65535.");
      return;
    }
    saving = true;
    try {
      mail = await api.saveMailSettings(
        app.project.url,
        { ...mail, port },
        mailPassword,
      );
      mailPort = String(mail.port);
      mailPassword = "";
      toast.success("Mail settings saved.");
    } catch (cause) {
      toast.error(String(cause));
    } finally {
      saving = false;
    }
  }

  async function loadRules() {
    if (!app.project) return;
    try {
      rules = await api.fileRules(app.project.url);
      realtime = await api.realtime(app.project.url);
      corsOrigins = (await api.cors(app.project.url)).join("\n");
    } catch (cause) {
      toast.error(String(cause));
    }
  }

  async function saveRealtime() {
    if (!app.project || realtime === null) return;
    saving = true;
    try {
      realtime = await api.setRealtime(app.project.url, realtime);
      toast.success(realtime ? "Realtime enabled." : "Realtime disabled.");
    } catch (cause) {
      toast.error(String(cause));
    } finally {
      saving = false;
    }
  }

  async function saveCors() {
    if (!app.project || corsOrigins === null) return;
    const origins = corsOrigins.split(/[\s,]+/).filter(Boolean);
    saving = true;
    try {
      corsOrigins = (await api.saveCors(app.project.url, origins)).join("\n");
      toast.success("Allowed origins saved.");
    } catch (cause) {
      toast.error(String(cause));
    } finally {
      saving = false;
    }
  }

  async function saveRules() {
    if (!app.project || !rules) return;
    saving = true;
    try {
      rules = await api.saveFileRules(app.project.url, rules);
      toast.success("File access saved.");
    } catch (cause) {
      toast.error(String(cause));
    } finally {
      saving = false;
    }
  }

  // The card sits in the Server pane, which may already be open when this mounts.
  $effect(() => {
    if (app.settingsPane === "server" && app.project) {
      void loadRules();
      void loadMail();
      void loadOauth2();
    }
  });

  // Read once, when the tab is first looked at: these change with every write.
  $effect(() => {
    if (serverTab === "system") void loadSystemTables();
  });

  async function copyKey() {
    if (!app.device) return;
    await navigator.clipboard.writeText(app.device.publicKey);
    toast.success("Public key copied.");
  }
</script>

<section class="flex h-full flex-col">
  <header class="border-b px-6 py-4">
    <div class={FRAME}>
      <h1 class="text-[15px] font-semibold tracking-tight">
        {app.settingsPane === "project"
          ? "Project"
          : app.settingsPane === "server"
            ? "Server"
            : "Device"}
      </h1>
      <p class="mt-0.5 text-[12px] text-muted">
        {app.settingsPane === "project"
          ? "How this console remembers the project."
          : app.settingsPane === "server"
            ? "What the server reports about itself."
            : "The key this machine signs in with."}
      </p>
    </div>
  </header>

  {#if app.settingsPane === "server"}
    <div class="border-b px-6">
      <div
        class="{FRAME} flex items-center gap-0.5 overflow-x-auto"
        role="tablist"
      >
        {#each SERVER_TABS as [id, label] (id)}
          <button
            type="button"
            role="tab"
            aria-selected={serverTab === id}
            class="relative shrink-0 border-b-2 px-3 py-2 text-[12px] transition-colors {serverTab ===
            id
              ? 'border-primary font-medium text-base-content'
              : 'border-transparent text-muted hover:text-base-content'}"
            onclick={() => (serverTab = id)}
          >
            {label}
          </button>
        {/each}
      </div>
    </div>
  {/if}

  <!-- A tool (SQL, once built) may want the full width; everything else reads
       best in a single 880 column. -->
  <div class="min-h-0 flex-1 overflow-y-auto p-6">
    <div class="{FRAME} flex flex-col gap-4">
      {#if app.settingsPane === "project"}
        <form use:form.enhance>
          <SettingsCard
            title="Project details"
            description="How this console remembers the project."
          >
            {#snippet footer()}
              <Button type="submit" disabled={form.submitting}>
                {form.submitting ? "Saving…" : "Save project"}
              </Button>
            {/snippet}
            <SettingRow label="Name">
              <Input bind:value={form.form.name} autocomplete="off" />
              {#if form.errors.name}
                <p class="mt-1 text-[11px] leading-4 text-error">
                  {form.errors.name}
                </p>
              {/if}
            </SettingRow>
            <SettingRow
              label="Admin URL"
              hint="Changing the URL sends you back through connect."
            >
              <Input
                mono
                bind:value={form.form.url}
                spellcheck="false"
                autocomplete="off"
              />
              {#if form.errors.url}
                <p class="mt-1 text-[11px] leading-4 text-error">
                  {form.errors.url}
                </p>
              {/if}
            </SettingRow>
            {#if form.errors._form}
              <div class="px-5 py-3">
                <p
                  class="rounded-md bg-error/10 px-3 py-2 text-[12px] text-error"
                >
                  {form.errors._form}
                </p>
              </div>
            {/if}
          </SettingsCard>
        </form>
      {:else if app.settingsPane === "server"}
        {#if serverTab === "general"}
          <SettingsCard
            title="Server"
            description="What the server reports about itself."
          >
            {#snippet footer()}
              <Button variant="outline" onclick={() => void checkHealth()}>
                <RefreshCw size={13} /> Check again
              </Button>
            {/snippet}
            <SettingRow label="Version">
              <p class="text-right font-mono text-[12px]">
                {app.health?.version ?? "—"}
              </p>
            </SettingRow>
            <SettingRow label="Initial setup">
              <div class="flex justify-end">
                <Badge variant={app.health?.configured ? "primary" : "neutral"}>
                  {app.health?.configured
                    ? "Enrolled"
                    : "Waiting for first device"}
                </Badge>
              </div>
            </SettingRow>
            <SettingRow label="Endpoint">
              <!-- gRPC; the studio itself never uses the REST port. -->
              <p class="truncate text-right font-mono text-[12px]">
                {app.project?.url}
              </p>
            </SettingRow>
            <SettingRow label="REST API">
              <p class="truncate text-right font-mono text-[12px]">
                {app.apiBase || "—"}
              </p>
            </SettingRow>
          </SettingsCard>

          {#if rules}
            <SettingsCard
              title="File access"
              description="Library uploads only. A file a record names is as reachable as that record."
            >
              {#snippet footer()}
                <Button disabled={saving} onclick={() => void saveRules()}>
                  {saving ? "Saving…" : "Save access"}
                </Button>
              {/snippet}
              <div class="flex flex-col gap-3 px-5 py-4">
                <RuleField
                  label="Read"
                  placeholder="Everyone with the link…"
                  bind:value={rules.read}
                />
                <RuleField
                  label="Write"
                  placeholder="Anyone may upload…"
                  bind:value={rules.write}
                />
              </div>
            </SettingsCard>
          {/if}

          {#if realtime !== null}
            <SettingsCard
              title="Realtime"
              description="Change events over `/api/realtime`. Collections can opt out individually."
            >
              {#snippet footer()}
                <Button disabled={saving} onclick={() => void saveRealtime()}>
                  {saving ? "Saving…" : "Save realtime"}
                </Button>
              {/snippet}
              <SettingRow label="Enable realtime">
                <div class="flex justify-end">
                  <Switch bind:checked={realtime} label="Enable realtime" />
                </div>
              </SettingRow>
            </SettingsCard>
          {/if}

          {#if corsOrigins !== null}
            <SettingsCard
              title="Cross-origin requests"
              description="Browser origins allowed to call the API. One per line, scheme and port included; `*` alone allows any."
            >
              {#snippet footer()}
                <Button disabled={saving} onclick={() => void saveCors()}>
                  {saving ? "Saving…" : "Save origins"}
                </Button>
              {/snippet}
              <div class="px-5 py-4">
                <textarea
                  bind:value={corsOrigins}
                  rows="4"
                  spellcheck="false"
                  class="w-full rounded-field border bg-base-100 px-2.5 py-1.5 font-mono text-[12px] focus:border-primary focus:outline-none"
                  placeholder="https://app.example.com"></textarea>
              </div>
            </SettingsCard>
          {/if}
        {:else if serverTab === "mail"}
          <SettingsCard
            title="Mail"
            description="Configure common settings for sending emails — verification and password resets."
          >
            {#snippet footer()}
              <Button
                disabled={saving || !mail}
                onclick={() => void saveMail()}
              >
                {saving ? "Saving…" : "Save changes"}
              </Button>
            {/snippet}
            {#if mail}
              <div class="grid gap-3 px-5 py-4 sm:grid-cols-2">
                <label class="min-w-0">
                  <span class="mb-1 block text-[11px] text-muted-2"
                    >Sender name</span
                  >
                  <Input bind:value={mail.senderName} placeholder="John Doe" />
                </label>
                <label class="min-w-0">
                  <span class="mb-1 block text-[11px] text-muted-2"
                    >Sender address</span
                  >
                  <Input
                    bind:value={mail.senderAddress}
                    placeholder="noreply@example.com"
                  />
                </label>
              </div>
              <div class="px-5 py-2">
                <Switch bind:checked={mail.smtpEnabled}>
                  <span class="text-[13px]">
                    Use SMTP mail server <span class="text-muted-2"
                      >(recommended)</span
                    >
                  </span>
                </Switch>
              </div>
              {#if mail.smtpEnabled}
                <div class="grid gap-3 px-5 py-4 sm:grid-cols-2 lg:grid-cols-4">
                  <label class="min-w-0">
                    <span class="mb-1 block text-[11px] text-muted-2"
                      >SMTP server host *</span
                    >
                    <Input
                      bind:value={mail.host}
                      placeholder="smtp.example.com"
                    />
                  </label>
                  <label class="min-w-0">
                    <span class="mb-1 block text-[11px] text-muted-2"
                      >Port *</span
                    >
                    <Input
                      bind:value={mailPort}
                      inputmode="numeric"
                      placeholder="587"
                    />
                  </label>
                  <label class="min-w-0">
                    <span class="mb-1 block text-[11px] text-muted-2"
                      >Username</span
                    >
                    <Input bind:value={mail.username} autocomplete="off" />
                  </label>
                  <label class="min-w-0">
                    <span class="mb-1 block text-[11px] text-muted-2"
                      >Password</span
                    >
                    <Input
                      bind:value={mailPassword}
                      type="password"
                      autocomplete="new-password"
                      placeholder={mail.hasPassword
                        ? "Stored — leave empty to keep"
                        : ""}
                    />
                  </label>
                </div>
              {:else}
                <p class="px-5 py-3.5 text-[12px] leading-5 text-muted-2">
                  SMTP is off: the token is written to the server log instead of
                  mailed. That is a development setup only.
                </p>
              {/if}
            {:else}
              <div class="px-5 py-5 text-[12px] text-muted-2">
                Loading mail settings…
              </div>
            {/if}
          </SettingsCard>
        {:else if serverTab === "auth"}
          <SettingsCard
            title="Auth"
            description="Let users sign in through a provider. Add only the ones you have registered at the provider; each shows the callback URL to register."
          >
            {#snippet footer()}
              <div class="w-48">
                <Dropdown
                  size="sm"
                  clearable={false}
                  bind:value={adding}
                  options={PRESETS.map((preset) => ({
                    value: preset.name,
                    label: preset.label,
                    disabled:
                      preset.name !== "" &&
                      (oauth2 ?? []).some((p) => p.name === preset.name),
                  }))}
                />
              </div>
              <Button
                variant="outline"
                disabled={!oauth2}
                onclick={addProvider}
              >
                <Plus size={13} /> Add provider
              </Button>
              <Button
                disabled={saving || !oauth2}
                onclick={() => void saveOauth2()}
              >
                {saving ? "Saving…" : "Save changes"}
              </Button>
            {/snippet}
            {#if oauth2}
              {#if oauth2.length === 0}
                <div class="px-5 py-5 text-[12px] text-muted">
                  No provider: users sign in with a password. Pick one above to
                  add it.
                </div>
              {:else}
                <div class="divide-y">
                  {#each oauth2 as provider, index (index)}
                    {@const preset = PRESETS.find(
                      (p) => p.name === provider.name,
                    )}
                    {@const builtin = ["google", "github"].includes(
                      provider.name,
                    )}
                    <div class="grid gap-3 px-5 py-4 sm:grid-cols-2">
                      <label class="min-w-0">
                        <span class="mb-1 block text-[11px] text-muted"
                          >Name</span
                        >
                        <Input
                          bind:value={provider.name}
                          disabled={!!preset}
                          placeholder="my-sso"
                          autocapitalize="none"
                          spellcheck="false"
                        />
                        <span class="mt-1 block text-[11px] text-muted">
                          {builtin
                            ? "Built in: the endpoints are in the server."
                            : preset
                              ? "Picked above; the app calls auth-oauth2/{name}."
                              : "Lowercase letters, digits, - and _; the app calls auth-oauth2/{name}."}
                        </span>
                      </label>
                      <label class="min-w-0">
                        <span class="mb-1 block text-[11px] text-muted"
                          >Client ID</span
                        >
                        <Input
                          bind:value={provider.clientId}
                          placeholder={provider.name === "google"
                            ? "…apps.googleusercontent.com"
                            : provider.name === "github"
                              ? "Iv1.…"
                              : "the service's client id"}
                        />
                        <span class="mt-1 block text-[11px] text-muted">
                          Empty turns the provider off.
                        </span>
                      </label>
                      <label class="min-w-0">
                        <span class="mb-1 block text-[11px] text-muted"
                          >Client secret</span
                        >
                        <Input
                          bind:value={provider.clientSecret}
                          type="password"
                          autocomplete="new-password"
                          placeholder={provider.hasClientSecret
                            ? "Stored — leave empty to keep"
                            : ""}
                        />
                        <span
                          class="mt-1 block break-all font-mono text-[11px] text-muted"
                        >
                          {app.apiBase}/api/oauth2/{provider.name}/callback
                        </span>
                      </label>
                      <div class="flex flex-col gap-1">
                        <label class="min-w-0">
                          <span class="mb-1 block text-[11px] text-muted"
                            >Issuer</span
                          >
                          <Input
                            mono
                            bind:value={provider.issuer}
                            disabled={builtin}
                            spellcheck="false"
                            placeholder={builtin
                              ? "not used"
                              : "https://appleid.apple.com"}
                          />
                        </label>
                        {#if !builtin}
                          <label class="min-w-0">
                            <span class="mb-1 block text-[11px] text-muted"
                              >Scope</span
                            >
                            <Input
                              mono
                              bind:value={provider.scope}
                              spellcheck="false"
                              placeholder="name email"
                            />
                          </label>
                        {/if}
                      </div>
                    </div>
                    {#if !builtin}
                      <div class="flex justify-end px-5 pb-3">
                        <Button
                          variant="ghost"
                          size="sm"
                          onclick={() => {
                            if (!oauth2) return;
                            oauth2.splice(index, 1);
                          }}
                        >
                          Remove {provider.name || "provider"}
                        </Button>
                      </div>
                    {/if}
                  {/each}
                </div>
              {/if}
              <p class="px-5 py-3.5 text-[12px] leading-5 text-muted">
                Register the callback URL exactly as shown: the server builds it
                from the host the browser used, so behind a proxy it is the
                public one. An issuer is read once per sign-in from its
                /.well-known/openid-configuration. Apple has no profile
                endpoint, so the email comes from the identity token; its client
                secret is a JWT you sign with a .p8 key, and a pasted one
                expires (six months at most). A second factor (authenticator
                app) is set up per user, not here; mailed one-time codes use the
                Mail settings.
              </p>
            {:else}
              <div class="px-5 py-5 text-[12px] text-muted">
                Loading sign-in providers…
              </div>
            {/if}
          </SettingsCard>
        {:else if serverTab === "system"}
          <SettingsCard
            title="System tables"
            description="What the server keeps for itself. Read-only: these are written by the server, and most have a settings page or an API of their own."
          >
            {#snippet footer()}
              <Button
                variant="ghost"
                onclick={() => {
                  systemTables = null;
                  void loadSystemTables();
                }}
              >
                <RefreshCw size={13} /> Refresh
              </Button>
            {/snippet}
            {#if systemTables}
              <div class="divide-y">
                {#each systemTables as table (table.name)}
                  <div class="px-5 py-3">
                    <div class="flex items-baseline gap-2">
                      <span class="font-mono text-[12px]">{table.name}</span>
                      <span class="text-[11px] text-muted-2"
                        >{table.rows.toLocaleString()}
                        {table.rows === 1 ? "row" : "rows"}</span
                      >
                    </div>
                    <p
                      class="mt-1 break-all font-mono text-[11px] text-muted-2"
                    >
                      {table.columns
                        .map((c) => `${c.name} ${c.type}`)
                        .join(", ")}
                    </p>
                  </div>
                {/each}
              </div>
            {:else}
              <div class="px-5 py-5 text-[12px] text-muted-2">
                Loading system tables…
              </div>
            {/if}
          </SettingsCard>
        {:else if serverTab === "storage"}
          <Storage />
        {:else if serverTab === "keys"}
          <ApiKeys />
        {:else if serverTab === "backup"}
          <Backup />
        {:else if serverTab === "cron"}
          <Cron />
        {:else}
          <SettingsCard
            title="SQL console"
            description="Run SQL against the project database."
          >
            <div class="px-5 py-5 text-[12px] text-muted-2">Not built yet.</div>
          </SettingsCard>
        {/if}
      {:else}
        <div class="rounded-box border bg-base-100 p-5">
          {#if app.device}
            <div class="flex items-start gap-3">
              <span
                class="flex size-9 items-center justify-center rounded-box bg-primary/15 text-primary"
              >
                <KeyRound size={17} />
              </span>
              <div class="min-w-0 flex-1">
                <p class="text-[13px] font-medium">{app.device.deviceName}</p>
                <p class="mt-0.5 font-mono text-[11px] text-muted">
                  device {app.device.deviceId.slice(0, 12)}…
                </p>
              </div>
              <Badge variant="primary">
                <Check size={11} /> enrolled
              </Badge>
            </div>

            <div class="mt-5">
              <p
                class="text-[11px] font-bold uppercase tracking-[0.04em] text-muted"
              >
                Public key
              </p>
              <div
                class="mt-1.5 flex items-center gap-2 rounded-field border bg-base-300 px-3 py-2"
              >
                <code
                  class="min-w-0 flex-1 truncate font-mono text-[11px] text-muted"
                >
                  {app.device.publicKey}
                </code>
                <button
                  type="button"
                  class="grid size-[26px] place-items-center rounded-field text-muted transition-colors hover:bg-base-100 hover:text-base-content"
                  aria-label="Copy public key"
                  onclick={() => void copyKey()}
                >
                  <Copy size={13} />
                </button>
              </div>
              <p class="mt-1.5 text-[11px] leading-4 text-muted-2">
                The secret half stays in this app's data directory with
                owner-only permissions.
              </p>
            </div>

            <div class="mt-5 flex justify-end">
              <Button variant="outline" onclick={() => void app.forgetDevice()}>
                <Trash2 size={13} /> Forget this device
              </Button>
            </div>
          {:else}
            <p class="text-[13px] text-muted">
              This machine is not enrolled with this project.
            </p>
            <div class="mt-4 flex justify-end">
              <Button variant="outline" onclick={() => void app.check()}
                >Enroll</Button
              >
            </div>
          {/if}
          {#if app.error}
            <p
              class="mt-3 rounded-md bg-error/10 px-3 py-2 text-[12px] text-error"
            >
              {app.error}
            </p>
          {/if}
        </div>
      {/if}
    </div>
  </div>
</section>
