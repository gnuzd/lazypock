<script lang="ts">
  import { Loader } from "@lucide/svelte";
  import { api, type CronInput, type CronJob } from "$lib/api";
  import Button from "$lib/components/ui/Button.svelte";
  import Input from "$lib/components/ui/Input.svelte";
  import Switch from "$lib/components/ui/Switch.svelte";
  import { app } from "$lib/state.svelte";
  import { toast } from "$lib/utils/toast.svelte";

  let {
    job = null,
    onSaved,
    onClose,
  }: {
    /** The job to edit; `null` creates one. */
    job?: CronJob | null;
    onSaved: () => void | Promise<void>;
    onClose: () => void;
  } = $props();

  /** The draft is seeded once from the job; later edits are the form's own. */
  const initial = (() => {
    const stored = job ? (JSON.parse(job.config || "{}") as Record<string, unknown>) : {};
    return {
      name: job?.name ?? "",
      expression: job?.expression ?? "0 0 * * *",
      timezone: job?.timezone ?? "UTC",
      enabled: job?.enabled ?? true,
      action: job?.action ?? "http",
      url: String(stored.url ?? ""),
      method: String(stored.method ?? "POST"),
      body: String(stored.body ?? ""),
      statement: String(stored.statement ?? ""),
    };
  })();

  let name = $state(initial.name);
  let expression = $state(initial.expression);
  let timezone = $state(initial.timezone);
  let enabled = $state(initial.enabled);
  let action = $state(initial.action);
  let url = $state(initial.url);
  let method = $state(initial.method);
  let body = $state(initial.body);
  let statement = $state(initial.statement);

  let saving = $state(false);
  let previewing = $state(false);
  let runs = $state<string[]>([]);
  let previewError = $state("");

  /** Timezones worth offering; the server accepts any IANA name, so the job's
   * own zone is kept even when it is not in this list. */
  const ZONES = [
    "UTC",
    "Europe/London",
    "Europe/Berlin",
    "America/New_York",
    "America/Chicago",
    "America/Denver",
    "America/Los_Angeles",
    "Asia/Singapore",
    "Asia/Tokyo",
    "Australia/Sydney",
  ];
  const zones = () => (ZONES.includes(timezone) ? ZONES : [timezone, ...ZONES]);

  const METHODS = ["GET", "POST", "PUT", "PATCH", "DELETE"];

  const serverUrl = () => app.project?.url ?? "";

  const fmt = (iso: string) =>
    new Date(iso).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });

  const config = (): Record<string, unknown> => {
    if (action === "sql") return { statement };
    return body.trim() ? { url, method, body } : { url, method };
  };

  // Every change to the schedule re-asks the server what it would run, debounced
  // so typing an expression does not send a request per keystroke.
  $effect(() => {
    const current = `${expression}\u0000${timezone}`;
    if (!current) return;
    const timer = setTimeout(async () => {
      previewing = true;
      previewError = "";
      try {
        runs = await api.previewCron(serverUrl(), expression, timezone);
      } catch (cause) {
        runs = [];
        previewError = String(cause);
      } finally {
        previewing = false;
      }
    }, 300);
    return () => clearTimeout(timer);
  });

  async function save() {
    if (!name.trim()) {
      toast.error("Give the job a name.");
      return;
    }
    const input: CronInput = {
      name: name.trim(),
      expression: expression.trim(),
      timezone,
      enabled,
      action,
      config: config(),
    };
    saving = true;
    try {
      if (job) await api.updateCron(serverUrl(), job.id, input);
      else await api.createCron(serverUrl(), input);
      await onSaved();
      toast.success(job ? "Job saved." : "Job created.");
      onClose();
    } catch (cause) {
      toast.error(String(cause));
    } finally {
      saving = false;
    }
  }
</script>

