<script lang="ts">
  import type { HTMLInputAttributes } from "svelte/elements";
  import { cn } from "$lib/utils/cn";

  type Props = HTMLInputAttributes & {
    value?: string;
    /** Monospace text, for ids, URLs and expressions. */
    mono?: boolean;
  };

  let { value = $bindable(""), mono = false, class: cls = "", ...rest }: Props = $props();
</script>

<!-- No static `type`, so `bind:value` never coerces to number: drafts keep strings. -->
<input
  bind:value
  class={cn(
    "h-8 w-full rounded-field border border-base-300 bg-base-100 px-2.5 text-[13px] text-base-content transition-colors placeholder:text-muted-2 hover:border-base-content/25 focus:border-primary focus:outline-none disabled:pointer-events-none disabled:opacity-50",
    mono && "font-mono text-[12px]",
    cls,
  )}
  {...rest}
/>
