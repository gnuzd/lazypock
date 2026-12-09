<script lang="ts">
  import { onMount } from "svelte";
  import { Channel } from "@tauri-apps/api/core";
  import { ChevronRight, RefreshCw, Trash2 } from "@lucide/svelte";
  import { api, type LogRow } from "$lib/api";
  import { app } from "$lib/state.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import Dropdown from "$lib/components/ui/Dropdown.svelte";
  import { toast } from "$lib/utils/toast.svelte";
  import { slide } from "svelte/transition";

  const PER_PAGE = 100;

  const RETENTION = [
    { value: 0, label: "Off" },
    { value: 7, label: "7 days" },
    { value: 30, label: "30 days" },
    { value: 90, label: "90 days" },
  ];

  const METHOD_OPTIONS = [
    "GET",
    "POST",
    "PATCH",
    "PUT",
    "DELETE",
    "OPTIONS",
  ].map((value) => ({ value, label: value }));
  const STATUS_OPTIONS = [2, 3, 4, 5].map((value) => ({
    value,
    label: `${value}xx`,
  }));

  let rows = $state<LogRow[]>([]);
  let total = $state(0);
  let expanded = $state<number | null>(null);
  let retention = $state(0);
  let loading = $state(false);
  let page = $state(1);
  let confirming = $state(false);
  let method = $state<string | null>(null);
  let statusClass = $state<number | null>(null);
  let collection = $state<string | null>(null);

  const url = $derived(app.project?.url ?? "");
  const collectionOptions = $derived(
    app.collections.map((item) => ({ value: item.name, label: item.name })),
  );
  const filtered = $derived(
    method !== null || statusClass !== null || collection !== null,
  );

  async function load(silent = false) {
    if (!url) return;
    if (!silent) loading = true;
    try {
      const reply = await api.listLogs(url, page, PER_PAGE, {
        method: method ?? "",
        statusClass: statusClass ?? 0,
        collection: collection ?? "",
      });
      rows = reply.items;
      total = reply.totalItems;
      if (expanded !== null && !rows.some((row) => row.id === expanded))
        expanded = null;
    } catch (error) {
      if (!silent) toast.error(String(error));
    } finally {
      loading = false;
    }
  }

  /** A filter change goes back to the first page. */
  function reload() {
    page = 1;
    expanded = null;
    void load();
  }

  const matches = (row: LogRow) =>
    (method === null || row.method === method) &&
    (statusClass === null || Math.floor(row.status / 100) === statusClass) &&
    (collection === null || row.collection === collection);

  onMount(() => {
    void load();
    void api
      .logRetention(url)
      .then((days) => (retention = days))
      .catch(() => {});
    // The server pushes each new row, so the page never polls.
    const channel = new Channel<LogRow>((row) => {
      if (
        page !== 1 ||
        !matches(row) ||
        rows.some((entry) => entry.id === row.id)
      )
        return;
      rows = [row, ...rows].slice(0, PER_PAGE);
      total += 1;
    });
    void api
      .watchLogs(url, channel)
      .catch((error) => toast.error(String(error)));
    return () => void api.unwatchLogs();
  });

  async function clean(days: number) {
    retention = days;
    try {
      retention = await api.setLogRetention(url, days);
    } catch (error) {
      toast.error(String(error));
    }
  }

  /** Two clicks, as everywhere else: the first one asks, the second one clears. */
  async function clear() {
    if (!confirming) {
      confirming = true;
      setTimeout(() => (confirming = false), 4_000);
      return;
    }
    confirming = false;
    try {
      const deleted = await api.clearLogs(url);
      toast.success(
        `${deleted} log ${deleted === 1 ? "entry" : "entries"} deleted.`,
      );
      expanded = null;
      page = 1;
      await load(true);
    } catch (error) {
      toast.error(String(error));
    }
  }

  const time = (value: string) =>
    new Date(value).toLocaleString(undefined, {
      day: "2-digit",
      month: "2-digit",
      year: "numeric",
      hour: "2-digit",
      minute: "2-digit",
      second: "2-digit",
    });

  const duration = (ms: number) => `${ms.toFixed(2)}ms`;
  const statusTone = (status: number) =>
    status >= 500
      ? "text-error"
      : status >= 400
        ? "text-warning"
        : "text-base-content";
  const detail = (value: string) => value || "—";
</script>

