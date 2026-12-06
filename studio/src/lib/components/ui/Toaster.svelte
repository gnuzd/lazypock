<script lang="ts">
  import { X } from "@lucide/svelte";
  import { app } from "$lib/state.svelte";
</script>

<div class="pointer-events-none fixed right-4 bottom-4 z-50 flex w-[340px] flex-col gap-2">
  {#each app.toasts as toast (toast.id)}
    <div
      class="pointer-events-auto flex items-start gap-2 rounded-field border px-3 py-2.5 text-[12px] leading-4 shadow-xl {toast.kind ===
      'error'
        ? 'border-error/40 bg-error/10 text-error'
        : 'border-base-300 bg-base-100 text-base-content'}"
      role="status"
    >
      <p class="flex-1">{toast.message}</p>
      <button
        type="button"
        class="grid size-5 shrink-0 place-items-center rounded-field text-muted hover:bg-base-300 hover:text-base-content"
        aria-label="Dismiss"
        onclick={() => app.dismiss(toast.id)}
      >
        <X size={12} />
      </button>
    </div>
  {/each}
</div>
