<script lang="ts" module>
  export type Option<T> = {
    value: T;
    label: string;
    description?: string;
    disabled?: boolean;
  };
</script>

<script lang="ts" generics="T">
  import { tick } from "svelte";
  import { fly } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import { Check, ChevronDown, Search, X } from "@lucide/svelte";
  import { cn } from "$lib/utils/cn";

  type Props = {
    options?: Option<T>[];
    /** `T` for a single choice, `T[]` with `multiple`. */
    value?: T | T[] | null;
    onchange?: (value: T | T[] | null) => void;
    multiple?: boolean;
    placeholder?: string;
    emptyText?: string;
    searchable?: boolean;
    /** Filtering happens elsewhere: the query goes out, the options come back. */
    onsearch?: (query: string) => void;
    /** The panel just opened; a good moment for the first page. */
    onopen?: () => void;
    /** The list reached its end; load the next page there. */
    onend?: () => void;
    /** A page is in flight, shown as a row at the bottom. */
    loading?: boolean;
    invalid?: boolean;
    clearable?: boolean;
    disabled?: boolean;
    size?: "sm" | "md";
    class?: string;
    "aria-label"?: string;
    id?: string;
  };

  let {
    options = [],
    value = $bindable(null),
    onchange,
    multiple = false,
    placeholder = "Select…",
    emptyText = "No results",
    searchable = false,
    onsearch,
    onopen,
    onend,
    loading = false,
    invalid = false,
    clearable = true,
    disabled = false,
    size = "md",
    class: cls = "",
    "aria-label": label,
    id,
  }: Props = $props();

  const uid = $props.id();
  const listId = $derived(id ?? `dropdown-${uid}`);

  let open = $state(false);
  let query = $state("");
  let active = $state(0);
  let root: HTMLDivElement | undefined = $state();
  let trigger: HTMLButtonElement | undefined = $state();
  let search: HTMLInputElement | undefined = $state();
  let place = $state({ left: 0, top: 0, width: 0, maxHeight: 260 });

  const floor = 24;
  const sizes = {
    sm: { trigger: "h-7 px-2 text-[12px]", option: "px-2 py-1 text-[12px]", search: "px-2 py-1.5" },
    md: {
      trigger: "h-8 px-2.5 text-[13px]",
      option: "px-2.5 py-1.5 text-[13px]",
      search: "px-2.5 py-2",
    },
  };

  const chosen = $derived(
    (Array.isArray(value) ? value : value === null || value === undefined ? [] : [value]) as T[],
  );
  const labelOf = (optionValue: T) =>
    options.find((option) => option.value === optionValue)?.label ?? String(optionValue);
  const visible = $derived(
    onsearch
      ? options // the caller already answered this query
      : options.filter((option) => option.label.toLowerCase().includes(query.trim().toLowerCase())),
  );

  function show() {
    if (disabled || !trigger) return;
    const rect = trigger.getBoundingClientRect();
    const below = window.innerHeight - rect.bottom - 8;
    const dropDown = below >= 140 || below >= rect.top;
    const maxHeight = Math.min(280, Math.max(floor, dropDown ? below : rect.top - 16));
    place = {
      left: rect.left,
      width: rect.width,
      top: dropDown ? rect.bottom + 4 : rect.top - maxHeight - 4,
      maxHeight,
    };
    query = "";
    active = Math.max(
      0,
      visible.findIndex((option) => chosen.includes(option.value)),
    );
    open = true;
    onopen?.();
    if (searchable) void tick().then(() => search?.focus());
  }

  function close() {
    open = false;
    trigger?.focus();
  }

  function pick(option: Option<T>) {
    if (option.disabled) return;
    if (multiple) {
      value = chosen.includes(option.value)
        ? chosen.filter((entry) => entry !== option.value)
        : [...chosen, option.value];
      onchange?.(value);
      return;
    }
    value = option.value;
    onchange?.(option.value);
    close();
  }

  function clear(event: MouseEvent) {
    event.stopPropagation();
    value = multiple ? [] : null;
    onchange?.(value);
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.key === "Escape" && open) {
      // The drawer also listens for Escape: keep the panel closed, not the drawer.
      event.stopPropagation();
      event.preventDefault();
      close();
      return;
    }
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      if (!open) {
        show();
        return;
      }
      const step = event.key === "ArrowDown" ? 1 : -1;
      active = (active + step + visible.length) % Math.max(1, visible.length);
      return;
    }
    if ((event.key === "Enter" || event.key === " ") && open) {
      event.preventDefault();
      const option = visible[active];
      if (option) pick(option);
      return;
    }
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      show();
    }
  }
</script>

