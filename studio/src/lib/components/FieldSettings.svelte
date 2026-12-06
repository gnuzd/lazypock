<script lang="ts">
  import { Plus, Trash, X } from "@lucide/svelte";
  import type { DraftField } from "$lib/fieldDraft";

  let {
    field,
    locked,
    onremove,
  }: {
    /** The draft field whose settings are shown; mutated in place. */
    field: DraftField;
    /** The field exists on the server: type, flags and options are fixed. */
    locked: boolean;
    onremove: () => void;
  } = $props();

  // PocketBase's panel shows Required for the types that can be empty.
  const needsRequired = () => ["text", "editor", "email", "url", "select"].includes(field.type);

  const card = "flex flex-col gap-1 rounded-md border border-base-300/60 bg-base-100 p-2";
  const label = "text-[11px] font-medium text-base-content/80";
  const input = "input h-7 text-[11px]";
</script>

<div class="flex flex-col gap-2">
  {#if field.type === "text" || field.type === "editor"}
    <label class="{card} flex-row items-center gap-2">
      <input type="checkbox" bind:checked={field.multiline} disabled={locked} />
      <span class="text-[11px] text-base-content/80">Multiline (textarea)</span>
    </label>
    <div class="grid grid-cols-2 gap-2">
      <label class={card}>
        <span class={label}>Min length</span>
        <input
          class={input}
          type="number"
          min="0"
          bind:value={field.min}
          disabled={locked}
          placeholder="No min limit"
        />
      </label>
      <label class={card}>
        <span class={label}>Max length</span>
        <input
          class={input}
          type="number"
          min="0"
          bind:value={field.max}
          disabled={locked}
          placeholder="No max limit"
        />
      </label>
      <label class={card}>
        <span class={label}>Validation pattern</span>
        <input
          class="{input} font-mono"
          bind:value={field.pattern}
          disabled={locked}
          placeholder="e.g. ^[a-z0-9]+$"
          spellcheck="false"
        />
      </label>
      <label class={card}>
        <span class={label}>Autogenerate pattern</span>
        <input
          class="{input} font-mono"
          bind:value={field.autogenerate}
          disabled={locked}
          placeholder="e.g. [a-z0-9]{30}"
          spellcheck="false"
        />
      </label>
    </div>
  {:else if field.type === "number"}
    <div class="grid grid-cols-2 gap-2">
      <label class={card}>
        <span class={label}>Min</span>
        <input
          class={input}
          type="number"
          bind:value={field.min}
          disabled={locked}
          placeholder="No min limit"
        />
      </label>
      <label class={card}>
        <span class={label}>Max</span>
        <input
          class={input}
          type="number"
          bind:value={field.max}
          disabled={locked}
          placeholder="No max limit"
        />
      </label>
    </div>
    <label class="{card} flex-row items-center gap-2">
      <input type="checkbox" bind:checked={field.onlyInt} disabled={locked} />
      <span class="text-[11px] text-base-content/80">Integers only</span>
    </label>
  {:else if field.type === "email" || field.type === "url"}
    <div class="grid grid-cols-2 gap-2">
      <label class={card}>
        <span class={label}>Except domains</span>
        <input
          class={input}
          bind:value={field.exceptDomains}
          disabled={locked || field.onlyDomains.trim() !== ""}
          placeholder="spam.test, evil.test"
          spellcheck="false"
          onchange={() => (field.exceptDomains = field.exceptDomains.trim())}
        />
      </label>
      <label class={card}>
        <span class={label}>Only domains</span>
        <input
          class={input}
          bind:value={field.onlyDomains}
          disabled={locked || field.exceptDomains.trim() !== ""}
          placeholder="example.com"
          spellcheck="false"
          onchange={() => (field.onlyDomains = field.onlyDomains.trim())}
        />
      </label>
    </div>
  {:else if field.type === "date"}
    <div class="grid grid-cols-2 gap-2">
      <label class={card}>
        <span class={label}>Min date</span>
        <input class={input} type="datetime-local" step="1" bind:value={field.min} disabled={locked} />
      </label>
      <label class={card}>
        <span class={label}>Max date</span>
        <input class={input} type="datetime-local" step="1" bind:value={field.max} disabled={locked} />
      </label>
    </div>
  {:else if field.type === "select"}
    <div class={card}>
      <span class={label}>Values</span>
      <div class="flex flex-col gap-1">
        {#each field.values as value, i (i)}
          <div class="flex items-center gap-1">
            <input
              class="{input} flex-1"
              bind:value={field.values[i]}
              disabled={locked}
              placeholder="option"
              spellcheck="false"
            />
            <button
              type="button"
              class="grid size-[26px] place-items-center rounded-field text-muted transition-colors hover:bg-base-300 hover:text-base-content"
              aria-label={`Remove option ${i + 1}`}
              disabled={locked}
              onclick={() => (field.values = field.values.filter((_, j) => j !== i))}
            >
              <X size={12} />
            </button>
          </div>
        {/each}
        <button
          type="button"
          class="inline-flex h-6 w-fit items-center gap-1 rounded-field px-1 text-[11px] font-medium text-base-content/80 transition-colors hover:bg-base-300 hover:text-base-content"
          disabled={locked}
          onclick={() => (field.values = [...field.values, ""])}
        >
          <Plus size={11} /> Add option
        </button>
      </div>
    </div>
    {#if field.multiselect === "multi"}
      <label class={card}>
        <span class={label}>Max select</span>
        <input
          class={input}
          type="number"
          min="2"
          bind:value={field.maxSelect}
          disabled={locked}
          placeholder="Defaults to 10"
        />
      </label>
    {/if}
  {:else if field.type === "json"}
    <label class={card}>
      <span class={label}>Max size (bytes)</span>
      <input
        class={input}
        type="number"
        min="0"
        bind:value={field.maxSize}
        disabled={locked}
        placeholder="No limit"
      />
    </label>
  {/if}

  <label class={card}>
    <span class={label}>Help text</span>
    <input class={input} bind:value={field.help} disabled={locked} placeholder="Shown next to the input" />
  </label>

  {#if locked}
    <p class="text-[11px] leading-4 text-muted-2">
      Type, flags and options are fixed once the field exists; remove and re-add it to change them.
    </p>
  {/if}

  <div class="mt-1 flex flex-wrap items-center gap-3 border-t border-base-300/60 pt-2 text-[11px] text-base-content/80">
    {#if needsRequired()}
      <label class="flex items-center gap-1.5">
        <input type="checkbox" bind:checked={field.required} disabled={locked} />
        Required
      </label>
    {/if}
    <label class="flex items-center gap-1.5">
      <input type="checkbox" bind:checked={field.unique} disabled={locked} />
      Unique
    </label>
    <label class="flex items-center gap-1.5">
      <input type="checkbox" bind:checked={field.indexed} disabled={locked} />
      Indexed
    </label>
    <label class="flex items-center gap-1.5">
      <input
        type="checkbox"
        bind:checked={field.presentable}
        disabled={locked || field.hidden}
        onchange={() => {
          if (field.presentable) field.hidden = false;
        }}
      />
      Presentable
    </label>
    <label class="flex items-center gap-1.5">
      <input
        type="checkbox"
        bind:checked={field.hidden}
        disabled={locked}
        onchange={() => {
          if (field.hidden) field.presentable = false;
        }}
      />
      Hidden
    </label>
    {#if !locked}
      <button
        type="button"
        class="ml-auto grid size-[26px] place-items-center rounded-field text-muted transition-colors hover:bg-base-300 hover:text-error"
        aria-label={`Remove ${field.name}`}
        title="Remove field"
        onclick={onremove}
      >
        <Trash size={13} />
      </button>
    {/if}
  </div>
</div>
