<script lang="ts">
  import type { Snippet } from "svelte";

  let {
    label = "",
    hint = "",
    children,
  }: {
    /** Left column text. Omit it and the control spans the whole row. */
    label?: string;
    hint?: string;
    children: Snippet;
  } = $props();
</script>

<div
  class="grid grid-cols-1 gap-x-4 gap-y-1.5 px-5 py-3 sm:grid-cols-[180px_minmax(0,1fr)] sm:items-center"
>
  {#if label}
    <div class="min-w-0">
      <p class="text-[13px] text-base-content">{label}</p>
      {#if hint}
        <p class="mt-0.5 text-[11px] leading-4 text-muted-2">{hint}</p>
      {/if}
    </div>
    <div class="min-w-0">{@render children()}</div>
  {:else}
    <div class="min-w-0 sm:col-span-2">{@render children()}</div>
  {/if}
</div>
