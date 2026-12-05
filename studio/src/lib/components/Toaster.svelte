<script lang="ts">
  import { X } from "@lucide/svelte";
  import { app } from "$lib/state.svelte";
</script>

<div class="pointer-events-none fixed right-4 bottom-4 z-50 flex w-[340px] flex-col gap-2">
  {#each app.toasts as toast (toast.id)}
    <div
      class="pointer-events-auto flex items-start gap-2 rounded-md border px-3 py-2.5 text-[12px] leading-4 shadow-[var(--shadow)] {toast.kind ===
      'error'
        ? 'border-danger/40 bg-danger-soft text-danger'
        : 'border-border bg-panel text-fg'}"
      role="status"
    >
      <p class="flex-1">{toast.message}</p>
      <button class="icon-btn size-5" aria-label="Dismiss" onclick={() => app.dismiss(toast.id)}>
        <X size={12} />
      </button>
    </div>
  {/each}
</div>
