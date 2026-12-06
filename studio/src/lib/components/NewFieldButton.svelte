<script lang="ts">
  import {
    Braces,
    Calendar,
    FileCode,
    File as FileIcon,
    GitBranch,
    Hash,
    Link,
    List,
    Mail,
    MapPin,
    Plus,
    ToggleLeft,
    Type,
  } from "@lucide/svelte";
  import Button from "$lib/components/ui/Button.svelte";

  let { onadd }: { onadd: (type: string) => void } = $props();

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

  const PALETTE = 136; // px: four rows of the grid plus its padding

  let open = $state(false);
  let place = $state({ left: 0, top: 0, width: 0 });
  let trigger = $state<HTMLButtonElement>();

  function toggle() {
    if (open) {
      open = false;
      return;
    }
    const rect = trigger?.getBoundingClientRect();
    if (!rect) return;
    // Fixed layer, so a scrolling parent cannot clip it; flip up when the
    // space below is short.
    const below = window.innerHeight - rect.bottom;
    const flip = below < PALETTE + 8 && rect.top > below;
    place = {
      left: rect.left,
      top: flip ? rect.top - PALETTE - 6 : rect.bottom + 6,
      width: rect.width,
    };
    open = true;
  }

  function pick(type: string) {
    open = false;
    onadd(type);
  }
</script>

<svelte:window
  onclick={(event) => {
    if (open && trigger && !trigger.contains(event.target as Node)) open = false;
  }}
  onscrollcapture={() => (open = false)}
  onresize={() => (open = false)}
/>

<button
  type="button"
  bind:this={trigger}
  class="flex h-9 w-full items-center justify-center gap-2 rounded-field border border-dashed border-base-content/25 bg-transparent text-[12px] font-medium text-base-content/80 hover:border-primary hover:bg-primary/15 hover:text-primary"
  aria-expanded={open}
  onclick={toggle}
>
  <Plus size={14} />
  <span>New field</span>
</button>

{#if open}
  <div
    class="fixed z-50 grid grid-cols-3 gap-0.5 rounded-box border border-base-300 bg-base-100 p-1.5 shadow-xl"
    style="left: {place.left}px; top: {place.top}px; width: {place.width}px;"
    role="menu"
  >
    {#each TYPES as entry (entry.type)}
      {@const Icon = entry.icon}
      <Button
        variant="ghost"
        size="sm"
        class="justify-start gap-1.5 px-1.5 py-1.5 text-[12px]"
        role="menuitem"
        onclick={() => pick(entry.type)}
      >
        <Icon size={13} class="shrink-0 text-muted" />
        <span class="truncate">{entry.label}</span>
      </Button>
    {/each}
  </div>
{/if}