<svelte:window
  onmousedown={(event) => {
    if (open && root && !root.contains(event.target as Node)) open = false;
  }}
  onresize={() => (open = false)}
  onscrollcapture={(event) => {
    // A scroll outside the panel moves the trigger away from it: close.
    if (!open) return;
    const target = event.target as Node | null;
    if (!root || (target && root.contains(target))) return;
    open = false;
  }}
/>

<div class={cn("relative w-full", cls)} bind:this={root} {id} {onkeydown} role="presentation">
  <button
    type="button"
    bind:this={trigger}
    class={cn(
      "flex w-full items-center gap-1.5 rounded-field border bg-base-100 text-left text-base-content transition-colors disabled:pointer-events-none disabled:opacity-50",
      sizes[size].trigger,
      invalid && "border-error",
      open ? "border-primary" : "hover:border-base-content/25",
    )}
    aria-haspopup="listbox"
    aria-expanded={open}
    aria-controls={open ? listId : undefined}
    aria-label={label}
    {disabled}
    onclick={() => (open ? close() : show())}
  >
    <span class="flex min-w-0 flex-1 items-center gap-1">
      {#if chosen.length === 0}
        <span class="truncate text-muted-2">{placeholder}</span>
      {:else if multiple}
        {#each chosen.slice(0, 2) as entry (labelOf(entry))}
          <span
            class="inline-flex h-5 max-w-[45%] items-center truncate rounded-field bg-base-300 px-1.5 text-[11px]"
          >
            {labelOf(entry)}
          </span>
        {/each}
        {#if chosen.length > 2}
          <span class="text-[11px] text-muted">+{chosen.length - 2}</span>
        {/if}
      {:else}
        <span class="truncate">{labelOf(chosen[0])}</span>
      {/if}
    </span>

    {#if clearable && chosen.length > 0 && !disabled}
      <span
        class="grid size-4 shrink-0 place-items-center rounded-field text-muted hover:bg-base-300 hover:text-base-content"
        role="presentation"
        onclick={clear}
      >
        <X size={11} />
      </span>
    {/if}
    <ChevronDown size={13} class="shrink-0 text-muted" />
  </button>

  {#if open}
    <div
      class="fixed z-60 flex flex-col overflow-hidden rounded-box border bg-base-100 shadow-xl"
      style="left: {place.left}px; top: {place.top}px; width: {place.width}px; max-height: {place.maxHeight}px;"
      transition:fly={{ y: -4, duration: 120, easing: cubicOut }}
    >
      {#if searchable}
        <label class="flex items-center gap-1.5 border-b text-muted {sizes[size].search}">
          <Search size={13} aria-hidden="true" />
          <input
            bind:this={search}
            bind:value={query}
            oninput={() => {
              active = 0;
              onsearch?.(query);
            }}
            class="min-w-0 flex-1 bg-transparent text-base-content outline-none placeholder:text-muted-2"
            placeholder="Search…"
            aria-label="Search options"
            spellcheck="false"
          />
        </label>
      {/if}

      <div
        class="min-h-0 flex-1 overflow-y-auto p-1"
        role="listbox"
        aria-multiselectable={multiple}
        id={listId}
        onscroll={(event) => {
          if (!onend || loading) return;
          const list = event.currentTarget;
          if (list.scrollTop + list.clientHeight >= list.scrollHeight - 32) onend();
        }}
      >
        {#if visible.length === 0}
          <p class="px-2 py-3 text-center text-[11px] text-muted-2">{emptyText}</p>
        {:else}
          <!-- unkeyed: a caller repeating a value must not crash the panel -->
          {#each visible as option, index}
            {@const selected = chosen.includes(option.value)}
            <button
              type="button"
              class={cn(
                "flex w-full items-center gap-2 rounded-field text-left",
                sizes[size].option,
                index === active && "bg-base-300",
                selected && "font-medium text-primary",
                option.disabled && "pointer-events-none opacity-40",
              )}
              role="option"
              aria-selected={selected}
              aria-disabled={option.disabled}
              tabindex="-1"
              onclick={() => pick(option)}
              onmouseenter={() => (active = index)}
            >
              <span class="flex min-w-0 flex-1 flex-col">
                <span class="truncate">{option.label}</span>
                {#if option.description}
                  <span class="truncate text-[11px] font-normal text-muted">
                    {option.description}
                  </span>
                {/if}
              </span>
              {#if selected}<Check size={13} class="shrink-0" />{/if}
            </button>
          {/each}
        {/if}
        {#if loading}
          <p class="px-2 py-2 text-center text-[11px] text-muted-2">Loading…</p>
        {/if}
      </div>
    </div>
  {/if}
</div>
