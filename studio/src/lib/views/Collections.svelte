<script lang="ts">
  import { Database, Pencil, Plus, Trash2, X } from "@lucide/svelte";
  import { api, type Collection, type NewCollection, type RuleSet } from "$lib/api";
  import { app, type RuleKey } from "$lib/state.svelte";
  import Button from "$lib/components/Button.svelte";

  const RULES: { key: RuleKey; label: string; hint: string }[] = [
    { key: "listRule", label: "List", hint: "who can list records" },
    { key: "viewRule", label: "View", hint: "who can read one record" },
    { key: "createRule", label: "Create", hint: "who can create records" },
    { key: "updateRule", label: "Update", hint: "who can change records" },
    { key: "deleteRule", label: "Delete", hint: "who can delete records" },
  ];

  const FIELD_TYPES = [
    ["text", "Plain text"],
    ["editor", "Rich editor"],
    ["number", "Number"],
    ["bool", "Bool"],
    ["email", "Email"],
    ["url", "URL"],
    ["date", "Datetime"],
    ["select", "Select"],
    ["json", "JSON"],
  ] as const;

  type RuleMode = "locked" | "public" | "custom";
  type DraftRule = { mode: RuleMode; value: string };
  type DraftRules = Record<RuleKey, DraftRule>;
  type DraftField = {
    id: number;
    name: string;
    type: string;
    required: boolean;
    unique: boolean;
    hidden: boolean;
  };
  type Drawer = {
    mode: "new" | "edit";
    original: string;
    name: string;
    type: string;
    rules: DraftRules;
    fields: DraftField[];
    collection: Collection | null;
  };

  let drawer = $state<Drawer | null>(null);
  let error = $state("");
  let busy = $state(false);
  let nextField = 1;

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

  function openNew() {
    error = "";
    drawer = {
      mode: "new",
      original: "",
      name: "",
      type: "base",
      rules: draftRules({
        listRule: null,
        viewRule: null,
        createRule: null,
        updateRule: null,
        deleteRule: null,
      }),
      fields: [],
      collection: null,
    };
  }

  function openEdit(collection: Collection) {
    error = "";
    drawer = {
      mode: "edit",
      original: collection.name,
      name: collection.name,
      type: collection.type,
      rules: draftRules(collection.rules),
      fields: [],
      collection,
    };
  }

  function addField() {
    if (!drawer) return;
    drawer.fields.push({
      id: nextField++,
      name: "",
      type: "text",
      required: false,
      unique: false,
      hidden: false,
    });
  }

  function removeField(id: number) {
    if (!drawer) return;
    drawer.fields = drawer.fields.filter((field) => field.id !== id);
  }

  async function save() {
    if (!drawer) return;
    const url = app.project?.url;
    if (!url) return;
    error = "";
    if (!drawer.name.trim()) {
      error = "The collection needs a name.";
      return;
    }

    busy = true;
    try {
      if (drawer.mode === "new") {
        const payload: NewCollection = {
          name: drawer.name.trim(),
          type: drawer.type,
          rules: rulesFrom(drawer.rules),
          fields: drawer.fields.map((field) => ({
            name: field.name.trim(),
            type: field.type,
            required: field.required,
            unique: field.unique,
            hidden: field.hidden,
            options: {},
          })),
        };
        const created = await api.createCollection(url, payload);
        await app.loadCollections();
        app.collection = created.name;
        app.toast(`Collection ${created.name} created.`);
      } else {
        const nextName = drawer.name.trim();
        const updated = await api.updateCollection(
          url,
          drawer.original,
          nextName === drawer.original ? null : nextName,
          rulesFrom(drawer.rules),
        );
        await app.loadCollections();
        app.collection = updated.name;
        app.toast(`Collection ${updated.name} saved.`);
      }
      drawer = null;
    } catch (cause) {
      error = String(cause);
    } finally {
      busy = false;
    }
  }

  function ruleSummary(collection: Collection) {
    const values = Object.values(collection.rules) as (string | null)[];
    const open = values.filter((value) => value === "").length;
    return open === 0 ? "All rules locked" : `${open} public ${open === 1 ? "rule" : "rules"}`;
  }
</script>

