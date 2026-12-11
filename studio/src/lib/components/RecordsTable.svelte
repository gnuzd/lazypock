<script lang="ts">
  import {
    ChevronLeft,
    ChevronRight,
    EyeOff,
    Plus,
    Search,
    Settings2,
    Trash2,
  } from "@lucide/svelte";
  import { api, type Collection, type Field, type RecordRow } from "$lib/api";
  import { app } from "$lib/state.svelte";
  import { toast } from "$lib/utils/toast.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import Input from "$lib/components/ui/Input.svelte";
  import RecordEditor from "$lib/components/RecordEditor.svelte";
  import { drawer } from "$lib/utils/drawer.svelte";
  import { editCollection } from "$lib/utils/collection-editor";
  import { debounce } from "$lib/utils/debounce";
  import { slide } from "svelte/transition";
  import { quintInOut } from "svelte/easing";
  import Badge from "./ui/Badge.svelte";

  let { collection }: { collection: Collection } = $props();

  const PER_PAGE = 30;

  let rows = $state<Record<string, unknown>[]>([]);
  let total = $state(0);
  let page = $state(1);
  /** What the box shows. */
  let filter = $state("");
  /** What the server searches, `filter` a pause behind it. */
  let typed = $state("");
  /** View-only: drop columns with no value on this page. */
  let hideEmpty = $state(false);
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
    field.name === "id"
      ? 0
      : field.name === "created" || field.name === "updated"
        ? 2
        : 1;
  const columns = $derived(
    collection.fields
      .filter((field) => !field.hidden)
      .sort((a, b) => rank(a) - rank(b) || a.position - b.position),
  );
  const pages = $derived(Math.max(1, Math.ceil(total / PER_PAGE)));

  /** The columns `~` can match: text-ish ones only, per the filter grammar. */
  const searchable = $derived(
    collection.fields
      .filter((field) =>
        ["text", "editor", "email", "url"].includes(field.type),
      )
      .map((field) => field.name),
  );
  /** An operator or bracket means the input is already an expression. */
  const asExpression = (text: string) => /[=<>~!@&|()]/.test(text);
  const search = $derived.by(() => {
    const text = typed.trim();
    if (text === "") return "";
    if (asExpression(text)) return text;
    if (searchable.length === 0) return "";
    return searchable
      .map((name) => `${name} ~ '${text.replace(/[\\']/g, "\\$&")}'`)
      .join(" || ");
  });
  /** A column with nothing in it anywhere on this page can step aside. */
  const shown = $derived(
    hideEmpty
      ? columns.filter(
          (field) =>
            field.name === "id" ||
            rows.some((row) => show(row[field.name]) !== "—"),
        )
      : columns,
  );
  const hiddenColumns = $derived(columns.length - shown.length);

  $effect(() => {
    void load(collection.name, sort, page, search);
  });

  /** A letter is not a query: wait for a pause, then search from page 1. */
  const settle = debounce((text: string) => {
    typed = text;
    page = 1;
  }, 250);

  /** A newer request wins: fast typing must not paint stale rows. */
  let seq = 0;

  async function load(
    name: string,
    order: string | null,
    at: number,
    query: string,
  ) {
    const project = app.project;
    if (!project) return;
    const mine = ++seq;
    loading = true;
    error = "";
    try {
      const reply = await api.listRecords(project.url, name, {
        filter: query || undefined,
        sort: order ?? undefined,
        page: at,
        perPage: PER_PAGE,
      });
      if (mine !== seq) return;
      rows = reply.items;
      total = reply.totalItems;
      picked = [];
    } catch (cause) {
      if (mine === seq) error = String(cause);
    } finally {
      if (mine === seq) loading = false;
    }
  }

  /** Create/edit happens in the right-hand drawer; saving always lands on page 1. */
  function edit(record: RecordRow | null) {
    drawer.open(RecordEditor, {
      size: "md",
      flush: true,
      title: record
        ? `Edit ${collection.name}`
        : `New ${collection.name} record`,
      props: { collection, record, onSaved: reload },
    });
  }

  function reload() {
    if (page === 1) void load(collection.name, sort, 1, search);
    else page = 1; // the effect reloads for the new page
  }

  function toggle(field: string) {
    sort = sort === field ? `-${field}` : field;
    page = 1;
  }

  function togglePick(id: string) {
    confirming = false;
    picked = picked.includes(id)
      ? picked.filter((entry) => entry !== id)
      : [...picked, id];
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
      for (const id of picked)
        await api.deleteRecord(project.url, collection.name, id);
      toast.success(
        `${picked.length} ${picked.length === 1 ? "record" : "records"} deleted.`,
      );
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
    <div class="flex gap-2 items-center">
      <h1 class="text-[15px] font-semibold tracking-tight">
        {collection.name}
      </h1>
      <Badge>{collection.type}</Badge>
      <p class="mt-0.5 text-[12px] text-muted">
        {total}
        {total === 1 ? "record" : "records"}
      </p>
    </div>
    <div class="ml-auto flex items-center gap-1">
      <Button
        variant="ghost"
        size="sm"
        title="Fields and rules"
        onclick={() => editCollection(collection)}
      >
        <Settings2 size={14} /> Fields
      </Button>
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

  <!-- One line for both jobs: a plain word searches the text columns, anything
       with an operator goes to the server as a filter expression. -->
  <div class="flex items-center gap-2 border-b px-4 py-2">
    <Search size={14} class="shrink-0 text-muted-2" />
    <Input
      mono
      class="h-7 border-transparent bg-transparent px-1 hover:border-transparent focus:border-transparent"
      placeholder={'Search or filter, e.g. bool = false && text_abc ~ "123"'}
      aria-label="Search or filter records"
      bind:value={filter}
      oninput={() => settle(filter)}
    />
    <Button
      variant="ghost"
      size="sm"
      class="shrink-0 aria-[pressed=true]:bg-primary/15 aria-[pressed=true]:text-primary"
      aria-pressed={hideEmpty}
      title="Hide columns with nothing in them on this page"
      onclick={() => (hideEmpty = !hideEmpty)}
    >
      <EyeOff size={14} />
      Hide empty{hiddenColumns > 0 ? ` (${hiddenColumns})` : ""}
    </Button>
  </div>

  <div class="min-h-0 flex-1 overflow-auto">
    {#if error}
      <p class="px-6 py-8 text-[12px] text-error">{error}</p>
    {:else if loading && rows.length === 0}
      <p class="px-6 py-8 text-[12px] text-muted">Loading records…</p>
    {:else if rows.length === 0}
      <p class="px-6 py-8 text-[12px] text-muted">
        {filter.trim()
          ? `Nothing matches “${filter.trim()}”.`
          : "No records yet."}
      </p>
    {:else}
      <table class="w-full border-collapse text-[12px]">
        <thead>
          <tr class="border-b text-left bg-base-300">
            <th class="w-8 px-3 py-2">
              <input
                type="checkbox"
                class="size-4 accent-primary"
                checked={allPicked}
                aria-label="Select all rows"
                onchange={pickAll}
              />
            </th>
            {#each shown as field (field.id)}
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
              {#each shown as field (field.id)}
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
      transition:slide={{ easing: quintInOut, duration: 180 }}
      class="fixed bottom-6 left-1/2 z-40 flex -translate-x-1/2 items-center gap-2 rounded-box border bg-base-100 px-3 py-2 shadow-xl"
      role="toolbar"
      aria-label="Selected records"
    >
      <span class="px-1 text-[12px] text-muted">{picked.length} selected</span>
      <span class="h-5 w-px bg-base-300"></span>
      <Button variant="ghost" size="sm" onclick={() => (picked = [])}
        >Clear</Button
      >
      <Button
        variant={confirming ? "danger" : "outline"}
        size="sm"
        disabled={deleting}
        onclick={() => (confirming ? void removePicked() : (confirming = true))}
      >
        <Trash2 size={14} />
        {deleting
          ? "Deleting…"
          : confirming
            ? `Delete ${picked.length} for good`
            : "Delete"}
      </Button>
    </div>
  {/if}
</section>
