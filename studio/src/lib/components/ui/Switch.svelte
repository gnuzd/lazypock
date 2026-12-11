<script lang="ts">
  import type { Snippet } from "svelte";
  import { cn } from "$lib/utils/cn";

  let {
    checked = $bindable(false),
    disabled = false,
    label = "",
    class: cls = "",
    children,
  }: {
    checked?: boolean;
    disabled?: boolean;
    /** Accessible name; pass it when the text sits outside, as in a `SettingRow`. */
    label?: string;
    class?: string;
    /** Visible text; the whole row becomes the button. */
    children?: Snippet;
  } = $props();
</script>

<button
  type="button"
  role="switch"
  aria-checked={checked}
  aria-label={children ? undefined : label || undefined}
  {disabled}
  onclick={() => (checked = !checked)}
  class={cn(
    "items-center gap-2 rounded-field text-left",
    "focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary",
    "disabled:pointer-events-none disabled:opacity-50",
    children ? "flex w-full" : "inline-flex",
    cls,
  )}
>
  {#if children}
    <span class="min-w-0 flex-1">{@render children()}</span>
  {/if}
  <span
    class={cn(
      "relative inline-flex h-5 w-9 shrink-0 items-center rounded-full transition-colors",
      checked ? "bg-primary" : "bg-base-300 ring-1 ring-base-content/15 ring-inset",
    )}
  >
    <span
      class={cn(
        "inline-block size-4 rounded-full bg-base-100 shadow-sm transition-transform",
        checked ? "translate-x-[18px]" : "translate-x-0.5",
      )}
    ></span>
  </span>
</button>