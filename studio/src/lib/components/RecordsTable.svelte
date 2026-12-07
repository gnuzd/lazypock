<script lang="ts">
  import { ArrowLeft, ChevronLeft, ChevronRight, Plus, Trash2 } from "@lucide/svelte";
  import { api, type Collection, type Field, type RecordRow } from "$lib/api";
  import { app } from "$lib/state.svelte";
  import { toast } from "$lib/utils/toast.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import RecordEditor from "$lib/components/RecordEditor.svelte";
  import { drawer } from "$lib/utils/drawer.svelte";

  let { collection }: { collection: Collection } = $props();

  const PER_PAGE = 30;

  let rows = $state<Record<string, unknown>[]>([]);
  let total = $state(0);
  let page = $state(1);
  /** `name` sorts ascending, `-name` descending, null keeps the natural order. */
  let sort = $state<string | null>(null);
  let loading = $state(false);
  let error = $state("");
  /** Ids ticked on this page; cleared whenever the rows are reloaded. */
  let picked = $state<string[]>([]);
  let deleting = $state(false);
  /** The delete in the floating bar needs a second click, like the drawer's. */
  let confirming = $state(false);
  const allPicked = $derived(rows.length > 0 && picked.length === rows.length);

  /** Field order: `id` pins to the front, `created`/`updated` to the back. */
  const rank = (field: Field) =>
    field.name === "id" ? 0 : field.name === "created" || field.name === "updated" ? 2 : 1;
  const columns = $derived(
    collection.fields
      .filter((field) => !field.hidden)
      .sort((a, b) => rank(a) - rank(b) || a.position - b.position),
  );
  const pages = $derived(Math.max(1, Math.ceil(total / PER_PAGE)));

  $effect(() => {
    void load(collection.name, sort, page);
  });

  async function load(name: string, order: string | null, at: number) {
    const project = app.project;
    if (!project) return;
    loading = true;
    error = "";
    try {
      const reply = await api.listRecords(project.url, name, {
        sort: order ?? undefined,
        page: at,
        perPage: PER_PAGE,
      });
      rows = reply.items;
      total = reply.totalItems;
      picked = [];
    } catch (cause) {
      error = String(cause);
    } finally {
      loading = false;
    }
  }

  /** Create/edit happens in the right-hand drawer; saving always lands on page 1. */
  function edit(record: RecordRow | null) {
    drawer.open(RecordEditor, {
      size: "lg",
      flush: true,
      title: record ? `Edit ${collection.name}` : `New ${collection.name} record`,
      props: { collection, record, onSaved: reload },
    });
  }

  function reload() {
    if (page === 1) void load(collection.name, sort, 1);
    else page = 1; // the effect reloads for the new page
  }

  function toggle(field: string) {
    sort = sort === field ? `-${field}` : field;
    page = 1;
  }

  function togglePick(id: string) {
    confirming = false;
    picked = picked.includes(id) ? picked.filter((entry) => entry !== id) : [...picked, id];
  }

  function pickAll() {
    confirming = false;
    picked = allPicked ? [] : rows.map((row) => String(row.id));
  }

  async function removePicked() {
    const project = app.project;
    if (!project || deleting) return;
    deleting = true;
    error = "";
    try {
      // shortcut: one delete call per row; a bulk gRPC method can replace this
      // once pages are bigger than they are today.
      for (const id of picked) await api.deleteRecord(project.url, collection.name, id);
      toast.success(`${picked.length} ${picked.length === 1 ? "record" : "records"} deleted.`);
      picked = [];
      reload();
    } catch (cause) {
      error = String(cause);
    } finally {
      deleting = false;
    }
  }

  function show(value: unknown) {
    if (value === null || value === undefined || value === "") return "—";
    return typeof value === "object" ? JSON.stringify(value) : String(value);
  }
</script>

