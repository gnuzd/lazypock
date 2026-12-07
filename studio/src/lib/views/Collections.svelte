<script lang="ts">
  import { Database, Pencil, Plus } from "@lucide/svelte";
  import type { Collection } from "$lib/api";
  import { app } from "$lib/state.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import CollectionEditor from "$lib/components/CollectionEditor.svelte";
  import RecordsTable from "$lib/components/RecordsTable.svelte";
  import { drawer } from "$lib/utils/drawer.svelte";

  function edit(name: string | null) {
    const collection = name ? (app.collections.find((entry) => entry.name === name) ?? null) : null;
    drawer.open(CollectionEditor, {
      size: "lg",
      title: collection ? `Edit ${collection.name}` : "New collection",
      flush: true,
      props: { collection },
    });
  }

  function ruleSummary(collection: Collection) {
    const values = Object.values(collection.rules) as (string | null)[];
    const open = values.filter((value) => value === "").length;
    return open === 0 ? "All rules locked" : `${open} public ${open === 1 ? "rule" : "rules"}`;
  }
</script>

{#if app.currentCollection}
  {#key app.currentCollection.name}
    <RecordsTable collection={app.currentCollection} />
  {/key}
{:else}
  <section class="flex h-full flex-col">
    <header class="flex items-center gap-3 border-b px-6 py-4">
      <div>
        <h1 class="text-[15px] font-semibold tracking-tight">Collections</h1>
        <p class="mt-0.5 text-[12px] text-muted">
          {app.collections.length}
          {app.collections.length === 1 ? "collection" : "collections"} on this server
        </p>
      </div>
      <Button class="ml-auto" onclick={() => edit(null)}>
        <Plus size={14} /> New collection
      </Button>
    </header>

    <div class="min-h-0 flex-1 overflow-y-auto p-6">
      {#if !app.collectionsLoaded}
        <p class="text-[13px] text-muted">Loading collections…</p>
      {:else if app.collections.length === 0}
        <div
          class="flex h-[320px] flex-col items-center justify-center gap-3 rounded-xl border border-dashed text-center"
        >
          <Database size={28} class="text-muted-2" />
          <div>
            <p class="text-[13px] font-medium">No collections yet</p>
            <p class="mt-1 text-[12px] text-muted">Create the first table for this project.</p>
          </div>
          <Button variant="outline" size="sm" onclick={() => edit(null)}>
            <Plus size={13} /> New collection
          </Button>
        </div>
      {:else}
        <div class="grid grid-cols-[repeat(auto-fill,minmax(280px,1fr))] gap-3">
          {#each app.collections as collection (collection.name)}
            <div
              role="button"
              tabindex="0"
              aria-label={`Open ${collection.name}`}
              class="group flex cursor-pointer flex-col rounded-box border bg-base-100 p-4 text-left transition-colors hover:border-base-content/25"
              onclick={() => (app.collection = collection.name)}
              onkeydown={(event) => {
                if (event.key === "Enter" || event.key === " ") {
                  event.preventDefault();
                  app.collection = collection.name;
                }
              }}
            >
              <div class="flex items-start gap-2">
                <div class="min-w-0 flex-1">
                  <h2 class="truncate text-[13px] font-semibold">
                    {collection.name}
                  </h2>
                  <p class="mt-0.5 text-[11px] text-muted">
                    {ruleSummary(collection)}
                  </p>
                </div>
                <span
                  class="inline-flex h-5 items-center rounded-field bg-base-300 px-1.5 text-[11px] font-semibold text-muted"
                >
                  {collection.type}
                </span>
                <Button
                  variant="ghost"
                  size="sm"
                  class="size-[26px] px-0 text-muted opacity-0 group-hover:opacity-100"
                  title={`Edit ${collection.name}`}
                  aria-label={`Edit ${collection.name}`}
                  onclick={(event) => {
                    event.stopPropagation();
                    edit(collection.name);
                  }}
                >
                  <Pencil size={13} />
                </Button>
              </div>

              <dl class="mt-4 grid grid-cols-2 gap-2 text-[11px]">
                <div class="rounded-field bg-base-300 px-2.5 py-2">
                  <dt class="text-muted">Fields</dt>
                  <dd class="mt-0.5 font-mono text-[12px] text-base-content">
                    {collection.fields.length}
                  </dd>
                </div>
                <div class="rounded-field bg-base-300 px-2.5 py-2">
                  <dt class="text-muted">Type</dt>
                  <dd class="mt-0.5 font-mono text-[12px] text-base-content">
                    {collection.type}
                  </dd>
                </div>
              </dl>

              <ul class="mt-3 flex flex-wrap gap-1">
                {#each collection.fields
                  .filter((field) => !field.system)
                  .slice(0, 5) as field (field.id)}
                  <li
                    class="inline-flex h-5 items-center rounded-field bg-base-300 px-1.5 text-[11px] font-semibold text-muted"
                  >
                    {field.name}
                  </li>
                {/each}
                {#if collection.fields.filter((field) => !field.system).length === 0}
                  <li class="text-[11px] text-muted-2">No custom fields</li>
                {/if}
              </ul>
            </div>
          {/each}
        </div>
      {/if}
    </div>
  </section>
{/if}
