<script lang="ts">
  import { Braces, Calendar, File as FileIcon, FileCode, GitBranch, GripVertical, Hash, Link, List, Mail, MapPin, Settings2, ToggleLeft, Type, X } from "@lucide/svelte";
  import { untrack } from "svelte";
  import { fly, slide } from "svelte/transition";
  import { api, type Collection, type NewField, type RuleSet } from "$lib/api";
  import { app, type RuleKey } from "$lib/state.svelte";
  import { draftField, fieldOptions, type DraftField } from "$lib/fieldDraft";
  import Button from "$lib/components/ui/Button.svelte";
  import Input from "$lib/components/ui/Input.svelte";
  import FieldSettings from "$lib/components/FieldSettings.svelte";
  import NewFieldButton from "$lib/components/NewFieldButton.svelte";

  let {
    collection,
    onclose,
    onsaved,
  }: {
    /** The collection being edited, or null when creating one. */
    collection: Collection | null;
    onclose: () => void;
    onsaved: () => void;
  } = $props();

  const RULES: { key: RuleKey; label: string }[] = [
    { key: "listRule", label: "List" },
    { key: "viewRule", label: "View" },
    { key: "createRule", label: "Create" },
    { key: "updateRule", label: "Update" },
    { key: "deleteRule", label: "Delete" },
  ];

  // Only the types this server can create; the icons cover stored types too.
  const TYPES = [
    { type: "text", label: "Text", icon: Type },
    { type: "editor", label: "Editor", icon: FileCode },
    { type: "number", label: "Number", icon: Hash },
    { type: "bool", label: "Bool", icon: ToggleLeft },
    { type: "email", label: "Email", icon: Mail },
    { type: "url", label: "URL", icon: Link },
    { type: "date", label: "Date", icon: Calendar },
    { type: "select", label: "Select", icon: List },
    { type: "json", label: "JSON", icon: Braces },
    { type: "file", label: "File", icon: FileIcon },
    { type: "relation", label: "Relation", icon: GitBranch },
    { type: "geoPoint", label: "Geo point", icon: MapPin },
  ] as const;

  function typeIcon(type: string) {
    return TYPES.find((entry) => entry.type === type)?.icon ?? Type;
  }

  type RuleMode = "locked" | "public" | "custom";
  type DraftRules = Record<RuleKey, { mode: RuleMode; value: string }>;
  function draftRules(rules: RuleSet): DraftRules {
    const draft = {} as DraftRules;
    for (const { key } of RULES) {
      const value = rules[key];
      draft[key] =
        value === null
          ? { mode: "locked", value: "" }
          : value === ""
            ? { mode: "public", value: "" }
            : { mode: "custom", value };
    }
    return draft;
  }

  function rulesFrom(draft: DraftRules): RuleSet {
    const rules = {} as RuleSet;
    for (const { key } of RULES) {
      rules[key] =
        draft[key].mode === "locked" ? null : draft[key].mode === "public" ? "" : draft[key].value;
    }
    return rules;
  }

  let nextKey = 0;

  // The draft is seeded once and edited locally; save writes it back.
  const initial = untrack(() => collection);
  let name = $state(initial?.name ?? "");
  let type = $state(initial?.type ?? "base");
  // System fields (id, created, updated, an auth collection's columns) are the
  // server's: they are not listed and never sent back.
  let fields = $state<DraftField[]>(
    (initial?.fields ?? [])
      .filter((field) => !field.system)
      .map((field) => draftField(field, `f${nextKey++}`)),
  );
  let rules = $state(
    draftRules(
      initial?.rules ?? {
        listRule: null,
        viewRule: null,
        createRule: null,
        updateRule: null,
        deleteRule: null,
      },
    ),
  );
  let tab = $state<"fields" | "rules">("fields");
  let error = $state("");
  let busy = $state(false);

  /** A field that already exists: the server ignores its type, flags and options. */
  const stored = (field: DraftField) => field.id !== "";

  let listEl: HTMLDivElement | undefined = $state();
  let draggingKey = $state<string | null>(null);

  // Reorder by pointer so the handle works without the browser's drag gesture
  // (a `draggable` flag set from state only takes effect on the next mousedown).
  function startDrag(event: PointerEvent, field: DraftField) {
    if (event.button !== 0 || !listEl) return;
    const handle = event.currentTarget as HTMLElement;
    handle.setPointerCapture(event.pointerId);
    draggingKey = field.key;
    // Row midpoints at drag start: they set the target, so rows moving under the
    // pointer cannot feed back into the calculation.
    const middles = [...listEl.children].map((row) => {
      const rect = row.getBoundingClientRect();
      return rect.top + rect.height / 2;
    });

    const move = (event: PointerEvent) => {
      const from = fields.findIndex((entry) => entry.key === draggingKey);
      if (from < 0) return;
      let to = middles.findIndex((middle) => event.clientY < middle);
      if (to < 0) to = middles.length - 1;
      if (to === from) return;
      const [moved] = fields.splice(from, 1);
      fields.splice(to, 0, moved);
    };
    const end = () => {
      draggingKey = null;
      handle.removeEventListener("pointermove", move);
      handle.removeEventListener("pointerup", end);
      handle.removeEventListener("pointercancel", end);
      if (handle.hasPointerCapture(event.pointerId)) handle.releasePointerCapture(event.pointerId);
    };
    handle.addEventListener("pointermove", move);
    handle.addEventListener("pointerup", end);
    handle.addEventListener("pointercancel", end);
  }

  const slug = (value: string) =>
    value
      .toLowerCase()
      .replace(/[^a-z0-9_]+/g, "_")
      .replace(/^_+/, "");
  const fieldName = (value: string) =>
    value.replace(/[^A-Za-z0-9_]+/g, "_").replace(/^[^A-Za-z]+/, "");

  function addField(fieldType: string) {
    const taken = new Set(fields.map((field) => field.name.toLowerCase()));
    let field = fieldType;
    for (let n = 2; taken.has(field.toLowerCase()); n++) field = `${fieldType}${n}`;
    fields.push(
      draftField(
        { id: "", name: field, type: fieldType, required: false, unique: false, hidden: false, options: {} },
        `f${nextKey++}`,
      ),
    );
  }

  async function save() {
    const url = app.project?.url;
    if (!url || busy) return;
    error = "";
    if (!name.trim()) {
      error = "The collection needs a name.";
      return;
    }
    if (fields.some((field) => !field.name.trim())) {
      error = "Every field needs a name.";
      return;
    }
    const payload: NewField[] = fields.map((field) => ({
      id: field.id,
      name: field.name.trim(),
      type: field.type,
      required: field.required,
      unique: field.unique,
      hidden: field.hidden,
      options: fieldOptions(field),
    }));

    busy = true;
    try {
      const next = name.trim();
      const saved = collection
        ? await api.updateCollection(
            url,
            collection.name,
            next === collection.name ? null : next,
            rulesFrom(rules),
            payload,
          )
        : await api.createCollection(url, {
            name: next,
            type,
            fields: payload,
            rules: rulesFrom(rules),
          });
      await app.loadCollections();
      app.collection = saved.name;
      app.toast(`${saved.name} ${collection ? "saved" : "created"}.`);
      onsaved();
    } catch (cause) {
      error = String(cause);
    } finally {
      busy = false;
    }
  }
