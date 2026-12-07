<script lang="ts">
  import { Plus, Trash, X } from "@lucide/svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import Input from "$lib/components/ui/Input.svelte";
  import type { DraftField } from "$lib/fieldDraft";
  import { app } from "$lib/state.svelte";
  import Dropdown from "$lib/components/ui/Dropdown.svelte";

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
  const needsRequired = () =>
    ["text", "editor", "email", "url", "select", "relation", "file"].includes(field.type);

  // A relation may point at any collection; by name, which is how the db stores it.
  const targets = $derived(
    app.collections.map((entry) => ({ value: entry.name, label: entry.name })),
  );

  const card = "flex flex-col gap-1 rounded-md border bg-base-100 p-2";
  const label = "text-[11px] font-medium text-base-content/80";
  const input = "h-7 text-[11px]";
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
        <Input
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
        <Input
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
        <Input
          class="{input} font-mono"
          bind:value={field.pattern}
          disabled={locked}
          placeholder="e.g. ^[a-z0-9]+$"
          spellcheck="false"
        />
      </label>
      <label class={card}>
        <span class={label}>Autogenerate pattern</span>
        <Input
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
        <Input
          class={input}
          type="number"
          bind:value={field.min}
          disabled={locked}
          placeholder="No min limit"
        />
      </label>
      <label class={card}>
        <span class={label}>Max</span>
        <Input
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
        <Input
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
        <Input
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
        <Input
          class={input}
          type="datetime-local"
          step="1"
          bind:value={field.min}
          disabled={locked}
        />
      </label>
      <label class={card}>
        <span class={label}>Max date</span>
        <Input
          class={input}
          type="datetime-local"
          step="1"
          bind:value={field.max}
          disabled={locked}
        />
      </label>
    </div>
  {:else if field.type === "select"}
    <div class={card}>
      <span class={label}>Values</span>
      <div class="flex flex-col gap-1">
        {#each field.values as value, i (i)}
          <div class="flex items-center gap-1">
            <Input
              class="{input} flex-1"
              bind:value={field.values[i]}
              disabled={locked}
              placeholder="option"
              spellcheck="false"
            />
            <Button
              variant="ghost"
              size="sm"
              class="size-[26px] px-0 text-muted"
              aria-label={`Remove option ${i + 1}`}
              disabled={locked}
              onclick={() => (field.values = field.values.filter((_, j) => j !== i))}
            >
              <X size={12} />
            </Button>
          </div>
        {/each}
        <Button
          variant="ghost"
          size="sm"
          class="h-6 w-fit px-1 text-[11px]"
          disabled={locked}
          onclick={() => (field.values = [...field.values, ""])}
        >
          <Plus size={11} /> Add option
        </Button>
      </div>
    </div>
    {#if field.multiselect === "multi"}
      <label class={card}>
        <span class={label}>Max select</span>
        <Input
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
      <Input
        class={input}
        type="number"
        min="0"
        bind:value={field.maxSize}
        disabled={locked}
        placeholder="No limit"
      />
    </label>
  {:else if field.type === "relation"}
    <div class="grid grid-cols-2 gap-2">
      <label class="{card} col-span-2">
        <span class={label}>Target collection</span>
        <Dropdown
          size="sm"
          options={targets}
          bind:value={field.collection}
          clearable={false}
          disabled={locked}
          placeholder="Pick a collection"
          aria-label="Target collection"
        />
      </label>
      {#if field.multiselect === "multi"}
        <label class={card}>
          <span class={label}>Max select</span>
          <Input
            class={input}
            type="number"
            min="2"
            bind:value={field.maxSelect}
            disabled={locked}
            placeholder="Unlimited"
          />
        </label>
      {/if}
    </div>
  {:else if field.type === "file"}
    <div class="grid grid-cols-2 gap-2">
      <label class={card}>
        <span class={label}>Max size (bytes)</span>
        <Input
          class={input}
          type="number"
          min="0"
          bind:value={field.maxSize}
          disabled={locked}
          placeholder="No limit"
        />
      </label>
      {#if field.multiselect === "multi"}
        <label class={card}>
          <span class={label}>Max files</span>
          <Input
            class={input}
            type="number"
            min="2"
            bind:value={field.maxSelect}
            disabled={locked}
            placeholder="Unlimited"
          />
        </label>
      {/if}
      <label class="{card} col-span-2">
        <span class={label}>Allowed types</span>
        <Input
          class="{input} font-mono"
          bind:value={field.mimeTypes}
          disabled={locked}
          placeholder="image/*, application/pdf"
        />
      </label>
    </div>
  {:else if field.type === "geoPoint"}
    <p class="text-[11px] leading-4 text-muted-2">
      A GeoJSON Point object with two coordinates, longitude first.
    </p>
  {/if}

  <label class={card}>
    <span class={label}>Help text</span>
    <Input
      class={input}
      bind:value={field.help}
      disabled={locked}
      placeholder="Shown next to the input"
    />
  </label>

  {#if locked}
    <p class="text-[11px] leading-4 text-muted-2">
      Type, flags and options are fixed once the field exists; remove and re-add it to change them.
    </p>
  {/if}

  <div
    class="mt-1 flex flex-wrap items-center gap-3 border-t pt-2 text-[11px] text-base-content/80"
  >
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
      <Button
        variant="ghost"
        size="sm"
        class="ml-auto size-[26px] px-0 text-muted hover:text-error"
        aria-label={`Remove ${field.name}`}
        title="Remove field"
        onclick={onremove}
      >
        <Trash size={13} />
      </Button>
    {/if}
  </div>
</div>
