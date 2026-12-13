<script lang="ts">
  import { Loader, Play } from "@lucide/svelte";
  import { onMount } from "svelte";
  import { api, type RunSqlReply, type SqlTable } from "$lib/api";
  import CodeEditor from "$lib/components/CodeEditor.svelte";
  import SettingsCard from "$lib/components/SettingsCard.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import { app } from "$lib/state.svelte";

  let statement = $state("");
  let schema = $state<Record<string, string[]> | null>(null);
  let reply = $state<RunSqlReply | null>(null);
  let error = $state("");
  let running = $state(false);
  /** Which schema load this is, so an older reply cannot clear the newer. */
  let schemaRequest = 0;

  const url = () => app.project?.url ?? "";

  async function loadSchema() {
    const request = ++schemaRequest;
    try {
      const tables = await api.sqlSchema(url());
      if (request !== schemaRequest) return;
      schema = Object.fromEntries(
        tables.map((table: SqlTable) => [
          table.name,
          table.columns.map((column) => column.name),
        ]),
      );
    } catch {
      // Completion is a convenience; the console still runs without it.
    }
  }

  onMount(() => void loadSchema());

  async function run() {
    if (running || !statement.trim()) return;
    running = true;
    error = "";
    try {
      reply = await api.runSql(url(), statement);
    } catch (cause) {
      // The database's own message is the useful part here, not a toast.
      reply = null;
      error = String(cause);
    } finally {
      running = false;
    }
  }

  function onkeydown(event: KeyboardEvent) {
    if ((event.metaKey || event.ctrlKey) && event.key === "Enter") {
      event.preventDefault();
      // Capture, so CodeMirror's own Mod-Enter (a blank line) never fires.
      event.stopPropagation();
      void run();
    }
  }

  const rowCount = (rows: number) =>
    `${rows.toLocaleString()} ${rows === 1 ? "row" : "rows"}`;

  /** Row and write totals across all statements, for the bottom status bar. */
  const totals = $derived({
    rows: reply?.results.reduce((n, result) => n + result.rows.length, 0) ?? 0,
    affected:
      reply?.results.reduce(
        (n, result) => n + (result.columns.length ? 0 : result.affected),
        0,
      ) ?? 0,
  });
</script>

<div onkeydowncapture={onkeydown}>
  <SettingsCard
    title="SQL console"
    description="Runs as the server's own database role; only what the statement says changes."
  >
    <div class="h-[220px] min-h-0 px-1">
      <CodeEditor bind:value={statement} language="sql" {schema} />
    </div>

    <div class="flex items-center justify-between gap-3 px-3 py-2">
      <p class="text-[11px] text-muted">
        <kbd class="rounded border bg-base-300 px-1 font-mono">⌘</kbd>/<kbd
          class="rounded border bg-base-300 px-1 font-mono">Ctrl</kbd
        >
        + <kbd class="rounded border bg-base-300 px-1 font-mono">Enter</kbd> runs
        the statement.
      </p>
      <Button onclick={run} disabled={running || !statement.trim()}>
        {#if running}
          <Loader size={13} class="animate-spin" />
        {:else}
          <Play size={13} />
        {/if}
        Run
      </Button>
    </div>

    {#if error}
      <div class="px-3 pb-3">
        <div
          class="rounded-field border border-error/40 bg-error/5 px-3 py-2.5"
        >
          <p
            class="text-[11px] font-bold uppercase tracking-[0.04em] text-error"
          >
            Query failed
          </p>
          <pre
            class="mt-1 overflow-x-auto font-mono text-[11.5px] whitespace-pre-wrap text-error">{error}</pre>
        </div>
      </div>
    {/if}

    {#if reply}
      {#each reply.results as result, index (index)}
        <div class="min-w-0 px-4 py-3">
          {#if result.columns.length > 0}
            <div class="overflow-x-auto rounded-field border">
              <table class="w-full text-left font-mono text-[11.5px]">
                <thead
                  class="bg-base-200/50 text-[10.5px] uppercase tracking-[0.04em] text-muted"
                >
                  <tr>
                    {#each result.columns as column, columnIndex (columnIndex)}
                      <th class="whitespace-nowrap px-2.5 py-1.5 font-semibold"
                        >{column}</th
                      >
                    {/each}
                  </tr>
                </thead>
                <tbody class="divide-y">
                  {#each result.rows as row, rowIndex (rowIndex)}
                    <tr class="hover:bg-base-200/40">
                      {#each row as cell, cellIndex (cellIndex)}
                        <td
                          class="max-w-[360px] truncate px-2.5 py-1.5 align-top"
                          title={cell ?? "NULL"}
                        >
                          {#if cell === null}
                            <span class="text-muted italic">NULL</span>
                          {:else}
                            {cell}
                          {/if}
                        </td>
                      {/each}
                    </tr>
                  {/each}
                </tbody>
              </table>
            </div>
            {#if result.rows.length === 0}
              <p class="mt-1.5 text-[11px] text-muted">No rows.</p>
            {/if}
            {#if result.truncated}
              <p class="mt-1.5 text-[11px] text-muted">
                Showing the first {rowCount(result.rows.length)}; add a limit to
                see the rest faster.
              </p>
            {/if}
          {:else if result.affected > 0}
            <p class="text-[12px] text-muted">
              {rowCount(result.affected)} affected.
            </p>
          {:else}
            <p class="text-[12px] text-muted">Done.</p>
          {/if}
        </div>
      {/each}

      <div
        class="flex items-baseline justify-between gap-3 bg-base-200/40 px-4 py-2 font-mono text-[11px] text-muted"
      >
        <span>
          {#if reply.results.length === 0}
            Nothing came back.
          {:else}
            {reply.results.length}
            {reply.results.length === 1 ? "statement" : "statements"}
            {#if totals.rows > 0}· {rowCount(totals.rows)}{/if}
            {#if totals.affected > 0}· {rowCount(totals.affected)} affected{/if}
          {/if}
        </span>
        <span class="whitespace-nowrap text-base-content">
          Time:
          {reply.durationMs < 1000
            ? `${reply.durationMs.toFixed(0)} ms`
            : `${(reply.durationMs / 1000).toFixed(2)} s`}
        </span>
      </div>
    {/if}
  </SettingsCard>
</div>
