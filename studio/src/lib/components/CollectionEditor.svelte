<script lang="ts">
  import { Braces, Calendar, File as FileIcon, FileCode, GitBranch, GripVertical, Hash, Link, List, Mail, MapPin, Settings2, ToggleLeft, Type } from "@lucide/svelte";
  import { untrack } from "svelte";
  import { slide } from "svelte/transition";
  import { api, type Collection, type NewField, type RuleSet } from "$lib/api";
  import { app, type RuleKey } from "$lib/state.svelte";
  import { toast } from "$lib/utils/toast.svelte";
  import { draftField, fieldOptions, type DraftField } from "$lib/fieldDraft";
  import Button from "$lib/components/ui/Button.svelte";
  import Input from "$lib/components/ui/Input.svelte";
  import Dropdown from "$lib/components/ui/Dropdown.svelte";
  import FieldSettings from "$lib/components/FieldSettings.svelte";
  import NewFieldButton from "$lib/components/NewFieldButton.svelte";

  let {
    collection,
    onClose,
  }: {
    /** The collection being edited, or null when creating one. */
    collection: Collection | null;
    onClose: () => void;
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
  /** Insertion slot under the pointer, 0…fields.length. */
  let slot = $state<number | null>(null);

  // Reorder by pointer so the handle works without the browser's drag gesture
  // (a `draggable` flag set from state only takes effect on the next mousedown).
  // The list is not touched while dragging: a line marks where the row lands.
  function startDrag(event: PointerEvent, field: DraftField) {
    if (event.button !== 0 || !listEl) return;
    const handle = event.currentTarget as HTMLElement;
    const from = fields.findIndex((entry) => entry.key === field.key);
    if (from < 0) return;
    event.preventDefault();
    handle.setPointerCapture(event.pointerId);
    draggingKey = field.key;
    slot = from;
    // Row bounds at drag start: they set the slot, so rows cannot feed back into
    // the calculation while the pointer moves.
    const bounds = [...listEl.querySelectorAll<HTMLElement>("[data-row]")].map((row) => {
      const rect = row.getBoundingClientRect();
      return { top: rect.top, middle: rect.top + rect.height / 2 };
    });

    const move = (event: PointerEvent) => {
      const next = bounds.filter((bound) => event.clientY >= bound.middle).length;
      slot = Math.min(bounds.length, Math.max(0, next));
    };
    const end = () => {
      handle.removeEventListener("pointermove", move);
      handle.removeEventListener("pointerup", end);
      handle.removeEventListener("pointercancel", end);
      if (handle.hasPointerCapture(event.pointerId)) handle.releasePointerCapture(event.pointerId);
      if (slot !== null) reorder(from, slot);
      draggingKey = null;
      slot = null;
    };
    handle.addEventListener("pointermove", move);
    handle.addEventListener("pointerup", end);
    handle.addEventListener("pointercancel", end);
  }

  function reorder(from: number, target: number) {
    const to = target > from ? target - 1 : target;
    if (to === from) return;
    const next = [...fields];
    const [moved] = next.splice(from, 1);
    next.splice(to, 0, moved);
    fields = next;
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
      toast.success(`${saved.name} ${collection ? "saved" : "created"}.`);
      onClose();
    } catch (cause) {
      error = String(cause);
    } finally {
      busy = false;
    }
  }
</script>

