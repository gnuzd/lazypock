<script lang="ts">
  import { onMount } from "svelte";
  import {
    AlertTriangle,
    Clock,
    Cpu,
    HardDrive,
    MemoryStick,
    RefreshCw,
  } from "@lucide/svelte";
  import { LineChart } from "layerchart";
  import { api, type OverviewInfo } from "$lib/api";
  import { app } from "$lib/state.svelte";
  import Button from "$lib/components/ui/Button.svelte";

  /** One point of the chart: both series as a percentage of their total. */
  type Sample = { at: Date; cpu: number; memory: number };

  const POLL_MS = 5_000;
  /** Ten minutes at one sample per poll. */
  const KEEP = 120;
  /** Above this the bar and the strip both turn warning. */
  const HIGH = 90;

  const SERIES = [
    { key: "cpu", label: "CPU", value: "cpu", color: "var(--color-primary)" },
    {
      key: "memory",
      label: "Memory",
      value: "memory",
      color: "var(--color-info)",
    },
  ];

  let latest = $state<OverviewInfo | null>(null);
  let samples = $state<Sample[]>([]);
  let error = $state("");
  let loading = $state(false);

  const percent = (used: number, total: number) =>
    total > 0 ? Math.min(100, (used / total) * 100) : 0;

  const cpu = $derived(latest?.cpu ?? 0);
  const memory = $derived(
    percent(latest?.memoryUsed ?? 0, latest?.memoryTotal ?? 0),
  );
  const disk = $derived(percent(latest?.diskUsed ?? 0, latest?.diskTotal ?? 0));
  const updated = $derived(
    samples.length > 0 ? samples[samples.length - 1].at : null,
  );

  /** Everything the strip should say; empty when the host looks fine. */
  const alerts = $derived(
    [
      cpu >= HIGH && `CPU is at ${Math.round(cpu)}%.`,
      memory >= HIGH &&
        `Memory is at ${Math.round(memory)}% of ${bytes(latest?.memoryTotal ?? 0)}.`,
      disk >= HIGH &&
        `Disk is at ${Math.round(disk)}% of ${bytes(latest?.diskTotal ?? 0)}.`,
    ].filter((alert): alert is string => Boolean(alert)),
  );

  async function load() {
    if (!app.project || loading) return;
    loading = true;
    try {
      const info = await api.overview(app.project.url);
      latest = info;
      error = "";
      samples = [
        ...samples,
        {
          at: new Date(),
          cpu: info.cpu,
          memory: percent(info.memoryUsed, info.memoryTotal),
        },
      ].slice(-KEEP);
    } catch (cause) {
      error = String(cause);
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    void load();
    const timer = setInterval(() => void load(), POLL_MS);
    return () => clearInterval(timer);
  });

  function bytes(size: number) {
    if (!size) return "—";
    const units = ["B", "kB", "MB", "GB", "TB"];
    const power = Math.min(
      units.length - 1,
      Math.floor(Math.log(size) / Math.log(1024)),
    );
    const value = size / 1024 ** power;
    return `${value.toFixed(power >= 3 && value < 100 ? 1 : 0)} ${units[power]}`;
  }

  function uptime(secs: number) {
    if (!secs) return "—";
    const days = Math.floor(secs / 86_400);
    const hours = Math.floor((secs % 86_400) / 3_600);
    const minutes = Math.floor((secs % 3_600) / 60);
    if (days > 0) return `${days}d ${hours}h`;
    if (hours > 0) return `${hours}h ${minutes}m`;
    return `${minutes}m`;
  }

  const clock = (at: Date) =>
    at.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });

  const CARD = "rounded-box border bg-base-100 p-4";
  const LABEL =
    "flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-[0.04em] text-muted";
  const VALUE = "mt-2 text-[22px] font-semibold tracking-tight tabular-nums";
  const CAPTION = "mt-0.5 text-[11px] text-muted-2";
</script>

