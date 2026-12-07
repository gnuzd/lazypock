<script lang="ts">
  import { Lock, Unlock } from "@lucide/svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import Input from "$lib/components/ui/Input.svelte";
  import { slide } from "svelte/transition";

  let {
    label = "Rule",
    name = "",
    value = $bindable<string | null>(null),
    placeholder = "Leave empty to grant everyone access…",
    disabled = false,
  }: {
    label?: string;
    name?: string;
    /** `null` = superusers only, `""` = public, anything else = the filter. */
    value: string | null;
    placeholder?: string;
    disabled?: boolean;
  } = $props();

  const id = $props.id();
  const locked = $derived(value === null);
  /** Kept while locked so unlocking restores the expression. */
  let previous = "";

  function lock() {
    if (value === null) return;
    previous = value;
    value = null;
  }

  function unlock() {
    value = previous;
  }

  function edit(event: Event & { currentTarget: HTMLInputElement }) {
    value = event.currentTarget.value;
  }
</script>

<div
  class="transition-all relative overflow-hidden rounded-field border bg-base-100"
>
  <label
    for={id}
    class=" relative z-10 flex items-center gap-1 px-3 py-2 text-[11px] font-medium text-muted {locked
      ? 'pointer-events-none'
      : ''}"
  >
    <span>{label}</span>
    <span
      class="transition-opacity duration-150 {locked
        ? 'opacity-100'
        : 'opacity-0'}"
    >
      (superusers only)
    </span>
  </label>

  {#if locked}
    <Button
      variant="ghost"
      class="group/rule absolute inset-0 z-0 items-end justify-end rounded-field bg-base-200 px-3 pb-2 text-[11px] text-success hover:bg-base-300 hover:text-success disabled:opacity-50"
      {disabled}
      onclick={unlock}
    >
      <span
        class="translate-x-1 opacity-0 transition-all duration-150 group-hover/rule:translate-x-0 group-hover/rule:opacity-100"
      >
        Unlock and set custom rule
      </span>
      <Unlock size={16} />
    </Button>
  {:else}
    <div transition:slide={{ duration: 180 }} class="flex items-stretch">
      <Input
        {id}
        value={value ?? ""}
        {placeholder}
        {disabled}
        oninput={edit}
        spellcheck="false"
        class="h-auto rounded-none border-0 bg-transparent px-3 py-2 font-mono text-[12px] hover:border-0"
      />
      <Button
        variant="ghost"
        class="h-auto gap-1 rounded-none border-l px-2.5 text-[11px] text-muted hover:text-success"
        {disabled}
        onclick={lock}
      >
        <Lock size={13} />
        <span class="hidden sm:inline">Set superusers only</span>
      </Button>
    </div>
  {/if}
</div>
