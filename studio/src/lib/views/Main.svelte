<script lang="ts">
  import {
    BookText,
    FileText,
    Gauge,
    Images,
    LogOut,
    Plus,
    ScrollText,
    Settings as SettingsIcon,
    Sparkles,
    Webhook,
  } from "@lucide/svelte";
  import { app } from "$lib/state.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import Input from "$lib/components/ui/Input.svelte";
  import Collections from "$lib/views/Collections.svelte";
  import Assistant from "$lib/views/Assistant.svelte";
  import Gallery from "$lib/views/Gallery.svelte";
  import Hooks from "$lib/views/Hooks.svelte";
  import Logs from "$lib/views/Logs.svelte";
  import Overview from "$lib/views/Overview.svelte";
  import Settings from "$lib/views/Settings.svelte";
  import { editCollection } from "$lib/utils/collection-editor";

  const SECTIONS = [
    { section: "overview", label: "Overview", icon: Gauge },
    { section: "assistant", label: "Assistant", icon: Sparkles },
    { section: "collections", label: "Collections", icon: BookText },
    { section: "gallery", label: "Gallery", icon: Images },
    { section: "hooks", label: "Event hooks", icon: Webhook },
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

  /** The dot follows the health probe that ran when the project opened. */
  const connected = $derived(app.health !== null);
  const sectionLabel = $derived(
    SECTIONS.find((item) => item.section === app.section)?.label ?? "",
  );

  let filter = $state("");
  const listed = $derived(
    app.collections.filter((collection) =>
      collection.name.toLowerCase().includes(filter.trim().toLowerCase()),
    ),
  );
</script>

<!-- macOS Overlay title bar floats the traffic lights over the webview; this
 strip keeps them clear of the UI and gives the window a drag handle. -->
<div class="flex h-screen flex-col overflow-hidden bg-base-200">
  <!-- The window title line: where you are on the left, the connection on the
       right. Plenty of left padding: the traffic lights live there. -->
  <header
    class="flex h-7 shrink-0 items-center justify-between gap-3 pr-3 pl-[80px] pt-1"
    data-tauri-drag-region="deep"
  >
    <div
      class="flex h-[22px] min-w-0 items-center gap-1.5 text-[11px] text-muted"
    >
      <span class="max-w-[180px] truncate">{app.project?.name}</span>
      <span class="text-muted">/</span>
      <span class="shrink-0">{sectionLabel}</span>
      {#if app.section === "collections" && app.collection}
        <span class="text-muted">/</span>
        <span class="max-w-[200px] truncate font-medium text-base-content"
          >{app.collection}</span
        >
      {/if}
    </div>

    <div class="flex h-[22px] shrink-0 items-center gap-2">
      <span class="text-[10px] text-muted">gRPC · device key session</span>
      <div
        class="group relative flex h-[22px] items-center gap-1.5 rounded-selector pl-2 pr-2.5 transition-colors hover:bg-base-300/60"
      >
        <span class="relative flex size-2">
          {#if connected}
            <span
              class="absolute inline-flex size-full animate-ping rounded-full bg-success opacity-60"
            ></span>
          {/if}
          <span
            class="relative inline-flex size-2 rounded-full {connected
              ? 'bg-success'
              : 'bg-error'}"
          ></span>
        </span>
        <span class="max-w-[220px] truncate text-[11px] font-medium text-muted">
          {app.project?.name}
        </span>

        <!-- Hover card: the name alone fits in the title line, the rest waits here. -->
        <div
          class="pointer-events-none invisible absolute right-0 top-full z-50 mt-1.5 w-[260px] rounded-box border bg-base-100 p-3 shadow-xl group-hover:visible"
        >
          <p class="truncate text-[12px] font-semibold text-base-content">
            {app.project?.name}
          </p>
          <p class="mt-0.5 truncate font-mono text-[10px] text-muted">
            {app.project?.url}
          </p>
          <p
            class="mt-2 text-[11px] {connected ? 'text-success' : 'text-error'}"
          >
            {connected
              ? `Reachable${app.health?.version ? ` · v${app.health.version}` : ""}`
              : "Not reachable"}
          </p>
        </div>
      </div>
    </div>
  </header>
  <div class="flex min-h-0 flex-1 gap-2 p-2">
    <nav
      class="flex w-14 shrink-0 flex-col items-center rounded-box py-2"
      aria-label="Sections"
    >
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

    {#if app.section === "collections" || app.section === "settings"}
      <aside
        class="flex w-[232px] shrink-0 flex-col rounded-box shadow-xs bg-base-100 p-3"
      >
        {#if app.section === "collections"}
          <div class="mt-1 flex items-center gap-1 pl-1">
            <p
              class="text-[11px] font-bold uppercase tracking-[0.04em] text-muted"
            >
              Collections
            </p>
            <Button
              variant="ghost"
              size="sm"
              class="ml-auto size-[22px] px-0 text-muted"
              title="New collection"
              aria-label="New collection"
              onclick={() => editCollection(null)}
            >
              <Plus size={14} />
            </Button>
          </div>

          <Input
            class="mt-1.5 h-7 text-[12px] mb-2"
            placeholder="Filter collections…"
            aria-label="Filter collections"
            bind:value={filter}
          />

          <div class="mt-1.5 flex min-h-0 flex-col gap-0.5 overflow-y-auto">
            {#each listed as collection (collection.name)}
              <Button
                variant="ghost"
                size="sm"
                class="{ITEM} gap-2 {app.collection === collection.name
                  ? 'bg-base-300 text-base-content'
                  : ''}"
                onclick={() => (app.collection = collection.name)}
              >
                <FileText size={13} class="shrink-0 text-muted" />
                <span class="truncate">{collection.name}</span>
              </Button>
            {/each}
            {#if listed.length === 0}
              <p class="px-2 py-1 text-[11px] text-muted">
                {app.collections.length === 0
                  ? "No collections yet."
                  : "Nothing matches."}
              </p>
            {/if}
          </div>
        {:else}
          <p
            class="text-[11px] font-bold uppercase tracking-[0.04em] text-muted mt-1 px-1"
          >
            Settings
          </p>
          <div class="mt-1.5 flex flex-col gap-0.5">
            {#each PANES as [pane, label] (pane)}
              <Button
                variant="ghost"
                size="sm"
                class="{ITEM} {app.settingsPane === pane
                  ? 'bg-base-300 text-base-content'
                  : ''}"
                onclick={() => (app.settingsPane = pane)}
              >
                {label}
              </Button>
            {/each}
          </div>
        {/if}
      </aside>
    {/if}

    <main class="min-w-0 flex-1 bg-base-100 rounded-box overflow-hidden">
      {#if app.section === "overview"}
        <Overview />
      {:else if app.section === "assistant"}
        <Assistant />
      {:else if app.section === "collections"}
        <Collections />
      {:else if app.section === "gallery"}
        <Gallery />
      {:else if app.section === "hooks"}
        <Hooks />
      {:else if app.section === "logs"}
        <Logs />
      {:else}
        <Settings />
      {/if}
    </main>
  </div>
</div>