<div class="flex h-full flex-col" aria-label={collection ? `Edit ${collection.name}` : "New collection"}>
  <header class="flex items-start gap-3 border-b border-base-300 px-5 py-4">
    <div class="flex min-w-0 flex-1 items-end gap-2">
      <label class="flex min-w-0 flex-1 flex-col gap-1">
        <span class="text-[11px] font-bold uppercase tracking-[0.04em] text-muted">Name</span>
        <Input
          mono
          bind:value={name}
          oninput={(event) => (name = slug(event.currentTarget.value))}
          placeholder="posts"
          spellcheck="false"
          autocomplete="off"
        />
      </label>
      <label class="flex w-[132px] flex-col gap-1">
        <span class="text-[11px] font-bold uppercase tracking-[0.04em] text-muted">Type</span>
        <Dropdown
          options={[
            { value: "base", label: "base" },
            { value: "auth", label: "auth" },
          ]}
          bind:value={type}
          clearable={false}
          disabled={collection !== null}
          aria-label="Collection type"
        />
      </label>
    </div>
  </header>

  <nav class="flex shrink-0 gap-1 border-b border-base-300 px-3" aria-label="Sections">
    {#each [["fields", "Fields"], ["rules", "API rules"]] as [value, label] (value)}
      <Button
        variant="ghost"
        size="sm"
        class="-mb-px h-auto rounded-none border-b-2 px-3 py-2 hover:bg-transparent {tab === value
          ? 'border-primary text-primary hover:text-primary'
          : 'border-transparent'}"
        aria-current={tab === value}
        onclick={() => (tab = value as "fields" | "rules")}
      >
        {label}
        {#if value === "fields" && fields.length}
          <span class="text-muted">{fields.length}</span>
        {/if}
      </Button>
    {/each}
  </nav>

  <div class="min-h-0 flex-1 overflow-y-auto px-5 py-4">
    {#if tab === "fields"}
      <div class="flex flex-col gap-1.5" bind:this={listEl}>
        {#each fields as field, index (field.key)}
          {@const Icon = typeIcon(field.type)}
          {@const locked = stored(field)}
          {#if draggingKey && slot === index}
            <div class="mx-1 h-0.5 rounded-full bg-primary"></div>
          {/if}
          <div
            data-row
            class="rounded-md border bg-base-300 transition-opacity {draggingKey === field.key
              ? 'border-primary opacity-40'
              : 'border-base-300'}"
            role="listitem"
          >
            <div class="flex items-center gap-2 px-2 py-1.5">
              <Button
                variant="ghost"
                size="sm"
                class="size-[22px] cursor-grab px-0 text-muted-2 hover:bg-transparent hover:text-base-content active:cursor-grabbing"
                aria-label={`Reorder ${field.name}`}
                title="Drag to reorder"
                onpointerdown={(event) => startDrag(event, field)}
              >
                <GripVertical size={13} />
              </Button>
              <Icon size={14} class="shrink-0 text-muted" />
              <Input
                mono
                class="h-7 w-auto flex-1 border-transparent bg-transparent px-1.5 hover:border-base-300"
                bind:value={field.name}
                oninput={(event) => (field.name = fieldName(event.currentTarget.value))}
                placeholder="field_name"
                spellcheck="false"
              />
              {#if field.type === "select"}
                <div class="w-[86px] shrink-0">
                  <Dropdown
                    size="sm"
                    options={[
                      { value: "single", label: "single" },
                      { value: "multi", label: "multi" },
                    ]}
                    bind:value={field.multiselect}
                    clearable={false}
                    disabled={locked}
                    aria-label="Single value or a list"
                  />
                </div>
              {/if}
              <Button
                variant="ghost"
                size="sm"
                class="size-[26px] px-0 {field.open
                  ? 'bg-base-300 text-primary hover:text-primary'
                  : 'text-muted'}"
                aria-label={`Settings for ${field.name}`}
                aria-expanded={field.open}
                title="Field settings"
                onclick={() => (field.open = !field.open)}
              >
                <Settings2 size={13} />
              </Button>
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
        {#if draggingKey && slot === fields.length}
          <div class="mx-1 h-0.5 rounded-full bg-primary"></div>
        {/if}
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
            <Dropdown
              size="sm"
              options={[
                { value: "locked", label: "Locked" },
                { value: "public", label: "Public" },
                { value: "custom", label: "Custom" },
              ]}
              bind:value={rules[rule.key].mode}
              clearable={false}
              aria-label={`${rule.label} rule`}
            />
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
        {#if draggingKey && slot === fields.length}
          <div class="mx-1 h-0.5 rounded-full bg-primary"></div>
        {/if}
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
    <Button variant="ghost" onclick={onClose}>Close</Button>
    <Button disabled={busy} onclick={() => void save()}>
      {busy ? "Saving…" : collection ? "Save" : "Create collection"}
    </Button>
  </footer>
</div>
