<script lang="ts">
  import { Clock, Loader, Pencil, Play, Plus, Trash2 } from "@lucide/svelte";
  import { onMount } from "svelte";
  import { api, type CronJob } from "$lib/api";
  import Badge from "$lib/components/ui/Badge.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import SettingsCard from "$lib/components/SettingsCard.svelte";
  import CronEditor from "$lib/components/CronEditor.svelte";
  import { app } from "$lib/state.svelte";
  import { modal } from "$lib/utils/modal.svelte";
  import { toast } from "$lib/utils/toast.svelte";

  let jobs = $state<CronJob[]>([]);
  let loading = $state(true);
  /** The job whose row is mid-request. */
  let busy = $state("");
  let confirming = $state("");

  const url = () => app.project?.url ?? "";

  async function reload() {
    loading = true;
    try {
      jobs = await api.listCrons(url());
    } catch (cause) {
      toast.error(String(cause));
    } finally {
      loading = false;
    }
  }

  onMount(() => void reload());

  function edit(job: CronJob | null) {
    modal.open(CronEditor, {
      title: job ? "Edit job" : "New job",
      size: "lg",
      flush: true,
      props: { job, onSaved: reload },
    });
  }

  async function toggle(job: CronJob) {
    busy = job.id;
    try {
      await api.updateCron(url(), job.id, {
        name: job.name,
        expression: job.expression,
        timezone: job.timezone,
        enabled: !job.enabled,
        action: job.action,
        config: JSON.parse(job.config || "{}"),
      });
      await reload();
    } catch (cause) {
      toast.error(String(cause));
    } finally {
      busy = "";
    }
  }

  async function run(job: CronJob) {
    busy = job.id;
    try {
      const done = await api.runCron(url(), job.id);
      await reload();
      if (done.lastStatus === "ok") toast.success(`“${job.name}” ran.`);
      else toast.error(`“${job.name}” failed: ${done.lastError ?? "no detail"}`);
    } catch (cause) {
      toast.error(String(cause));
    } finally {
      busy = "";
    }
  }

  /** Two clicks, as everywhere else: the first one asks, the second one deletes. */
  async function remove(job: CronJob) {
    if (confirming !== job.id) {
      confirming = job.id;
      return;
    }
    confirming = "";
    try {
      await api.removeCron(url(), job.id);
      await reload();
      toast.success("Job deleted.");
    } catch (cause) {
      toast.error(String(cause));
    }
  }

  const fmt = (iso: string) =>
    new Date(iso).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });

  const duration = (ms: number) => (ms < 1000 ? `${ms} ms` : `${(ms / 1000).toFixed(1)} s`);
</script>

<SettingsCard
  title="Cron"
  description="Scheduled jobs that run on the server: an HTTP request, or a SQL statement."
>
  {#snippet actions()}
    <Button size="sm" onclick={() => edit(null)}>
      <Plus size={13} /> New job
    </Button>
  {/snippet}

  {#if loading}
    <div class="flex items-center gap-2 px-5 py-5 text-[12px] text-muted-2">
      <Loader size={13} class="animate-spin" /> Loading jobs…
    </div>
  {:else if jobs.length === 0}
    <div class="px-5 py-6 text-[12px] text-muted-2">
      No scheduled jobs yet. Create one to run an HTTP call or a SQL statement on a schedule.
    </div>
  {:else}
    {#each jobs as job (job.id)}
      <div class="flex items-start gap-3 px-5 py-3">
        <span
          class="mt-0.5 flex size-8 shrink-0 items-center justify-center rounded-box bg-base-300 text-muted"
        >
          <Clock size={15} />
        </span>
        <div class="min-w-0 flex-1">
          <div class="flex items-center gap-2">
            <p class="truncate text-[13px] font-medium">{job.name}</p>
            {#if !job.enabled}
              <Badge>paused</Badge>
            {:else if job.lastStatus === "error"}
              <Badge variant="error">failing</Badge>
            {:else if job.lastStatus === "ok"}
              <Badge variant="primary">ok</Badge>
            {/if}
          </div>
          <p class="mt-0.5 truncate font-mono text-[11px] text-muted">
            {job.expression} · {job.timezone} · {job.action}
          </p>
          <p class="mt-0.5 text-[11px] text-muted-2">
            {#if job.enabled && job.nextRunAt}
              Next {fmt(job.nextRunAt)}
            {:else}
              Not scheduled
            {/if}
            {#if job.lastRunAt}
              · Last {fmt(job.lastRunAt)}
              {job.lastStatus === "ok" ? "ok" : "failed"}
              {#if job.lastDurationMs !== null}({duration(job.lastDurationMs)}){/if}
            {/if}
          </p>
          {#if job.lastStatus === "error" && job.lastError}
            <p class="mt-1 line-clamp-2 text-[11px] text-error">{job.lastError}</p>
          {/if}
        </div>
        <div class="flex shrink-0 items-center gap-1">
          {#if busy === job.id}
            <Loader size={13} class="animate-spin text-muted-2" />
          {:else}
            <Button size="sm" variant="ghost" onclick={() => run(job)} title="Run now">
              <Play size={13} />
            </Button>
          {/if}
          <Button
            size="sm"
            variant="ghost"
            onclick={() => toggle(job)}
            disabled={busy === job.id}
            title={job.enabled ? "Pause" : "Enable"}
          >
            {job.enabled ? "Pause" : "Enable"}
          </Button>
          <Button size="sm" variant="ghost" onclick={() => edit(job)} title="Edit">
            <Pencil size={13} />
          </Button>
          <Button size="sm" variant="ghost" onclick={() => remove(job)} title="Delete">
            <Trash2 size={13} />
            {confirming === job.id ? "Confirm" : ""}
          </Button>
        </div>
      </div>
    {/each}
  {/if}
</SettingsCard>