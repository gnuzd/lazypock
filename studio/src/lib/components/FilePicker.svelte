<script lang="ts">
  import { File as FileIcon, Loader, Upload } from "@lucide/svelte";
  import { onMount } from "svelte";
  import { fileSrc, type FileItem } from "$lib/api";
  import Button from "$lib/components/ui/Button.svelte";
  import { app } from "$lib/state.svelte";
  import { library } from "$lib/utils/library.svelte";

  let { onpick }: { onpick: (file: FileItem) => void } = $props();

  const shelf = library(() => app.project?.url ?? "");
  let input: HTMLInputElement | undefined = $state();

  onMount(() => void shelf.more());

  async function upload(file: File | undefined) {
    if (!file) return;
    const row = await shelf.upload(file);
    if (row) onpick(row);
  }

  const isImage = (file: FileItem) => file.mime.startsWith("image/");
  const kb = (size: number) => (size < 1024 ? `${size} B` : `${Math.round(size / 1024)} kB`);
</script>

<div class="flex w-[320px] flex-col gap-2 rounded-box border bg-base-100 p-2 shadow-xl">
  <div class="flex items-center gap-1">
    <p class="text-[11px] font-bold uppercase tracking-[0.04em] text-muted">Library</p>
    <Button
      variant="ghost"
      size="sm"
      class="ml-auto h-6 px-1.5 text-[11px]"
      onclick={() => input?.click()}
      disabled={shelf.uploading}
    >
      {#if shelf.uploading}
        <Loader size={12} class="animate-spin" />
      {:else}
        <Upload size={12} />
      {/if}
      Upload
    </Button>
    <input
      bind:this={input}
      type="file"
      class="hidden"
      onchange={(event) => {
        void upload(event.currentTarget.files?.[0]);
        event.currentTarget.value = "";
      }}
    />
  </div>

  {#if shelf.error}
    <p class="text-[11px] leading-4 text-error">{shelf.error}</p>
  {:else if shelf.items.length === 0 && !shelf.loading}
    <p class="py-4 text-center text-[11px] text-muted">Nothing uploaded yet.</p>
  {/if}

  <div class="grid max-h-[240px] grid-cols-4 gap-1 overflow-y-auto">
    {#each shelf.items as file (file.id)}
      <button
        type="button"
        class="group relative aspect-square overflow-hidden rounded-field border bg-base-200 transition-colors hover:border-primary"
        title="{file.name} · {kb(file.size)}"
        onclick={() => onpick(file)}
      >
        {#if isImage(file)}
          <img
            src={fileSrc(app.project?.url ?? "", file.url, "200x200")}
            alt={file.name}
            class="size-full object-cover"
            loading="lazy"
          />
        {:else}
          <span class="grid size-full place-items-center text-muted"><FileIcon size={16} /></span>
        {/if}
      </button>
    {/each}
  </div>

  {#if !shelf.done}
    <Button
      variant="ghost"
      size="sm"
      class="h-6 text-[11px]"
      onclick={() => void shelf.more()}
      disabled={shelf.loading}
    >
      {shelf.loading ? "Loading…" : "Load more"}
    </Button>
  {/if}
</div>
