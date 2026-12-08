<script lang="ts">
  import type { HTMLAttributes } from "svelte/elements";
  import { cn } from "$lib/utils/cn";

  type Props = HTMLAttributes<HTMLSpanElement> & {
    variant?: "neutral" | "primary" | "success" | "warning" | "error";
  };

  let { variant = "neutral", class: cls = "", children, ...rest }: Props = $props();

  const VARIANTS = {
    neutral: "bg-base-300 text-muted",
    primary: "bg-primary/15 text-primary",
    success: "bg-success/15 text-success",
    warning: "bg-warning/15 text-warning",
    error: "bg-error/15 text-error",
  };
</script>

<span
  {...rest}
  class={cn(
    "inline-flex h-5 w-fit shrink-0 items-center gap-1 rounded-field px-1.5 text-[11px] font-semibold whitespace-nowrap",
    VARIANTS[variant],
    cls,
  )}
>
  {#if children}
    {@render children()}
  {/if}
</span>