<div class="space-y-4 p-5">
  <div class="grid gap-3 sm:grid-cols-2">
    <label>
      <span class="mb-1 block text-[11px] text-muted-2">Name</span>
      <Input bind:value={name} placeholder="Nightly cleanup" />
    </label>
    <label>
      <span class="mb-1 block text-[11px] text-muted-2">Timezone</span>
      <select
        bind:value={timezone}
        class="h-8 w-full rounded-field border bg-base-100 px-2.5 text-[13px] focus:border-primary focus:outline-none"
      >
        {#each zones() as zone (zone)}
          <option value={zone}>{zone}</option>
        {/each}
      </select>
    </label>
  </div>

  <div>
    <label>
      <span class="mb-1 block text-[11px] text-muted-2">Expression</span>
      <Input bind:value={expression} mono placeholder="0 0 * * *" />
    </label>
    <div class="mt-2 rounded-field border bg-base-200/40 px-3 py-2">
      {#if previewing}
        <span class="flex items-center gap-2 text-[11px] text-muted-2">
          <Loader size={12} class="animate-spin" /> Reading the schedule…
        </span>
      {:else if previewError}
        <p class="text-[11px] text-error">{previewError}</p>
      {:else}
        <p class="text-[11px] text-muted-2">Next runs</p>
        <ul class="mt-1 space-y-0.5">
          {#each runs as run (run)}
            <li class="font-mono text-[11px] text-muted">{fmt(run)}</li>
          {/each}
        </ul>
      {/if}
    </div>
  </div>

  <div class="flex items-center justify-between gap-3 rounded-field border px-3 py-2">
    <Switch bind:checked={enabled}>
      <span class="text-[12px]">Enabled</span>
    </Switch>
    <div class="inline-flex rounded-field border p-0.5">
      {#each ["http", "sql"] as kind (kind)}
        <button
          type="button"
          onclick={() => (action = kind)}
          class="h-7 rounded-[6px] px-2.5 text-[12px] transition-colors {action === kind
            ? 'bg-base-300 text-base-content'
            : 'text-muted-2 hover:text-base-content'}"
        >
          {kind === "http" ? "HTTP request" : "SQL"}
        </button>
      {/each}
    </div>
  </div>

  {#if action === "http"}
    <div class="grid gap-3 sm:grid-cols-[100px_minmax(0,1fr)]">
      <label>
        <span class="mb-1 block text-[11px] text-muted-2">Method</span>
        <select
          bind:value={method}
          class="h-8 w-full rounded-field border bg-base-100 px-2 text-[13px] focus:border-primary focus:outline-none"
        >
          {#each METHODS as item (item)}
            <option value={item}>{item}</option>
          {/each}
        </select>
      </label>
      <label>
        <span class="mb-1 block text-[11px] text-muted-2">URL</span>
        <Input bind:value={url} mono placeholder="https://example.com/hook" />
      </label>
    </div>
    <label class="block">
      <span class="mb-1 block text-[11px] text-muted-2">Body (optional)</span>
      <textarea
        bind:value={body}
        rows="3"
        class="w-full rounded-field border bg-base-100 px-2.5 py-1.5 font-mono text-[12px] focus:border-primary focus:outline-none"
        placeholder="&#123;&quot;source&quot;:&quot;cron&quot;&#125;"
      ></textarea>
    </label>
  {:else}
    <label class="block">
      <span class="mb-1 block text-[11px] text-muted-2">Statement</span>
      <textarea
        bind:value={statement}
        rows="5"
        class="w-full rounded-field border bg-base-100 px-2.5 py-1.5 font-mono text-[12px] focus:border-primary focus:outline-none"
        placeholder="delete from _logs where created < now() - interval '30 days'"
      ></textarea>
    </label>
    <p class="text-[11px] text-muted-2">
      Runs as the server's own database role. Only what the statement says changes.
    </p>
  {/if}
</div>

<div class="flex justify-end gap-2 border-t bg-base-200/40 px-5 py-3">
  <Button variant="outline" onclick={onClose} disabled={saving}>Cancel</Button>
  <Button onclick={save} disabled={saving}>
    {#if saving}<Loader size={13} class="animate-spin" />{/if}
    {job ? "Save" : "Create"}
  </Button>
</div>