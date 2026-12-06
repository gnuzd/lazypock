<script lang="ts">
  import type { Snippet } from "svelte";
  import { fade, fly } from "svelte/transition";
  import { quintOut } from "svelte/easing";
  import { X } from "@lucide/svelte";
  import type { DrawerPosition, DrawerSize } from "$lib/utils/drawer.svelte";
  import { cn } from "$lib/utils/cn";
  import Button from "./Button.svelte";

  type Props = {
    open: boolean;
    title?: string;
    /** Leave the content unpadded and unscrolled: the drawer fills it edge to edge. */
    flush?: boolean;
    size?: DrawerSize;
    position?: DrawerPosition;
    dismissible?: boolean;
    onclose: () => void;
    children: Snippet;
  };

  let {
    open,
    title,
    flush = false,
    size = "md",
    position = "right",
    dismissible = true,
    onclose,
    children,
  }: Props = $props();

  const sizeClasses: Record<DrawerSize, string> = {
    sm: "w-80",
    md: "w-96",
    lg: "w-[32rem]",
    xl: "w-[48rem]",
    full: "w-screen",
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
    class="fixed inset-0 z-40 bg-black/50"
    transition:fade|global={{ duration: 160 }}
    onclick={() => dismissible && onclose()}
  ></div>

  <div
    class={cn(
      "fixed inset-y-2 z-50 flex max-w-[95vw] flex-col overflow-hidden rounded-box border border-base-300 bg-base-100 shadow-2xl",
      position === "left" ? "left-2" : "right-2",
      sizeClasses[size],
    )}
    transition:fly|global={{
      x: position === "left" ? -400 : 400,
      duration: 240,
      easing: quintOut,
    }}
    role="dialog"
    aria-modal="true"
    aria-label={title}
  >
    {#if title}
      <header
        class="flex shrink-0 items-center justify-between border-b border-base-300 px-4 py-2.5"
      >
        <h2 class="text-[13px] font-semibold">{title}</h2>
        {#if dismissible}
          <Button
            variant="ghost"
            size="sm"
            class="size-[26px] px-0"
            onclick={onclose}
          >
            <X size={15} />
          </Button>
        {/if}
      </header>
    {/if}

    <div
      class={cn(
        "min-h-0 flex-1",
        flush ? "overflow-hidden" : "overflow-y-auto px-5 py-4",
      )}
    >
      {@render children()}
    </div>
  </div>
{/if}
