<script lang="ts">
  import {
    Braces,
    Calendar,
    File as FileIcon,
    FileCode,
    GitBranch,
    GripVertical,
    Hash,
    Link,
    List,
    Mail,
    MapPin,
    Settings2,
    ToggleLeft,
    Type,
  } from "@lucide/svelte";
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
  import RuleField from "$lib/components/RuleField.svelte";
  import NewFieldButton from "$lib/components/NewFieldButton.svelte";
  import Badge from "./ui/Badge.svelte";
  import Switch from "./ui/Switch.svelte";

  let {
    collection,
    onClose,
  }: {
    /** The collection being edited, or null when creating one. */
    collection: Collection | null;
    onClose: () => void;
  } = $props();

  const RULES: { key: RuleKey; label: string }[] = [
    { key: "listRule", label: "List/Search rule" },
    { key: "viewRule", label: "View rule" },
    { key: "createRule", label: "Create rule" },
    { key: "updateRule", label: "Update rule" },
    { key: "deleteRule", label: "Delete rule" },
  ];

  // An auth collection's own columns: the server makes them, the editor shows them
  // read-only so the shape of the table is not a surprise.
  const AUTH_FIELDS = [
    { name: "email", type: "email", note: "required, unique" },
    { name: "password", type: "text", note: "write-only" },
    { name: "verified", type: "bool", note: "hidden, server-written" },
    { name: "emailVisibility", type: "bool", note: "public?" },
  ] as const;

  // Every type the server can store; the palette only offers the creatable ones.
  const TYPES = [    { type: "text", label: "Text", icon: Type },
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
  // null = superusers only, "" = public, anything else = the filter.
  let rules = $state<RuleSet>(
    initial?.rules ?? {
      listRule: null,
      viewRule: null,
      createRule: null,
      updateRule: null,
      deleteRule: null,
    },
  );
  // Auth collections: two switches, stored in `options`, absent means on.
  let authOptions = $state({
    allowSignup: initial?.options?.allowSignup !== false,
    allowPasswordReset: initial?.options?.allowPasswordReset !== false,
  });
  // Absent means on, like the auth switches.
  let realtime = $state(initial?.options?.realtime !== false);
  let showRulesInfo = $state(false);
  let tab = $state<"fields" | "rules">("fields");
  let error = $state("");
  let busy = $state(false);
  let confirming = $state(false);

  /** A field that already exists: its column type is what it is. */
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
    const bounds = [...listEl.querySelectorAll<HTMLElement>("[data-row]")].map(
      (row) => {
        const rect = row.getBoundingClientRect();
        return { top: rect.top, middle: rect.top + rect.height / 2 };
      },
    );

    const move = (event: PointerEvent) => {
      const next = bounds.filter(
        (bound) => event.clientY >= bound.middle,
      ).length;
      slot = Math.min(bounds.length, Math.max(0, next));
    };
    const end = () => {
      handle.removeEventListener("pointermove", move);
      handle.removeEventListener("pointerup", end);
      handle.removeEventListener("pointercancel", end);
      if (handle.hasPointerCapture(event.pointerId))
        handle.releasePointerCapture(event.pointerId);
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
    for (let n = 2; taken.has(field.toLowerCase()); n++)
      field = `${fieldType}${n}`;
    fields.push(
      draftField(
        {
          id: "",
          name: field,
          type: fieldType,
          required: false,
          unique: false,
          hidden: false,
          options: {},
        },
        `f${nextKey++}`,
      ),
    );
  }

  async function remove() {
    const url = app.project?.url;
    if (!collection || !url || busy) return;
    busy = true;
    error = "";
    try {
      await api.deleteCollection(url, collection.name);
      app.collection = null;
      await app.loadCollections();
      toast.success(`${collection.name} deleted.`);
      onClose();
    } catch (cause) {
      error = String(cause);
      confirming = false;
    } finally {
      busy = false;
    }
  }

  async function save() {
    const url = app.project?.url;
    if (!url || busy) return;
    // What the editor does not touch is sent back as it was read.
    const options = {
      ...(initial?.options ?? {}),
      realtime,
      ...(type === "auth" ? authOptions : {}),
    };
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
            rules,
            payload,
            options,
          )
        : await api.createCollection(url, {
            name: next,
            type,
            fields: payload,
            rules: rules,
            options,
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

<div
  class="flex h-full flex-col"
  aria-label={collection ? `Edit ${collection.name}` : "New collection"}
>
  <header class="space-y-3 border-b px-5 py-4">
    <div class="flex items-start gap-3">
      <div class="flex min-w-0 flex-1 items-end gap-2">
        <label class="flex min-w-0 flex-1 flex-col gap-1">
          <span
            class="text-[11px] font-bold uppercase tracking-[0.04em] text-muted"
            >Name</span
          >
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
          <span
            class="text-[11px] font-bold uppercase tracking-[0.04em] text-muted"
            >Type</span
          >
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
    </div>

    {#if type === "auth"}
      <p
        transition:slide={{ duration: 100 }}
        class="text-muted text-xs leading-5"
      >
        Auth collections get <Badge>email</Badge>, <Badge
          class="badge-soft badge-sm"
        >
          password
        </Badge>, <Badge>verified</Badge> and <Badge>emailVisibility</Badge> from the
        server; they are shown under Fields and cannot be edited.
      </p>
    {/if}
  </header>

  <nav class="flex shrink-0 gap-1 border-b px-3" aria-label="Sections">
    {#each [["fields", "Fields"], ["rules", "API rules"]] as [value, label] (value)}
      <Button
        variant="ghost"
        size="sm"
        class="-mb-px h-auto rounded-none border-b-2 px-3 py-2 hover:bg-transparent {tab ===
        value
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
      {#if type === "auth"}
        <div class="mb-3 flex flex-col gap-1.5">
          {#each AUTH_FIELDS as field (field.name)}
            {@const Icon = typeIcon(field.type)}
            <div
              class="flex items-center gap-2 rounded-md border border-dashed px-2 py-1.5 text-muted"
              title="The server adds this field"
            >
              <span class="w-[22px]"></span>
              <Icon size={14} class="shrink-0" />
              <span class="flex-1 font-mono text-xs">{field.name}</span>
              <span class="text-[11px] text-muted">{field.note}</span>
            </div>
          {/each}
          <div
            class="flex flex-col gap-1.5 rounded-md border bg-base-300/40 p-2 text-[11px]"
          >
            <Switch bind:checked={authOptions.allowSignup}>
              Allow sign-up
              <span class="text-muted"
                >— off: a create that sets a password is refused</span
              >
            </Switch>
            <Switch bind:checked={authOptions.allowPasswordReset}>
              Allow password reset
              <span class="text-muted">— off: both reset endpoints are 403</span>
            </Switch>
          </div>
        </div>
      {/if}
      <div class="mb-3 rounded-md border bg-base-300/40 p-2 text-[11px]">
        <Switch bind:checked={realtime}>
          Realtime
          <span class="text-muted"
            >— off: writes here publish no change events</span
          >
        </Switch>
      </div>
      <div class="flex flex-col gap-1.5" bind:this={listEl}>
        {#each fields as field, index (field.key)}
          {@const Icon = typeIcon(field.type)}
          {@const fixedShape = stored(field)}
          {#if draggingKey && slot === index}
            <div class="mx-1 h-0.5 rounded-full bg-primary"></div>
          {/if}
          <div
            data-row
            class="rounded-md border bg-base-300 transition-opacity {draggingKey ===
            field.key
              ? 'border-primary opacity-40'
              : ''}"
            role="listitem"
          >
            <div class="flex items-center gap-2 px-2 py-1.5">
              <Button
                variant="ghost"
                size="sm"
                class="size-[22px] cursor-grab px-0 text-muted hover:bg-transparent hover:text-base-content active:cursor-grabbing"
                aria-label={`Reorder ${field.name}`}
                title="Drag to reorder"
                onpointerdown={(event) => startDrag(event, field)}
              >
                <GripVertical size={13} />
              </Button>
              <Icon size={14} class="shrink-0 text-muted" />
              <Input
                mono
                class="h-7 w-auto flex-1 border-transparent bg-transparent px-1.5 hover:border-base-content/25"
                bind:value={field.name}
                oninput={(event) =>
                  (field.name = fieldName(event.currentTarget.value))}
                placeholder="field_name"
                spellcheck="false"
              />
              {#if field.type === "select" || field.type === "relation" || field.type === "file"}
                <div
                  class="w-[86px] shrink-0"
                  title={fixedShape
                    ? "Single or multi is fixed once the column exists"
                    : ""}
                >
                  <Dropdown
                    size="sm"
                    options={[
                      { value: "single", label: "single" },
                      { value: "multi", label: "multi" },
                    ]}
                    bind:value={field.multiselect}
                    clearable={false}
                    disabled={fixedShape}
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
              <div class="border-t p-2" transition:slide={{ duration: 150 }}>
                <FieldSettings
                  {field}
                  onremove={() =>
                    (fields = fields.filter(
                      (entry) => entry.key !== field.key,
                    ))}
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
        <p
          class="rounded-md border border-dashed px-3 py-5 text-center text-[11px] text-muted"
        >
          No fields yet.
        </p>
      {/if}

      <div class="mt-3">
        <NewFieldButton onadd={addField} />
      </div>

      <p class="mt-3 text-[11px] leading-4 text-muted">
        id, created and updated are added automatically. Drag a row by its
        handle to change the order; the order is saved with the collection.
      </p>
    {:else}
      <div class="flex flex-col gap-2">
        <div class="flex items-start gap-2 text-[11px] leading-4 text-muted">
          <span>
            A rule is a filter: <code class="font-mono">field = 'value'</code>,
            combined with
            <code class="font-mono">&amp;&amp;</code> /
            <code class="font-mono">||</code> and grouped with parentheses.
          </span>
          <Button
            variant="ghost"
            size="sm"
            class="ml-auto h-auto px-1 text-[11px] hover:bg-transparent"
            onclick={() => (showRulesInfo = !showRulesInfo)}
          >
            {showRulesInfo ? "Hide available fields" : "Show available fields"}
          </Button>
        </div>

        {#if showRulesInfo}
          <div
            class="flex flex-col gap-2 rounded-field border border-warning/30 bg-warning/10 p-3 text-[11px] leading-4"
          >
            <div>
              <p>Record fields:</p>
              <div class="mt-1 flex flex-wrap gap-1">
                {#each fields.filter( (field) => field.name.trim(), ) as field (field.key)}
                  <code class="rounded-field bg-base-300 px-1 font-mono"
                    >{field.name}</code
                  >
                {/each}
              </div>
            </div>
            <p>
              Request fields: <code class="font-mono">@request.headers.*</code>,
              <code class="font-mono">@request.query.*</code>,
              <code class="font-mono">@request.body.*</code>,
              <code class="font-mono">@request.auth.*</code>
            </p>
            <p>
              Other collections: <code class="font-mono"
                >@collection.NAME.*</code
              >
            </p>
            <p>
              Example: <code class="font-mono">@request.auth.id != ""</code>
            </p>
          </div>
        {/if}

        {#each RULES as rule (rule.key)}
          <RuleField
            label={rule.label}
            name={rule.key}
            bind:value={rules[rule.key]}
          />
        {/each}
      </div>
    {/if}
  </div>

  {#if error}
    <p
      class="shrink-0 border-t bg-error/10 px-5 py-2 text-[11px] leading-4 text-error"
    >
      {error}
    </p>
  {/if}

  <footer class="flex shrink-0 items-center gap-2 border-t px-5 py-3">
    {#if collection}
      <Button
        variant={confirming ? "danger" : "ghost"}
        disabled={busy}
        onclick={() => (confirming ? void remove() : (confirming = true))}
      >
        {confirming ? "Delete for good" : "Delete"}
      </Button>
    {/if}
    <span class="flex-1"></span>
    <Button variant="ghost" onclick={onClose}>Close</Button>
    <Button disabled={busy} onclick={() => void save()}>
      {busy ? "Saving…" : collection ? "Save" : "Create collection"}
    </Button>
  </footer>
</div>
