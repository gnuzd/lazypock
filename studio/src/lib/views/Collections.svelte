<script lang="ts">
  import { MousePointerClick } from "@lucide/svelte";
  import { app } from "$lib/state.svelte";
  import RecordsTable from "$lib/components/RecordsTable.svelte";
</script>

{#if app.currentCollection}
  {#key app.currentCollection.name}
    <RecordsTable collection={app.currentCollection} />
  {/key}
{:else}
  <!-- The collection list lives in the aside; this pane is the records of one. -->
  <div
    class="flex h-full flex-col items-center justify-center gap-3 px-6 text-center"
  >
    <MousePointerClick size={26} class="text-muted-2" />
    <div>
      <p class="text-[13px] font-medium">No collection selected</p>
      <p class="mt-1 text-[12px] text-muted">
        {app.collections.length === 0
          ? "This project has no collection yet — create one with + on the left."
          : "Pick a collection on the left to see its records."}
      </p>
    </div>
  </div>
{/if}
