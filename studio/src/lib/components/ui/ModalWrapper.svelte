<script lang="ts">
  import type { Snippet } from "svelte";
  import { fade, scale } from "svelte/transition";
  import { X } from "@lucide/svelte";
  import Button from "./Button.svelte";
  import { cn } from "$lib/utils/cn";
  import type { ModalSize } from "$lib/utils/modal.svelte";

  type Props = {
    open: boolean;
    title?: string;
    size?: ModalSize;
    dismissible?: boolean;
    /** Leave the content out of the card: it becomes the floating thing on the backdrop. */
    bare?: boolean;
    /** Leave the body padding off: the content brings its own edges. */
    flush?: boolean;
    onclose: () => void;
    children: Snippet;
  };

  let {
    open,
    title,
    size = "md",
    dismissible = true,
    bare = false,
    flush = false,
    onclose,
    children,
  }: Props = $props();

  const sizeClasses: Record<ModalSize, string> = {
    sm: "max-w-sm",
    md: "max-w-md",
    lg: "max-w-lg",
    xl: "max-w-xl",
    full: "max-w-[95vw]",
  };

  $effect(() => {
    if (typeof document === "undefined" || !open) return;
    const previous = document.body.style.overflow;
    document.body.style.overflow = "hidden";
    return () => {
      document.body.style.overflow = previous;
    };
  });

  $effect(() => {
    if (!open || !dismissible) return;
    const handler = (event: KeyboardEvent) => {
      if (event.key === "Escape") onclose();
    };
    window.addEventListener("keydown", handler);
    return () => window.removeEventListener("keydown", handler);
  });
</script>

{#if open}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div
    class="fixed inset-0 z-[60] bg-black/60"
    transition:fade|global={{ duration: 160 }}
    onclick={() => dismissible && onclose()}
  ></div>

  <div class="pointer-events-none fixed inset-0 z-[70] grid place-items-center p-4">
    <div
      class={cn(
        "pointer-events-auto flex max-h-[88vh] w-full flex-col overflow-hidden",
        bare ? "" : "rounded-box border bg-base-100 shadow-2xl",
        sizeClasses[size],
      )}
      transition:scale|global={{ start: 0.96, duration: 180 }}
      role="dialog"
      aria-modal="true"
      aria-label={title}
    >
      {#if title}
        <header class="flex shrink-0 items-center justify-between border-b px-4 py-2.5">
          <h2 class="text-[13px] font-semibold">{title}</h2>
          {#if dismissible}
            <Button variant="ghost" size="sm" class="size-[26px] px-0" onclick={onclose}>
              <X size={15} />
            </Button>
          {/if}
        </header>
      {/if}

      <div class={cn("min-h-0 flex-1", bare ? "" : flush ? "overflow-y-auto" : "overflow-y-auto px-5 py-4")}>
        {@render children()}
      </div>
    </div>
  </div>
{/if}
