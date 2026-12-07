<script lang="ts">
  import { X } from "@lucide/svelte";
  import { toast } from "$lib/utils/toast.svelte";
  import { slide } from "svelte/transition";
</script>

<div
  class="pointer-events-none fixed right-4 bottom-4 z-50 flex w-[340px] flex-col gap-2"
>
  {#each toast.items as item (item.id)}
    <div
      transition:slide
      class="pointer-events-auto flex items-start gap-2 rounded-field border px-3 py-2.5 text-[12px] leading-4 shadow-xl {item.kind ===
      'error'
        ? 'border-error/40 bg-error/10 text-error'
        : ' bg-base-100 text-base-content'}"
      role="status"
    >
      <p class="flex-1">{item.message}</p>
      <button
        type="button"
        class="grid size-5 shrink-0 place-items-center rounded-field text-muted hover:bg-base-300 hover:text-base-content"
        aria-label="Dismiss"
        onclick={() => toast.dismiss(item.id)}
      >
        <X size={12} />
      </button>
    </div>
  {/each}
</div>
