<script lang="ts">
  import { Loader } from "@lucide/svelte";
  import { api, type CronInput, type CronJob } from "$lib/api";
  import Button from "$lib/components/ui/Button.svelte";
  import Dropdown from "$lib/components/ui/Dropdown.svelte";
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
      event: String(stored.event ?? ""),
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
  let event = $state(initial.event);

  let saving = $state(false);
  let previewing = $state(false);
  let runs = $state<string[]>([]);
  let previewError = $state("");

  /** Timezones worth offering; the server accepts any IANA name, so a job's own
   * zone is kept even when it is not in this list. */
  const ZONES = [
    "UTC",
    "Africa/Cairo",
    "Africa/Johannesburg",
    "Africa/Lagos",
    "America/Argentina/Buenos_Aires",
    "America/Bogota",
    "America/Chicago",
    "America/Denver",
    "America/Halifax",
    "America/Los_Angeles",
    "America/Mexico_City",
    "America/New_York",
    "America/Phoenix",
    "America/Sao_Paulo",
    "America/St_Johns",
    "Asia/Bangkok",
    "Asia/Dhaka",
    "Asia/Dubai",
    "Asia/Hong_Kong",
    "Asia/Jakarta",
    "Asia/Karachi",
    "Asia/Kolkata",
    "Asia/Manila",
    "Asia/Riyadh",
    "Asia/Seoul",
    "Asia/Shanghai",
    "Asia/Singapore",
    "Asia/Taipei",
    "Asia/Tokyo",
    "Atlantic/Reykjavik",
    "Australia/Adelaide",
    "Australia/Sydney",
    "Australia/Melbourne",
    "Australia/Perth",
    "Australia/Sydney",
    "Europe/Amsterdam",
    "Europe/Athens",
    "Europe/Berlin",
    "Europe/Bucharest",
    "Europe/Dublin",
    "Europe/Helsinki",
    "Europe/Istanbul",
    "Europe/Lisbon",
    "Europe/London",
    "Europe/Madrid",
    "Europe/Moscow",
    "Europe/Paris",
    "Europe/Prague",
    "Europe/Rome",
    "Europe/Stockholm",
    "Europe/Warsaw",
    "Europe/Zurich",
    "Pacific/Honolulu",
    "Pacific/Auckland",
  ];

  const zones = () => (ZONES.includes(timezone) ? ZONES : [timezone, ...ZONES]);

  const METHODS = ["GET", "POST", "PUT", "PATCH", "DELETE"];

  const serverUrl = () => app.project?.url ?? "";

  const fmt = (iso: string) =>
    new Date(iso).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });

  const config = (): Record<string, unknown> => {
    if (action === "sql") return { statement };
    if (action === "hook") return { event };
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
    <div>
      <span class="mb-1 block text-[11px] text-muted-2">Timezone</span>
      <Dropdown
        bind:value={timezone}
        options={zones().map((zone) => ({ value: zone, label: zone }))}
        searchable
        clearable={false}
        aria-label="Timezone"
      />
    </div>
  </div>

  <div>
    <label>
      <span class="mb-1 block text-[11px] text-muted-2">Expression</span>
      <Input bind:value={expression} mono placeholder="0 0 * * *" />
    </label>
    <!-- A fixed height, so the modal does not jump when the preview arrives. -->
    <div
      class="mt-2 h-[124px] overflow-hidden rounded-field border bg-base-200/40 px-3 py-2"
    >
      <p class="text-[11px] leading-4 text-muted-2">Next runs</p>
      {#if previewing && runs.length === 0}
        <span class="mt-1 flex items-center gap-2 text-[11px] leading-4 text-muted-2">
          <Loader size={12} class="animate-spin" /> Reading the schedule…
        </span>
      {:else if previewError}
        <p class="mt-1 line-clamp-5 text-[11px] leading-4 text-error">{previewError}</p>
      {:else}
        <ul class="mt-1 space-y-0.5">
          {#each runs as run (run)}
            <li class="font-mono text-[11px] leading-4 text-muted">{fmt(run)}</li>
          {/each}
        </ul>
      {/if}
    </div>
  </div>

  <div class="rounded-field border px-3 py-2">
    <Switch bind:checked={enabled}>
      <span class="text-[12px]">Enabled</span>
    </Switch>
  </div>

  <div class="inline-flex w-fit rounded-field border p-0.5">
    {#each ["http", "sql", "hook"] as kind (kind)}
      <button
        type="button"
        onclick={() => (action = kind)}
        class="h-7 rounded-[6px] px-2.5 text-[12px] transition-colors {action === kind
          ? 'bg-base-300 text-base-content'
          : 'text-muted-2 hover:text-base-content'}"
      >
        {kind === "http" ? "HTTP request" : kind === "sql" ? "SQL" : "Hook"}
      </button>
    {/each}
  </div>

  {#if action === "http"}
    <div class="grid gap-3 sm:grid-cols-[100px_minmax(0,1fr)]">
      <div>
        <span class="mb-1 block text-[11px] text-muted-2">Method</span>
        <Dropdown
          bind:value={method}
          options={METHODS.map((item) => ({ value: item, label: item }))}
          clearable={false}
          aria-label="Method"
        />
      </div>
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
  {:else if action === "sql"}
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
  {:else if action === "hook"}
    <label class="block">
      <span class="mb-1 block text-[11px] text-muted-2">Event</span>
      <Input bind:value={event} mono placeholder="record.create" />
    </label>
    <p class="text-[11px] text-muted-2">
      Hooks have no runtime yet: the job is stored and scheduled, but a run records an error
      instead of doing anything.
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