<script lang="ts">
  import {
    Database,
    LayoutGrid,
    LogOut,
    ScrollText,
    Settings as SettingsIcon,
  } from "@lucide/svelte";
  import { app } from "$lib/state.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import Collections from "$lib/views/Collections.svelte";
  import Logs from "$lib/views/Logs.svelte";
  import Settings from "$lib/views/Settings.svelte";

  const SECTIONS = [
    { section: "collections", label: "Collections", icon: LayoutGrid },
    { section: "logs", label: "Logs", icon: ScrollText },
    { section: "settings", label: "Settings", icon: SettingsIcon },
  ] as const;

  const PANES = [
    ["project", "Project"],
    ["server", "Server"],
    ["device", "Device"],
  ] as const;

  // The rail icons have no label of their own, so they carry their own box.
  const RAIL =
    "mt-1 grid size-[38px] place-items-center p-0 aria-[current=true]:bg-primary/15 aria-[current=true]:text-primary";
  const ITEM = "h-7 w-full justify-start px-2 text-[12px] font-normal";
</script>

<!-- macOS Overlay title bar floats the traffic lights over the webview; this
 strip keeps them clear of the UI and gives the window a drag handle. -->
<div class="flex h-screen flex-col overflow-hidden bg-base-200">
  <div class="h-7 shrink-0" data-tauri-drag-region></div>
  <div class="flex min-h-0 flex-1 gap-2 p-2">
    <nav class="flex w-14 shrink-0 flex-col items-center rounded-box py-2" aria-label="Sections">
      {#each SECTIONS as item (item.section)}
        <Button
          variant="ghost"
          class={RAIL}
          aria-current={app.section === item.section}
          title={item.label}
          aria-label={item.label}
          onclick={() => app.show(item.section)}
        >
          <item.icon size={18} />
        </Button>
      {/each}

      <Button
        variant="ghost"
        class="{RAIL} mt-auto"
        title="Disconnect"
        aria-label="Disconnect"
        onclick={() => void app.disconnect()}
      >
        <LogOut size={18} />
      </Button>
    </nav>

    {#if app.section !== "logs"}
      <aside class="flex w-[232px] shrink-0 flex-col rounded-box border bg-base-100 p-3">
        <div class="rounded-field border border-primary/20 bg-primary/10 px-3 py-2">
          <p class="truncate text-[12px] font-semibold text-base-content">
            {app.project?.name}
          </p>
          <p class="mt-0.5 truncate font-mono text-[10px] text-muted">
            {app.project?.url}
          </p>
        </div>

        {#if app.section === "collections"}
          <p class="text-[11px] font-bold uppercase tracking-[0.04em] text-muted mt-5 px-1">
            Collections
          </p>
          <div class="mt-1.5 flex flex-col gap-0.5">
            {#each app.collections as collection (collection.name)}
              <Button
                variant="ghost"
                size="sm"
                class="{ITEM} gap-2 {app.collection === collection.name
                  ? 'bg-base-300 text-base-content'
                  : ''}"
                onclick={() => (app.collection = collection.name)}
              >
                <Database size={13} class="shrink-0 text-muted" />
                <span class="truncate">{collection.name}</span>
              </Button>
            {/each}
            {#if app.collections.length === 0}
              <p class="px-2 py-1 text-[11px] text-muted-2">No collections yet.</p>
            {/if}
          </div>
        {:else}
          <p class="text-[11px] font-bold uppercase tracking-[0.04em] text-muted mt-5 px-1">
            Settings
          </p>
          <div class="mt-1.5 flex flex-col gap-0.5">
            {#each PANES as [pane, label] (pane)}
              <Button
                variant="ghost"
                size="sm"
                class="{ITEM} {app.settingsPane === pane ? 'bg-base-300 text-base-content' : ''}"
                onclick={() => (app.settingsPane = pane)}
              >
                {label}
              </Button>
            {/each}
          </div>
        {/if}

        <p class="mt-auto px-1 text-[10px] leading-4 text-muted-2">gRPC · device key session</p>
      </aside>
    {/if}

    <main class="min-w-0 flex-1 bg-base-100 rounded-box overflow-hidden">
      {#if app.section === "collections"}
        <Collections />
      {:else if app.section === "logs"}
        <Logs />
      {:else}
        <Settings />
      {/if}
    </main>
  </div>
</div>
