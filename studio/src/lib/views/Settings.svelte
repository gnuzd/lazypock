<script lang="ts">
  import { z } from "zod";
  import { Check, Copy, KeyRound, RefreshCw, Server, Trash2 } from "@lucide/svelte";
  import { api, type FileRules } from "$lib/api";
  import RuleField from "$lib/components/RuleField.svelte";
  import { app } from "$lib/state.svelte";
  import { toast } from "$lib/utils/toast.svelte";
  import { createForm } from "$lib/utils/form.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import Input from "$lib/components/ui/Input.svelte";
  import Badge from "$lib/components/ui/Badge.svelte";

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
  </header>

  <div class="min-h-0 flex-1 overflow-y-auto p-6">
    {#if app.settingsPane === "project"}
      <form
        class="rounded-box border bg-base-100 flex max-w-[520px] flex-col gap-4 p-5"
        use:form.enhance
      >
        <label class="flex flex-col gap-1.5">
          <span class="text-[11px] font-bold uppercase tracking-[0.04em] text-muted">Name</span>
          <Input bind:value={form.form.name} autocomplete="off" />
          {#if form.errors.name}
            <span class="text-[11px] leading-4 text-error">{form.errors.name}</span>
          {/if}
        </label>
        <label class="flex flex-col gap-1.5">
          <span class="text-[11px] font-bold uppercase tracking-[0.04em] text-muted">
            Admin URL
          </span>
          <Input mono bind:value={form.form.url} spellcheck="false" autocomplete="off" />
          {#if form.errors.url}
            <span class="text-[11px] leading-4 text-error">{form.errors.url}</span>
          {/if}
          <span class="text-[11px] leading-4 text-muted-2">
            Changing the URL sends you back through connect.
          </span>
        </label>
        {#if form.errors._form}
          <p class="rounded-md bg-error/10 px-3 py-2 text-[12px] text-error">{form.errors._form}</p>
        {/if}
        <div class="flex justify-end">
          <Button type="submit" disabled={form.submitting}>
            {form.submitting ? "Saving…" : "Save project"}
          </Button>
        </div>
      </form>
    {:else if app.settingsPane === "server"}
      <div class="rounded-box border bg-base-100 max-w-[520px] p-5">
        <dl class="flex flex-col divide-y divide-base-300">
          <div class="flex items-center justify-between py-3 first:pt-0 last:pb-0">
            <dt class="flex items-center gap-2 text-[13px] text-muted">
              <Server size={14} /> Version
            </dt>
            <dd class="font-mono text-[12px]">{app.health?.version ?? "—"}</dd>
          </div>
          <div class="flex items-center justify-between py-3 first:pt-0 last:pb-0">
            <dt class="text-[13px] text-muted">Initial setup</dt>
            <dd>
              <Badge variant={app.health?.configured ? "primary" : "neutral"}>
                {app.health?.configured ? "Enrolled" : "Waiting for first device"}
              </Badge>
            </dd>
          </div>
          <div class="flex items-center justify-between py-3 first:pt-0 last:pb-0">
            <dt class="text-[13px] text-muted">Endpoint</dt>
            <!-- gRPC; the studio itself never uses the REST port. -->
            <dd class="max-w-[280px] truncate font-mono text-[12px]">{app.project?.url}</dd>
          </div>
          <div class="flex items-center justify-between py-3 first:pt-0 last:pb-0">
            <dt class="text-[13px] text-muted">REST API</dt>
            <dd class="max-w-[280px] truncate font-mono text-[12px]">{app.apiBase || "—"}</dd>
          </div>
        </dl>
        <div class="mt-4 flex justify-end">
          <Button variant="outline" onclick={() => void checkHealth()}>
            <RefreshCw size={13} /> Check again
          </Button>
        </div>
      </div>

      {#if rules}
        <div class="mt-4 max-w-[520px] rounded-box border bg-base-100 p-5">
          <h2 class="text-[13px] font-semibold">File access</h2>
          <p class="mt-1 text-[11px] leading-4 text-muted-2">
            Library uploads only. A file a record names is as reachable as that record.
          </p>
          <div class="mt-3 flex flex-col gap-3">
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
          <div class="mt-4 flex justify-end">
            <Button disabled={saving} onclick={() => void saveRules()}>
              {saving ? "Saving…" : "Save access"}
            </Button>
          </div>
        </div>
      {/if}

      {#if realtime !== null}
        <div class="mt-4 max-w-[520px] rounded-box border bg-base-100 p-5">
          <h2 class="text-[13px] font-semibold">Realtime</h2>
          <p class="mt-1 text-[11px] leading-4 text-muted-2">
            Change events over `/api/realtime`. Collections can opt out individually.
          </p>
          <label class="mt-3 flex items-center gap-2 text-[13px]">
            <input type="checkbox" bind:checked={realtime} />
            Enable realtime
          </label>
          <div class="mt-4 flex justify-end">
            <Button disabled={saving} onclick={() => void saveRealtime()}>
              {saving ? "Saving…" : "Save realtime"}
            </Button>
          </div>
        </div>
      {/if}
    {:else}
      <div class="rounded-box border bg-base-100 max-w-[520px] p-5">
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
            <p class="text-[11px] font-bold uppercase tracking-[0.04em] text-muted">Public key</p>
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
</section>