</script>

<svelte:window
  onkeydown={(event) => {
    if (event.key === "Escape" && !busy) onclose();
  }}
/>

<aside
  class="fixed inset-y-3 right-3 z-50 flex w-[620px] max-w-[calc(100vw-24px)] flex-col overflow-hidden rounded-xl border border-base-300 bg-base-100 shadow-xl"
  aria-label={collection ? `Edit ${collection.name}` : "New collection"}
  transition:fly={{ x: 28, duration: 200 }}
>
  <header class="flex items-start gap-3 border-b border-base-300 px-5 py-4">
    <div class="flex min-w-0 flex-1 items-end gap-2">
      <label class="flex min-w-0 flex-1 flex-col gap-1">
        <span class="text-[11px] font-bold uppercase tracking-[0.04em] text-muted">Name</span>
        <input
          class="h-8 w-full rounded-field border border-base-300 bg-base-100 px-2.5 font-mono text-[12px] text-base-content transition-colors placeholder:text-muted-2 hover:border-base-content/25 focus:border-primary focus:outline-none"
          bind:value={name}
          oninput={(event) => (name = slug(event.currentTarget.value))}
          placeholder="posts"
          spellcheck="false"
          autocomplete="off"
        />
      </label>
      <label class="flex w-[132px] flex-col gap-1">
        <span class="text-[11px] font-bold uppercase tracking-[0.04em] text-muted">Type</span>
        <select
          class="h-8 w-full rounded-field border border-base-300 bg-base-100 px-2 text-[12px] text-base-content focus:border-primary focus:outline-none disabled:opacity-50"
          bind:value={type}
          disabled={collection !== null}
          title={collection ? "A collection's type is fixed once it exists." : ""}
        >
          <option value="base">base</option>
          <option value="auth">auth</option>
        </select>
      </label>
    </div>
    <button
      type="button"
      class="mt-4 grid size-[26px] place-items-center rounded-field text-muted transition-colors hover:bg-base-300 hover:text-base-content"
      aria-label="Close"
      onclick={onclose}
    >
      <X size={15} />
    </button>
  </header>

  <nav class="flex shrink-0 gap-1 border-b border-base-300 px-3" aria-label="Sections">
    {#each [["fields", "Fields"], ["rules", "API rules"]] as [value, label] (value)}
      <button
        type="button"
        class="-mb-px border-b-2 px-3 py-2 text-[12px] font-medium transition-colors {tab === value
          ? 'border-primary text-primary'
          : 'border-transparent text-base-content/80 hover:text-base-content'}"
        aria-current={tab === value}
        onclick={() => (tab = value as "fields" | "rules")}
      >
        {label}
        {#if value === "fields" && fields.length}
          <span class="ml-1 text-muted">{fields.length}</span>
        {/if}
      </button>
    {/each}
  </nav>

  <div class="min-h-0 flex-1 overflow-y-auto px-5 py-4">
    {#if tab === "fields"}
      <div class="flex flex-col gap-1.5" bind:this={listEl}>
        {#each fields as field (field.key)}
          {@const Icon = typeIcon(field.type)}
          {@const locked = stored(field)}
          <div
            class="rounded-md border bg-base-300 {draggingKey === field.key
              ? 'border-primary opacity-70'
              : 'border-base-300'}"
            role="listitem"
          >
            <div class="flex items-center gap-2 px-2 py-1.5">
              <button
                type="button"
                class="cursor-grab text-muted-2 hover:text-base-content active:cursor-grabbing"
                title="Drag to reorder"
                aria-label={`Reorder ${field.name}`}
                onpointerdown={(event) => startDrag(event, field)}
              >
                <GripVertical size={13} />
              </button>
              <Icon size={14} class="shrink-0 text-muted" />
              <input
                class="h-7 min-w-0 flex-1 rounded-field border border-transparent bg-transparent px-1.5 font-mono text-[12px] text-base-content placeholder:text-muted-2 hover:border-base-300 focus:border-primary focus:outline-none"
                bind:value={field.name}
                oninput={(event) => (field.name = fieldName(event.currentTarget.value))}
                placeholder="field_name"
                spellcheck="false"
              />
              {#if field.type === "select"}
                <select
                  class="h-7 w-[76px] rounded-field border border-base-300 bg-base-100 px-1 text-[11px] text-base-content focus:border-primary focus:outline-none disabled:border-transparent disabled:bg-transparent disabled:opacity-60"
                  bind:value={field.multiselect}
                  disabled={locked}
                  title="Single value or a list"
                >
                  <option value="single">single</option>
                  <option value="multi">multi</option>
                </select>
              {/if}
              <button
                type="button"
                class="grid size-[26px] place-items-center rounded-field transition-colors hover:bg-base-300 hover:text-base-content {field.open
                  ? 'bg-base-300 text-primary'
                  : 'text-muted'}"
                aria-label={`Settings for ${field.name}`}
                aria-expanded={field.open}
                title="Field settings"
                onclick={() => (field.open = !field.open)}
              >
                <Settings2 size={13} />
              </button>
            </div>

            {#if field.open}
              <div class="border-t border-base-300 p-2" transition:slide={{ duration: 150 }}>
                <FieldSettings
                  {field}
                  {locked}
                  onremove={() => (fields = fields.filter((entry) => entry.key !== field.key))}
                />
              </div>
            {/if}
          </div>
        {/each}
      </div>

      {#if fields.length === 0}
        <p class="rounded-md border border-dashed border-base-300 px-3 py-5 text-center text-[11px] text-muted">
          No fields yet.
        </p>
      {/if}

      <div class="mt-3">
        <NewFieldButton onadd={addField} />
      </div>

      <p class="mt-3 text-[11px] leading-4 text-muted-2">
        id, created and updated are added automatically. Drag a row by its handle to change the
        order; the order is saved with the collection.
      </p>
    {:else}
      <div class="flex flex-col divide-y divide-base-300 rounded-md border border-base-300">
        {#each RULES as rule (rule.key)}
          <div class="grid grid-cols-[64px_96px_1fr] items-center gap-2 px-3 py-2">
            <span class="text-[12px] font-medium">{rule.label}</span>
            <select class="h-7 w-full rounded-field border border-base-300 bg-base-100 px-1.5 text-[11px] text-base-content focus:border-primary focus:outline-none"
            bind:value={rules[rule.key].mode}>
              <option value="locked">Locked</option>
              <option value="public">Public</option>
              <option value="custom">Custom</option>
            </select>
            {#if rules[rule.key].mode === "custom"}
              <Input
                class="h-7 text-[11px]"
                mono
                bind:value={rules[rule.key].value}
                placeholder="id = @request.auth.id"
                spellcheck="false"
              />
            {:else}
              <span class="truncate text-[11px] text-muted-2">
                {rules[rule.key].mode === "locked" ? "nobody" : "anybody"}
              </span>
            {/if}
          </div>
        {/each}
      </div>
      <p class="mt-3 text-[11px] leading-4 text-muted-2">
        Locked keeps everyone out, public lets anyone through, custom takes a filter expression.
      </p>
    {/if}
  </div>

  {#if error}
    <p class="shrink-0 border-t border-base-300 bg-error/10 px-5 py-2 text-[11px] leading-4 text-error">
      {error}
    </p>
  {/if}

  <footer class="flex shrink-0 items-center justify-end gap-2 border-t border-base-300 px-5 py-3">
    <Button variant="ghost" onclick={onclose}>Close</Button>
    <Button disabled={busy} onclick={() => void save()}>
      {busy ? "Saving…" : collection ? "Save" : "Create collection"}
    </Button>
  </footer>
</aside>
