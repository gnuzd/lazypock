<script lang="ts">
  import { Radio } from "@lucide/svelte";
  import { app } from "$lib/state.svelte";

  const LEVELS = ["all", "info", "warn", "error"] as const;
  type Level = (typeof LEVELS)[number];

  let level = $state<Level>("all");

  const rows = $derived(
    [...app.logs].reverse().filter((entry) => level === "all" || entry.level === level),
  );

  function time(atMs: number) {
    return new Date(atMs).toISOString().slice(11, 19);
  }
</script>

<section class="flex h-full flex-col">
  <header class="flex items-center gap-3 border-b px-6 py-4">
    <div>
      <h1 class="text-[15px] font-semibold tracking-tight">Logs</h1>
      <p class="mt-0.5 flex items-center gap-1.5 text-[12px] text-muted">
        <Radio size={11} class="text-success" /> Live from the server
      </p>
    </div>
    <div class="ml-auto flex items-center gap-1.5">
      {#each LEVELS as option (option)}
        <button
          class="h-6 rounded-field px-2 text-[11px] font-semibold text-muted transition-colors hover:bg-base-300 aria-pressed:bg-primary/15 aria-pressed:text-primary"
          aria-pressed={level === option}
          onclick={() => (level = option)}
        >
          {option === "all" ? "All" : option[0].toUpperCase() + option.slice(1)}
        </button>
      {/each}
    </div>
  </header>

  <div class="min-h-0 flex-1 overflow-y-auto">
    {#if rows.length === 0}
      <p class="px-6 py-8 text-[12px] text-muted">No {level === "all" ? "" : level} entries yet.</p>
    {:else}
      <ul class="divide-y divide-base-300">
        {#each rows as entry, index (index)}
          <li
            class="grid grid-cols-[64px_52px_1fr_52px_64px] items-center gap-3 px-6 py-2 font-mono text-[11px]"
          >
            <span class="text-muted-2">{time(entry.atMs)}</span>
            <span
              class="inline-flex h-5 w-fit items-center rounded-field px-1.5 text-[11px] font-semibold {entry.level ===
              'error'
                ? 'bg-error/15 text-error'
                : entry.level === 'warn'
                  ? 'bg-warning/15 text-warning'
                  : 'bg-base-300 text-muted'}"
            >
              {entry.level}
            </span>
            <span class="min-w-0 truncate" title={entry.message || entry.path}>
              <span class="text-muted">{entry.method}</span>
              <span class="ml-2 text-base-content">{entry.path}</span>
              {#if entry.message}<span class="ml-2 text-muted">— {entry.message}</span>{/if}
            </span>
            <span class="text-right text-muted-2">{entry.status || "OK"}</span>
            <span class="text-right text-muted-2">{entry.durationMs}ms</span>
          </li>
        {/each}
      </ul>
    {/if}
  </div>

  <footer class="flex h-7 items-center border-t px-4 text-[11px] text-muted">
    {app.logs.length} entries
    <span class="ml-auto">newest first</span>
  </footer>
</section>