<section class="flex h-full flex-col">
  <header class="flex items-center gap-3 border-b px-6 py-4">
    <div>
      <h1 class="text-[15px] font-semibold tracking-tight">Request Logs</h1>
      <p class="mt-0.5 text-[12px] text-muted">
        Every <span class="font-mono">/api</span> request, newest first
      </p>
    </div>
    <div class="ml-auto flex items-center gap-2">
      <span class="text-[12px] text-muted">Auto-clean</span>
      <div class="w-[112px]">
        <Dropdown
          size="sm"
          options={RETENTION}
          value={retention}
          onchange={(value) => void clean(Number(value))}
          clearable={false}
          aria-label="Log retention"
        />
      </div>
      <Button
        variant="outline"
        size="sm"
        onclick={() => void load()}
        disabled={loading}
      >
        <RefreshCw size={12} class={loading ? "animate-spin" : ""} /> Refresh
      </Button>
      <Button
        variant={confirming ? "danger" : "outline"}
        size="sm"
        onclick={() => void clear()}
      >
        <Trash2 size={12} />
        {confirming ? "Confirm clear" : "Clear all"}
      </Button>
    </div>
  </header>

  <div class="flex items-center gap-2 border-b px-6 py-2">
    <div class="w-[112px]">
      <Dropdown
        size="sm"
        options={METHOD_OPTIONS}
        value={method}
        placeholder="Method"
        onchange={(value) => {
          method = (value as string | null) ?? null;
          reload();
        }}
        aria-label="Filter by method"
      />
    </div>
    <div class="w-[96px]">
      <Dropdown
        size="sm"
        options={STATUS_OPTIONS}
        value={statusClass}
        placeholder="Status"
        onchange={(value) => {
          statusClass = (value as number | null) ?? null;
          reload();
        }}
        aria-label="Filter by status"
      />
    </div>
    <div class="w-[148px]">
      <Dropdown
        size="sm"
        options={collectionOptions}
        value={collection}
        placeholder="Collection"
        searchable
        onchange={(value) => {
          collection = (value as string | null) ?? null;
          reload();
        }}
        aria-label="Filter by collection"
      />
    </div>
    {#if filtered}
      <Button
        variant="ghost"
        size="sm"
        onclick={() => {
          method = null;
          statusClass = null;
          collection = null;
          reload();
        }}
      >
        Clear filters
      </Button>
    {/if}
  </div>

  <div class="min-h-0 flex-1 overflow-y-auto">
    {#if rows.length === 0}
      <p class="px-6 py-8 text-[12px] text-muted">
        {loading ? "Loading…" : "No requests logged yet."}
      </p>
    {:else}
      <table class="w-full table-fixed text-left font-mono text-[11px]">
        <thead class="sticky top-0 bg-base-200 text-[11px] text-muted">
          <tr class="border-b">
            <th class="w-[100px] py-2 pr-2 pl-6 font-medium">Method</th>
            <th class="px-2 py-2 font-medium">Path</th>
            <th class="w-[64px] px-2 py-2 font-medium">Status</th>
            <th class="w-[92px] px-2 py-2 font-medium">Duration</th>
            <th class="w-[132px] px-2 py-2 font-medium">IP</th>
            <th class="w-[140px] px-2 py-2 font-medium">Collection</th>
            <th class="w-[172px] py-2 pr-6 pl-2 font-medium">Created</th>
          </tr>
        </thead>
        <tbody>
          {#each rows as row (row.id)}
            <tr
              class="cursor-pointer border-b border-base-300/60 hover:bg-base-300/40"
              onclick={() => (expanded = expanded === row.id ? null : row.id)}
            >
              <td class="py-2 pr-2 pl-6">
                <span class="flex items-center gap-1">
                  <ChevronRight
                    size={11}
                    class="shrink-0 text-muted-2 transition-transform {expanded ===
                    row.id
                      ? 'rotate-90'
                      : ''}"
                  />
                  {row.method}
                </span>
              </td>
              <td class="truncate px-2 py-2" title={row.path}>{row.path}</td>
              <td class="px-2 py-2 {statusTone(row.status)}">{row.status}</td>
              <td class="px-2 py-2 text-muted">{duration(row.durationMs)}</td>
              <td class="px-2 py-2">{detail(row.ip)}</td>
              <td class="truncate px-2 py-2 text-muted"
                >{detail(row.collection)}</td
              >
              <td class="py-2 pr-6 pl-2 text-muted">{time(row.created)}</td>
            </tr>
            {#if expanded === row.id}
              <tr class="border-b border-base-300/60 bg-base-200/60">
                <td colspan="7" class="p-0">
                  <!-- slide needs a block: a table row ignores height and overflow. -->
                  <div transition:slide={{ duration: 180 }}>
                    <dl
                      class="grid grid-cols-[110px_1fr] gap-x-4 gap-y-1.5 px-6 py-3 text-[11px]"
                    >
                      <dt class="text-muted">Method</dt>
                      <dd>{row.method}</dd>
                      <dt class="text-muted">Path</dt>
                      <dd class="break-all">{row.path}</dd>
                      <dt class="text-muted">Status</dt>
                      <dd class={statusTone(row.status)}>{row.status}</dd>
                      <dt class="text-muted">Duration</dt>
                      <dd>{duration(row.durationMs)}</dd>
                      <dt class="text-muted">IP</dt>
                      <dd>{detail(row.ip)}</dd>
                      <dt class="text-muted">User agent</dt>
                      <dd class="break-all">{detail(row.userAgent)}</dd>
                      <dt class="text-muted">Referer</dt>
                      <dd class="break-all">{detail(row.referer)}</dd>
                      <dt class="text-muted">Collection</dt>
                      <dd>{detail(row.collection)}</dd>
                      <dt class="text-muted">Created</dt>
                      <dd>{time(row.created)}</dd>
                      <dt class="text-muted">Updated</dt>
                      <dd>{time(row.updated)}</dd>
                    </dl>
                  </div>
                </td>
              </tr>
            {/if}
          {/each}
        </tbody>
      </table>
    {/if}
  </div>

  <footer class="flex h-8 items-center border-t px-4 text-[11px] text-muted">
    {total}
    {total === 1 ? "entry" : "entries"}
    <span class="ml-auto">newest first · live</span>
    {#if total > PER_PAGE}
      <div class="ml-4 flex items-center gap-1">
        <Button
          variant="ghost"
          size="sm"
          disabled={page === 1}
          onclick={() => {
            page--;
            void load();
          }}
        >
          ‹ Newer
        </Button>
        <span class="px-1">page {page}</span>
        <Button
          variant="ghost"
          size="sm"
          disabled={page * PER_PAGE >= total}
          onclick={() => {
            page++;
            void load();
          }}
        >
          Older ›
        </Button>
      </div>
    {/if}
  </footer>
</section>
