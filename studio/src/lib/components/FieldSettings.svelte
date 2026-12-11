<script lang="ts">
  import { Plus, Trash, X } from "@lucide/svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import Input from "$lib/components/ui/Input.svelte";
  import type { DraftField } from "$lib/fieldDraft";
  import { app } from "$lib/state.svelte";
  import Dropdown from "$lib/components/ui/Dropdown.svelte";

  let {
    field,
    onremove,
  }: {
    /** The draft field whose settings are shown; mutated in place. */
    field: DraftField;
    onremove: () => void;
  } = $props();

  // PocketBase's panel shows Required for the types that can be empty.
  const needsRequired = () =>
    ["text", "editor", "email", "url", "select", "relation", "file"].includes(field.type);

  // A relation may point at any collection; by name, which is how the db stores it.
  const targets = $derived(
    app.collections.map((entry) => ({ value: entry.name, label: entry.name })),
  );

  // The columns a related record can be named by, from the collection it points at.
  const displayFields = $derived(
    (app.collections.find((entry) => entry.name === field.collection)?.fields ?? []).map(
      (entry) => ({ value: entry.name, label: entry.name }),
    ),
  );

  const card = "flex flex-col gap-1 rounded-md border bg-base-100 p-2";
  const label = "text-[11px] font-medium text-base-content/80";
  const input = "h-7 text-[11px]";
</script>

<div class="flex flex-col gap-2">
  {#if field.type === "text" || field.type === "editor"}
    <label class="{card} flex-row items-center gap-2">
      <input type="checkbox" bind:checked={field.multiline} />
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
          placeholder="No max limit"
        />
      </label>
      <label class={card}>
        <span class={label}>Validation pattern</span>
        <Input
          class="{input} font-mono"
          bind:value={field.pattern}
          placeholder="e.g. ^[a-z0-9]+$"
          spellcheck="false"
        />
      </label>
      <label class={card}>
        <span class={label}>Autogenerate pattern</span>
        <Input
          class="{input} font-mono"
          bind:value={field.autogenerate}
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
          placeholder="No min limit"
        />
      </label>
      <label class={card}>
        <span class={label}>Max</span>
        <Input
          class={input}
          type="number"
          bind:value={field.max}
          placeholder="No max limit"
        />
      </label>
    </div>
    <label class="{card} flex-row items-center gap-2">
      <input type="checkbox" bind:checked={field.onlyInt} />
      <span class="text-[11px] text-base-content/80">Integers only</span>
    </label>
  {:else if field.type === "email" || field.type === "url"}
    <div class="grid grid-cols-2 gap-2">
      <label class={card}>
        <span class={label}>Except domains</span>
        <Input
          class={input}
          bind:value={field.exceptDomains}
          disabled={field.onlyDomains.trim() !== ""}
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
          disabled={field.exceptDomains.trim() !== ""}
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
        />
      </label>
      <label class={card}>
        <span class={label}>Max date</span>
        <Input
          class={input}
          type="datetime-local"
          step="1"
          bind:value={field.max}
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
              placeholder="option"
              spellcheck="false"
            />
            <Button
              variant="ghost"
              size="sm"
              class="size-[26px] px-0 text-muted"
              aria-label={`Remove option ${i + 1}`}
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
          placeholder="Pick a collection"
          aria-label="Target collection"
        />
      </label>
      <label class="{card} col-span-2">
        <span class={label}>Display field</span>
        <Dropdown
          size="sm"
          options={displayFields}
          bind:value={field.displayField}
          clearable={false}
          placeholder="Record id"
          aria-label="Display field"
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
            placeholder="Unlimited"
          />
        </label>
      {/if}
      <label class="{card} col-span-2">
        <span class={label}>Allowed types</span>
        <Input
          class="{input} font-mono"
          bind:value={field.mimeTypes}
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
      placeholder="Shown next to the input"
    />
  </label>

  <div
    class="mt-1 flex flex-wrap items-center gap-3 border-t pt-2 text-[11px] text-base-content/80"
  >
    {#if needsRequired()}
      <label class="flex items-center gap-1.5">
        <input type="checkbox" bind:checked={field.required} />
        Required
      </label>
    {/if}
    <label class="flex items-center gap-1.5">
      <input type="checkbox" bind:checked={field.unique} />
      Unique
    </label>
    <label class="flex items-center gap-1.5">
      <input type="checkbox" bind:checked={field.indexed} />
      Indexed
    </label>
    <label class="flex items-center gap-1.5">
      <input
        type="checkbox"
        bind:checked={field.presentable}
        disabled={field.hidden}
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
        onchange={() => {
          if (field.hidden) field.presentable = false;
        }}
      />
      Hidden
    </label>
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
  </div>
</div>
