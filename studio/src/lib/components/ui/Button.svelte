<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLButtonAttributes } from "svelte/elements";
  import { cn } from "$lib/utils/cn";

  type Props = Omit<HTMLButtonAttributes, "type" | "onclick"> & {
    variant?: "primary" | "outline" | "ghost" | "danger";
    size?: "md" | "sm";
    type?: "button" | "submit";
    onclick?: (event: MouseEvent) => void;
    class?: string;
    children: Snippet;
  };

  let {
    variant = "primary",
    size = "md",
    type = "button",
    onclick,
    class: cls = "",
    children,
    ...rest
  }: Props = $props();

  const VARIANTS = {
    primary: "bg-primary text-primary-content hover:bg-primary/90",
    outline: "border border-base-300 bg-transparent text-base-content hover:bg-base-300",
    ghost: "text-base-content/80 hover:bg-base-300 hover:text-base-content",
    danger: "bg-error text-error-content hover:bg-error/90",
  };
  const SIZES = { md: "h-8 px-3 text-[13px]", sm: "h-[26px] px-2 text-[12px]" };
</script>

<button
  {type}
  {onclick}
  {...rest}
  class={cn(
    "inline-flex shrink-0 items-center justify-center gap-1.5 rounded-field font-medium whitespace-nowrap transition-colors disabled:pointer-events-none disabled:opacity-45",
    VARIANTS[variant],
    SIZES[size],
    cls,
  )}
>
  {@render children()}
</button>