<section class="flex h-full flex-col">
  <header class="flex items-center gap-3 border-b border-border px-6 py-4">
    <div>
      <h1 class="text-[15px] font-semibold tracking-tight">Collections</h1>
      <p class="mt-0.5 text-[12px] text-muted">
        {app.collections.length} {app.collections.length === 1 ? "collection" : "collections"} on this server
      </p>
    </div>
    <Button class="ml-auto" onclick={openNew}>
      <Plus size={14} /> New collection
    </Button>
  </header>

  <div class="min-h-0 flex-1 overflow-y-auto p-6">
    {#if !app.collectionsLoaded}
      <p class="text-[13px] text-muted">Loading collections…</p>
    {:else if app.collections.length === 0}
      <div class="flex h-[320px] flex-col items-center justify-center gap-3 rounded-xl border border-dashed border-border text-center">
        <Database size={28} class="text-muted-2" />
        <div>
          <p class="text-[13px] font-medium">No collections yet</p>
          <p class="mt-1 text-[12px] text-muted">Create the first table for this project.</p>
        </div>
        <Button variant="outline" size="sm" onclick={openNew}>
          <Plus size={13} /> New collection
        </Button>
      </div>
    {:else}
      <div class="grid grid-cols-[repeat(auto-fill,minmax(280px,1fr))] gap-3">
        {#each app.collections as collection (collection.name)}
          <article
            class="card group flex flex-col p-4 text-left transition-colors hover:border-border-strong {app.collection ===
            collection.name
              ? 'ring-1 ring-accent/40'
              : ''}"
          >
            <div class="flex items-start gap-2">
              <div class="min-w-0 flex-1">
                <h2 class="truncate text-[13px] font-semibold">{collection.name}</h2>
                <p class="mt-0.5 text-[11px] text-muted">{ruleSummary(collection)}</p>
              </div>
              <span class="badge">{collection.type}</span>
              <button
                class="icon-btn opacity-0 group-hover:opacity-100"
                title={`Edit ${collection.name}`}
                aria-label={`Edit ${collection.name}`}
                onclick={() => openEdit(collection)}
              >
                <Pencil size={13} />
              </button>
            </div>

            <dl class="mt-4 grid grid-cols-2 gap-2 text-[11px]">
              <div class="rounded-md bg-panel2 px-2.5 py-2">
                <dt class="text-muted">Fields</dt>
                <dd class="mt-0.5 font-mono text-[12px] text-fg">{collection.fields.length}</dd>
              </div>
              <div class="rounded-md bg-panel2 px-2.5 py-2">
                <dt class="text-muted">Type</dt>
                <dd class="mt-0.5 font-mono text-[12px] text-fg">{collection.type}</dd>
              </div>
            </dl>

            <ul class="mt-3 flex flex-wrap gap-1">
              {#each collection.fields.filter((field) => !field.system).slice(0, 5) as field (field.id)}
                <li class="badge">{field.name}</li>
              {/each}
              {#if collection.fields.filter((field) => !field.system).length === 0}
                <li class="text-[11px] text-muted-2">No custom fields</li>
              {/if}
            </ul>
          </article>
        {/each}
      </div>
    {/if}
  </div>
</section>

{#if drawer}
  <div
    class="fixed inset-0 z-40 bg-[var(--overlay)]"
    role="presentation"
    onclick={() => (drawer = null)}
  ></div>

  <aside class="fixed inset-y-0 right-0 z-50 flex w-[560px] max-w-full flex-col border-l border-border bg-panel shadow-[var(--shadow)]">
    <header class="flex items-start gap-3 border-b border-border px-5 py-4">
      <div class="min-w-0 flex-1">
        <h2 class="text-[14px] font-semibold">
          {drawer.mode === "new" ? "New collection" : `Edit ${drawer.original}`}
        </h2>
        <p class="mt-0.5 text-[11px] text-muted">
          {drawer.mode === "new"
            ? "A name, a type, and who may touch it."
            : "Rename it or change the API rules."}
        </p>
      </div>
      <button class="icon-btn" aria-label="Close" onclick={() => (drawer = null)}>
        <X size={15} />
      </button>
    </header>

    <div class="min-h-0 flex-1 overflow-y-auto px-5 py-5">
      <div class="flex flex-col gap-4">
        <div class="grid grid-cols-[1fr_150px] gap-3">
          <label class="flex flex-col gap-1.5">
            <span class="label">Name</span>
            <input class="input" bind:value={drawer.name} placeholder="posts" autocomplete="off" />
          </label>
          <label class="flex flex-col gap-1.5">
            <span class="label">Type</span>
            <select class="input" bind:value={drawer.type}>
              <option value="base">base</option>
              <option value="auth">auth</option>
            </select>
          </label>
        </div>

        <section>
          <h3 class="label">API rules</h3>
          <p class="mt-1 text-[11px] leading-4 text-muted">
            Locked keeps everyone out. Public lets anyone through. Custom takes a filter expression.
          </p>
          <div class="mt-3 flex flex-col divide-y divide-border rounded-md border border-border">
            {#each RULES as rule (rule.key)}
              <div class="grid grid-cols-[64px_96px_1fr] items-center gap-2 px-3 py-2">
                <span class="text-[12px] font-medium">{rule.label}</span>
                <select class="input h-7 text-[11px]" bind:value={drawer.rules[rule.key].mode}>
                  <option value="locked">Locked</option>
                  <option value="public">Public</option>
                  <option value="custom">Custom</option>
                </select>
                {#if drawer.rules[rule.key].mode === "custom"}
                  <input
                    class="input input-mono h-7 text-[11px]"
                    bind:value={drawer.rules[rule.key].value}
                    placeholder={`id = @request.auth.id`}
                    spellcheck="false"
                  />
                {:else}
                  <span class="truncate text-[11px] text-muted-2">{rule.hint}</span>
                {/if}
              </div>
            {/each}
          </div>
        </section>

        <section>
          <div class="flex items-center justify-between">
            <h3 class="label">Fields</h3>
            {#if drawer.mode === "new"}
              <Button variant="outline" size="sm" onclick={addField}>
                <Plus size={12} /> Add field
              </Button>
            {/if}
          </div>

          {#if drawer.mode === "edit"}
            <ul class="mt-2 divide-y divide-border rounded-md border border-border">
              {#each drawer.collection?.fields ?? [] as field (field.id)}
                <li class="flex items-center gap-2 px-3 py-2 text-[12px]">
                  <span class="min-w-0 flex-1 truncate font-mono">{field.name}</span>
                  <span class="badge">{field.type}</span>
                  {#if field.system}<span class="badge badge-accent">system</span>{/if}
                </li>
              {/each}
            </ul>
            <p class="mt-2 text-[11px] leading-4 text-muted-2">
              Field editing is not exposed over gRPC yet. Rename the collection or change its rules here.
            </p>
          {:else if drawer.fields.length === 0}
            <p class="mt-2 rounded-md border border-dashed border-border px-3 py-4 text-center text-[11px] text-muted">
              No fields yet. The id, created, and updated fields are added automatically.
            </p>
          {:else}
            <ul class="mt-2 flex flex-col gap-2">
              {#each drawer.fields as field (field.id)}
                <li class="flex items-center gap-2 rounded-md border border-border bg-panel2 p-2">
                  <input
                    class="input h-7 flex-1 bg-panel text-[12px]"
                    bind:value={field.name}
                    placeholder="field_name"
                    spellcheck="false"
                  />
                  <select class="input h-7 w-[118px] bg-panel text-[11px]" bind:value={field.type}>
                    {#each FIELD_TYPES as [value, label] (value)}
                      <option {value}>{label}</option>
                    {/each}
                  </select>
                  <label class="flex items-center gap-1 text-[11px] text-muted" title="Required">
                    <input type="checkbox" bind:checked={field.required} /> req
                  </label>
                  <label class="flex items-center gap-1 text-[11px] text-muted" title="Unique">
                    <input type="checkbox" bind:checked={field.unique} /> uniq
                  </label>
                  <label class="flex items-center gap-1 text-[11px] text-muted" title="Hidden">
                    <input type="checkbox" bind:checked={field.hidden} /> hide
                  </label>
                  <button class="icon-btn" aria-label="Remove field" onclick={() => removeField(field.id)}>
                    <Trash2 size={13} />
                  </button>
                </li>
              {/each}
            </ul>
          {/if}
        </section>

        {#if error}
          <p class="rounded-md bg-danger-soft px-3 py-2 text-[12px] leading-4 text-danger">{error}</p>
        {/if}
      </div>
    </div>

    <footer class="flex items-center justify-end gap-2 border-t border-border px-5 py-3">
      <Button variant="ghost" onclick={() => (drawer = null)}>Cancel</Button>
      <Button disabled={busy} onclick={() => void save()}>
        {busy ? "Saving…" : drawer.mode === "new" ? "Create collection" : "Save changes"}
      </Button>
    </footer>
  </aside>
{/if}