<section class="flex h-full flex-col">
  <header class="flex items-center gap-3 border-b px-6 py-4">
    <Button
      variant="ghost"
      size="sm"
      class="-ml-1 text-muted"
      onclick={() => (app.collection = null)}
    >
      <ArrowLeft size={14} /> Collections
    </Button>
    <span class="h-5 w-px bg-base-300"></span>
    <div>
      <h1 class="text-[15px] font-semibold tracking-tight">
        {collection.name}
      </h1>
      <p class="mt-0.5 text-[12px] text-muted">
        {total}
        {total === 1 ? "record" : "records"}
      </p>
    </div>
    <div class="ml-auto flex items-center gap-1">
      <Button size="sm" onclick={() => edit(null)}>
        <Plus size={14} /> New record
      </Button>
      <span class="mx-1 h-5 w-px bg-base-300"></span>
      <Button
        variant="ghost"
        size="sm"
        disabled={page <= 1}
        aria-label="Previous page"
        onclick={() => (page -= 1)}
      >
        <ChevronLeft size={14} />
      </Button>
      <span class="px-1 text-[11px] text-muted">{page} / {pages}</span>
      <Button
        variant="ghost"
        size="sm"
        disabled={page >= pages}
        aria-label="Next page"
        onclick={() => (page += 1)}
      >
        <ChevronRight size={14} />
      </Button>
    </div>
  </header>

  <div class="min-h-0 flex-1 overflow-auto">
    {#if error}
      <p class="px-6 py-8 text-[12px] text-error">{error}</p>
    {:else if loading && rows.length === 0}
      <p class="px-6 py-8 text-[12px] text-muted">Loading records…</p>
    {:else if rows.length === 0}
      <p class="px-6 py-8 text-[12px] text-muted">No records yet.</p>
    {:else}
      <table class="w-full border-collapse text-[12px]">
        <thead>
          <tr class="border-b text-left">
            <th class="w-8 px-3 py-2">
              <input
                type="checkbox"
                class="size-4 accent-primary"
                checked={allPicked}
                aria-label="Select all rows"
                onchange={pickAll}
              />
            </th>
            {#each columns as field (field.id)}
              <th class="px-3 py-2 font-semibold text-muted">
                <button
                  class="inline-flex items-center gap-1 hover:text-base-content"
                  onclick={() => toggle(field.name)}
                >
                  {field.name}
                  {#if sort === field.name}
                    <span class="text-[10px]">▲</span>
                  {:else if sort === `-${field.name}`}
                    <span class="text-[10px]">▼</span>
                  {/if}
                </button>
              </th>
            {/each}
          </tr>
        </thead>
        <tbody>
          {#each rows as row, index (String(row.id ?? index))}
            <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_to_interactive_role -->
            <tr
              class="cursor-pointer border-b hover:bg-base-300/60"
              role="button"
              tabindex="0"
              aria-label={`Edit ${String(row.id ?? index)}`}
              onclick={() => edit(row)}
              onkeydown={(event) => {
                if (event.key === "Enter" || event.key === " ") {
                  event.preventDefault();
                  edit(row);
                }
              }}
            >
              <td class="w-8 px-3 py-2">
                <input
                  type="checkbox"
                  class="size-4 accent-primary"
                  checked={picked.includes(String(row.id))}
                  aria-label={`Select ${String(row.id ?? index)}`}
                  onclick={(event) => event.stopPropagation()}
                  onchange={() => togglePick(String(row.id))}
                />
              </td>
              {#each columns as field (field.id)}
                <td
                  class="max-w-[320px] truncate px-3 py-2 font-mono text-[11px]"
                  title={show(row[field.name])}
                >
                  {show(row[field.name])}
                </td>
              {/each}
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}
  </div>

  {#if picked.length > 0}
    <div
      class="fixed bottom-6 left-1/2 z-40 flex -translate-x-1/2 items-center gap-2 rounded-box border bg-base-100 px-3 py-2 shadow-xl"
      role="toolbar"
      aria-label="Selected records"
    >
      <span class="px-1 text-[12px] text-muted">{picked.length} selected</span>
      <span class="h-5 w-px bg-base-300"></span>
      <Button variant="ghost" size="sm" onclick={() => (picked = [])}>Clear</Button>
      <Button
        variant={confirming ? "danger" : "outline"}
        size="sm"
        disabled={deleting}
        onclick={() => (confirming ? void removePicked() : (confirming = true))}
      >
        <Trash2 size={14} />
        {deleting ? "Deleting…" : confirming ? `Delete ${picked.length} for good` : "Delete"}
      </Button>
    </div>
  {/if}
</section>
