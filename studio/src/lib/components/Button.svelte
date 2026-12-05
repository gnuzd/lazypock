<script lang="ts">
  import type { Snippet } from "svelte";

  type Props = {
    variant?: "primary" | "outline" | "ghost" | "danger";
    size?: "md" | "sm";
    type?: "button" | "submit";
    disabled?: boolean;
    onclick?: (event: MouseEvent) => void;
    class?: string;
    children: Snippet;
  };

  let {
    variant = "primary",
    size = "md",
    type = "button",
    disabled = false,
    onclick,
    class: cls = "",
    children,
  }: Props = $props();
</script>

<button
  {type}
  {disabled}
  {onclick}
  class="btn btn-{variant} {size === 'sm' ? 'btn-sm' : ''} {cls}"
>
  {@render children()}
</button>