<section class="flex h-full flex-col">
  <header class="flex items-center gap-3 border-b px-6 py-4">
    <div>
      <h1 class="text-[15px] font-semibold tracking-tight">Overview</h1>
      <p class="mt-0.5 text-[12px] text-muted">
        CPU, memory and disk on the machine running this server, sampled every
        {POLL_MS / 1_000} seconds.
      </p>
    </div>
    <div class="ml-auto flex items-center gap-2">
      {#if updated}
        <span class="text-[11px] text-muted-2">
          Updated {clock(updated)}
        </span>
      {/if}
      <Button size="sm" variant="outline" onclick={() => void load()}>
        <RefreshCw size={13} class={loading ? "animate-spin" : ""} />
        Refresh
      </Button>
    </div>
  </header>

  <div class="min-h-0 flex-1 overflow-y-auto p-4">
    <div class="mx-auto flex w-full max-w-[1100px] flex-col gap-3">
      {#if error}
        <div
          class="flex items-start gap-2 rounded-box border border-error/40 bg-error/10 px-4 py-3 text-[12px] text-error"
        >
          <AlertTriangle size={15} class="mt-0.5 shrink-0" />
          <p>{error}</p>
        </div>
      {:else if alerts.length > 0}
        <div
          class="flex items-start gap-2 rounded-box border border-warning/40 bg-warning/10 px-4 py-3 text-[12px] text-warning"
        >
          <AlertTriangle size={15} class="mt-0.5 shrink-0" />
          <div class="flex flex-col gap-0.5">
            {#each alerts as alert (alert)}
              <p>{alert}</p>
            {/each}
          </div>
        </div>
      {/if}

      <div class="grid grid-cols-2 gap-3 lg:grid-cols-4">
        <div class={CARD}>
          <div class={LABEL}><Cpu size={13} /> CPU</div>
          <p class="{VALUE} {cpu >= HIGH ? 'text-warning' : ''}">
            {Math.round(cpu)}%
          </p>
          <p class={CAPTION}>current load</p>
          <div class="mt-2.5 h-1.5 overflow-hidden rounded-full bg-base-200">
            <div
              class="h-full rounded-full {cpu >= HIGH
                ? 'bg-warning'
                : 'bg-primary'}"
              style="width: {cpu}%"
            ></div>
          </div>
        </div>

        <div class={CARD}>
          <div class={LABEL}><MemoryStick size={13} /> Memory</div>
          <p class="{VALUE} {memory >= HIGH ? 'text-warning' : ''}">
            {bytes(latest?.memoryUsed ?? 0)}
          </p>
          <p class={CAPTION}>
            of {bytes(latest?.memoryTotal ?? 0)} ({Math.round(memory)}%)
          </p>
          <div class="mt-2.5 h-1.5 overflow-hidden rounded-full bg-base-200">
            <div
              class="h-full rounded-full {memory >= HIGH
                ? 'bg-warning'
                : 'bg-info'}"
              style="width: {memory}%"
            ></div>
          </div>
        </div>

        <div class={CARD}>
          <div class={LABEL}><HardDrive size={13} /> Disk</div>
          <p class="{VALUE} {disk >= HIGH ? 'text-warning' : ''}">
            {bytes(latest?.diskUsed ?? 0)}
          </p>
          <p class={CAPTION}>
            of {bytes(latest?.diskTotal ?? 0)} ({Math.round(disk)}%)
          </p>
          <div class="mt-2.5 h-1.5 overflow-hidden rounded-full bg-base-200">
            <div
              class="h-full rounded-full {disk >= HIGH
                ? 'bg-warning'
                : 'bg-success'}"
              style="width: {disk}%"
            ></div>
          </div>
        </div>

        <div class={CARD}>
          <div class={LABEL}><Clock size={13} /> Uptime</div>
          <p class={VALUE}>{uptime(latest?.uptimeSecs ?? 0)}</p>
          <p class={CAPTION}>since the host booted</p>
        </div>
      </div>

      <section class="rounded-box border bg-base-100 p-4">
        <div class="flex items-center gap-2">
          <h2 class="text-[13px] font-semibold">Last 10 minutes</h2>
          <div class="ml-auto flex items-center gap-3 text-[11px] text-muted">
            <span class="flex items-center gap-1.5">
              <span class="size-2 rounded-full bg-primary"></span>CPU
            </span>
            <span class="flex items-center gap-1.5">
              <span class="size-2 rounded-full bg-info"></span>Memory
            </span>
          </div>
        </div>
        <div class="mt-2 h-[220px]">
          {#if samples.length > 1}
            <LineChart
              data={samples}
              x="at"
              series={SERIES}
              yDomain={[0, 100]}
              height={220}
              padding={{ left: 34, bottom: 22, right: 10, top: 10 }}
            />
          {:else}
            <div class="grid h-full place-items-center text-[12px] text-muted-2">
              Collecting the first samples…
            </div>
          {/if}
        </div>
      </section>
    </div>
  </div>
</section>
