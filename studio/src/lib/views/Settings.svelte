<script lang="ts">
  import { z } from "zod";
  import { Check, Copy, KeyRound, RefreshCw, Server, Trash2 } from "@lucide/svelte";
  import { api, type FileRules } from "$lib/api";
  import RuleField from "$lib/components/RuleField.svelte";
  import SettingRow from "$lib/components/SettingRow.svelte";
  import SettingsCard from "$lib/components/SettingsCard.svelte";
  import { app } from "$lib/state.svelte";
  import { toast } from "$lib/utils/toast.svelte";
  import { createForm } from "$lib/utils/form.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import Input from "$lib/components/ui/Input.svelte";
  import Badge from "$lib/components/ui/Badge.svelte";

  /** The Server pane's own tabs. Stubs until each feature lands. */
  type ServerTab = "general" | "mail" | "keys" | "backup" | "cron" | "sql";

  const SERVER_TABS: readonly [ServerTab, string][] = [
    ["general", "General"],
    ["mail", "Mail"],
    ["keys", "API keys"],
    ["backup", "Import / Export"],
    ["cron", "Cron"],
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
        const url = /^https?:\/\//i.test(values.url) ? values.url : `https://${values.url}`;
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
  let saving = $state(false);

  async function loadRules() {
    if (!app.project) return;
    try {
      rules = await api.fileRules(app.project.url);
      realtime = await api.realtime(app.project.url);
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
    if (app.settingsPane === "server" && app.project) void loadRules();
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
      <div class="{FRAME} flex items-center gap-0.5 overflow-x-auto" role="tablist">
        {#each SERVER_TABS as [id, label] (id)}
          <button
            type="button"
            role="tab"
            aria-selected={serverTab === id}
            class="relative -mb-px shrink-0 border-b-2 px-3 py-2 text-[12px] transition-colors {serverTab ===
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
                <p class="mt-1 text-[11px] leading-4 text-error">{form.errors.name}</p>
              {/if}
            </SettingRow>
            <SettingRow label="Admin URL" hint="Changing the URL sends you back through connect.">
              <Input mono bind:value={form.form.url} spellcheck="false" autocomplete="off" />
              {#if form.errors.url}
                <p class="mt-1 text-[11px] leading-4 text-error">{form.errors.url}</p>
              {/if}
            </SettingRow>
            {#if form.errors._form}
              <div class="px-5 py-3">
                <p class="rounded-md bg-error/10 px-3 py-2 text-[12px] text-error">
                  {form.errors._form}
                </p>
              </div>
            {/if}
          </SettingsCard>
        </form>
      {:else if app.settingsPane === "server"}
        {#if serverTab === "general"}
          <SettingsCard title="Server" description="What the server reports about itself.">
            {#snippet footer()}
              <Button variant="outline" onclick={() => void checkHealth()}>
                <RefreshCw size={13} /> Check again
              </Button>
            {/snippet}
            <SettingRow label="Version">
              <p class="text-right font-mono text-[12px]">{app.health?.version ?? "—"}</p>
            </SettingRow>
            <SettingRow label="Initial setup">
              <div class="flex justify-end">
                <Badge variant={app.health?.configured ? "primary" : "neutral"}>
                  {app.health?.configured ? "Enrolled" : "Waiting for first device"}
                </Badge>
              </div>
            </SettingRow>
            <SettingRow label="Endpoint">
              <!-- gRPC; the studio itself never uses the REST port. -->
              <p class="truncate text-right font-mono text-[12px]">{app.project?.url}</p>
            </SettingRow>
            <SettingRow label="REST API">
              <p class="truncate text-right font-mono text-[12px]">{app.apiBase || "—"}</p>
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
                <RuleField label="Read" placeholder="Everyone with the link…" bind:value={rules.read} />
                <RuleField label="Write" placeholder="Anyone may upload…" bind:value={rules.write} />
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
                <input type="checkbox" class="size-4" bind:checked={realtime} />
              </SettingRow>
            </SettingsCard>
          {/if}
        {:else if serverTab === "mail"}
          <SettingsCard title="Mail" description="SMTP for auth mail and password resets.">
            <div class="px-5 py-5 text-[12px] leading-5 text-muted-2">
              Not built yet. Until then set
              <code class="font-mono text-muted">LAZYPOCK_SMTP_URL</code>; unset logs the token
              instead.
            </div>
          </SettingsCard>
        {:else if serverTab === "keys"}
          <SettingsCard title="API keys" description="Keys the SDK generator uses.">
            <div class="px-5 py-5 text-[12px] text-muted-2">Not built yet.</div>
          </SettingsCard>
        {:else if serverTab === "backup"}
          <SettingsCard
            title="Import / Export"
            description="Schema and records as NDJSON — one JSON object per line."
          >
            <div class="px-5 py-5 text-[12px] text-muted-2">Not built yet.</div>
          </SettingsCard>
        {:else if serverTab === "cron"}
          <SettingsCard title="Cron" description="Scheduled jobs that run on the server.">
            <div class="px-5 py-5 text-[12px] text-muted-2">Not built yet.</div>
          </SettingsCard>
        {:else}
          <SettingsCard title="SQL console" description="Run SQL against the project database.">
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
              <p class="text-[11px] font-bold uppercase tracking-[0.04em] text-muted">
                Public key
              </p>
              <div class="mt-1.5 flex items-center gap-2 rounded-field border bg-base-300 px-3 py-2">
                <code class="min-w-0 flex-1 truncate font-mono text-[11px] text-muted">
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
                The secret half stays in this app's data directory with owner-only permissions.
              </p>
            </div>

            <div class="mt-5 flex justify-end">
              <Button variant="outline" onclick={() => void app.forgetDevice()}>
                <Trash2 size={13} /> Forget this device
              </Button>
            </div>
          {:else}
            <p class="text-[13px] text-muted">This machine is not enrolled with this project.</p>
            <div class="mt-4 flex justify-end">
              <Button variant="outline" onclick={() => void app.check()}>Enroll</Button>
            </div>
          {/if}
          {#if app.error}
            <p class="mt-3 rounded-md bg-error/10 px-3 py-2 text-[12px] text-error">{app.error}</p>
          {/if}
        </div>
      {/if}
    </div>
  </div>
</section>
