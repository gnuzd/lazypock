<script lang="ts">
  import type { Snippet } from "svelte";

  let {
    title,
    description = "",
    actions,
    footer,
    children,
  }: {
    title: string;
    description?: string;
    /** Header-right controls, e.g. a `+ New` button. */
    actions?: Snippet;
    /** Bottom action bar, e.g. a Save button. */
    footer?: Snippet;
    children: Snippet;
  } = $props();
</script>

<section class="rounded-box border bg-base-100 overflow-hidden">
  <header class="flex items-start justify-between gap-3 border-b px-5 py-3.5">
    <div class="min-w-0">
      <h2 class="text-[13px] font-semibold">{title}</h2>
      {#if description}
        <p class="mt-0.5 text-[11px] leading-4 text-muted">{description}</p>
      {/if}
    </div>
    {#if actions}
      {@render actions()}
    {/if}
  </header>
  <div class="divide-y">{@render children()}</div>
  {#if footer}
    <div class="flex justify-end gap-2 border-t bg-base-200/40 px-5 py-3">
      {@render footer()}
    </div>
  {/if}
</section>
