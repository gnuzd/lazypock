<script lang="ts">
  import { Database, LayoutGrid, LogOut, ScrollText, Settings as SettingsIcon } from "@lucide/svelte";
  import { app } from "$lib/state.svelte";
  import Collections from "$lib/views/Collections.svelte";
  import Logs from "$lib/views/Logs.svelte";
  import Settings from "$lib/views/Settings.svelte";

  const PANES = [
    ["project", "Project"],
    ["server", "Server"],
    ["device", "Device"],
  ] as const;
</script>

<div class="flex h-screen overflow-hidden bg-bg">
  <nav class="flex w-14 shrink-0 flex-col items-center border-r border-border bg-rail py-3" aria-label="Sections">
    <button
      class="rail-btn"
      aria-current={app.section === "collections"}
      title="Collections"
      aria-label="Collections"
      onclick={() => app.show("collections")}
    >
      <LayoutGrid size={18} />
    </button>
    <button
      class="rail-btn mt-1"
      aria-current={app.section === "logs"}
      title="Logs"
      aria-label="Logs"
      onclick={() => app.show("logs")}
    >
      <ScrollText size={18} />
    </button>
    <button
      class="rail-btn mt-1"
      aria-current={app.section === "settings"}
      title="Settings"
      aria-label="Settings"
      onclick={() => app.show("settings")}
    >
      <SettingsIcon size={18} />
    </button>

    <button
      class="rail-btn mt-auto"
      title="Disconnect"
      aria-label="Disconnect"
      onclick={() => void app.disconnect()}
    >
      <LogOut size={18} />
    </button>
  </nav>

  {#if app.section !== "logs"}
    <aside class="flex w-[232px] shrink-0 flex-col border-r border-border bg-sidebar p-3">
      <div class="rounded-md bg-accent-soft px-3 py-2">
        <p class="truncate text-[12px] font-semibold text-fg">{app.project?.name}</p>
        <p class="mt-0.5 truncate font-mono text-[10px] text-muted">{app.project?.url}</p>
      </div>

      {#if app.section === "collections"}
        <p class="label mt-5 px-1">Collections</p>
        <div class="mt-1.5 flex flex-col gap-0.5">
          {#each app.collections as collection (collection.name)}
            <button
              class="flex h-7 items-center gap-2 rounded-md px-2 text-left text-[12px] {app.collection ===
              collection.name
                ? 'bg-panel text-fg'
                : 'text-fg-secondary hover:bg-panel/60'}"
              onclick={() => (app.collection = collection.name)}
            >
              <Database size={13} class="shrink-0 text-muted" />
              <span class="truncate">{collection.name}</span>
            </button>
          {/each}
          {#if app.collections.length === 0}
            <p class="px-2 py-1 text-[11px] text-muted-2">No collections yet.</p>
          {/if}
        </div>
      {:else}
        <p class="label mt-5 px-1">Settings</p>
        <div class="mt-1.5 flex flex-col gap-0.5">
          {#each PANES as [pane, label] (pane)}
            <button
              class="h-7 rounded-md px-2 text-left text-[12px] {app.settingsPane === pane
                ? 'bg-panel text-fg'
                : 'text-fg-secondary hover:bg-panel/60'}"
              onclick={() => (app.settingsPane = pane)}
            >
              {label}
            </button>
          {/each}
        </div>
      {/if}

      <p class="mt-auto px-1 text-[10px] leading-4 text-muted-2">
        gRPC · device key session
      </p>
    </aside>
  {/if}

  <main class="min-w-0 flex-1 overflow-hidden">
    {#if app.section === "collections"}
      <Collections />
    {:else if app.section === "logs"}
      <Logs />
    {:else}
      <Settings />
    {/if}
  </main>
</div>
