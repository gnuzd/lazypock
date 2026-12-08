<script lang="ts">
  import { Check, Copy, File as FileIcon, Loader, Trash2, Upload } from "@lucide/svelte";
  import { onMount } from "svelte";
  import { fileSrc } from "$lib/api";
  import Button from "$lib/components/ui/Button.svelte";
  import { app } from "$lib/state.svelte";
  import { toast } from "$lib/utils/toast.svelte";
  import { library } from "$lib/utils/library.svelte";
  import { modal } from "$lib/utils/modal.svelte";
  import ImagePreview from "$lib/components/ImagePreview.svelte";

  const shelf = library(() => app.project?.url ?? "");
  let input: HTMLInputElement | undefined = $state();
  let copied = $state("");
  let confirming = $state("");

  onMount(() => void shelf.reload());

  async function upload(files: FileList | null) {
    for (const file of Array.from(files ?? [])) await shelf.upload(file);
  }

  const isImage = (mime: string) => mime.startsWith("image/");
  const kb = (size: number) => (size < 1024 ? `${size} B` : `${Math.round(size / 1024)} kB`);

  /** Two clicks, as everywhere else: the first one asks, the second one deletes. */
  async function destroy(file: string) {
    if (confirming !== file) {
      confirming = file;
      return;
    }
    confirming = "";
    try {
      await shelf.remove(file);
      toast.success("File deleted.");
    } catch (cause) {
      toast.error(String(cause));
    }
  }

  /** The path a record stores, made absolute so it opens anywhere. */
  async function copy(file: string, url: string) {
    await navigator.clipboard.writeText(`${app.apiBase}${url}`);
    copied = file;
    toast.success("URL copied.");
    setTimeout(() => (copied = ""), 1200);
  }
</script>

<section class="flex h-full flex-col">
  <header class="flex items-center gap-3 border-b px-6 py-4">
    <div>
      <h1 class="text-[15px] font-semibold tracking-tight">Gallery</h1>
      <p class="mt-0.5 text-[12px] text-muted">
        Every upload the library holds. Records and the editor pick from here.
      </p>
    </div>
    <div class="ml-auto flex items-center gap-1.5">
      <Button size="sm" onclick={() => input?.click()} disabled={shelf.uploading}>
        {#if shelf.uploading}
          <Loader size={13} class="animate-spin" />
        {:else}
          <Upload size={13} />
        {/if}
        Upload files
      </Button>
      <input
        bind:this={input}
        type="file"
        multiple
        class="hidden"
        onchange={(event) => {
          void upload(event.currentTarget.files);
          event.currentTarget.value = "";
        }}
      />
    </div>
  </header>

  <div class="min-h-0 flex-1 overflow-y-auto p-4">
    {#if shelf.error}
      <p class="px-2 py-6 text-center text-[12px] text-error">{shelf.error}</p>
    {:else if shelf.items.length === 0 && !shelf.loading}
      <div class="grid h-full place-items-center">
        <div class="text-center">
          <p class="text-[13px] font-medium">No files yet</p>
          <p class="mt-0.5 text-[12px] text-muted">Upload an image or a document to use it anywhere.</p>
        </div>
      </div>
    {:else}
      <div class="grid grid-cols-[repeat(auto-fill,minmax(150px,1fr))] gap-2">
        {#each shelf.items as file (file.id)}
          <figure class="group flex flex-col overflow-hidden rounded-box border bg-base-100">
            <div class="relative aspect-square bg-base-200">
              {#if isImage(file.mime)}
                <button
                  type="button"
                  class="block size-full cursor-zoom-in"
                  aria-label="Preview {file.name}"
                  onclick={() => modal.open(ImagePreview, { bare: true, size: "full", props: { file } })}
                >
                  <img
                    src={fileSrc(file.url, "400x400")}
                    alt={file.name}
                    class="size-full object-cover"
                    loading="lazy"
                  />
                </button>
              {:else}
                <span class="grid size-full place-items-center text-muted">
                  <FileIcon size={22} />
                </span>
              {/if}
              <div
                class="absolute top-1 right-1 flex items-center gap-1 opacity-0 transition-opacity group-hover:opacity-100"
              >
                <button
                  type="button"
                  class="grid size-6 place-items-center rounded-field bg-base-100/90 text-muted hover:text-base-content"
                  title="Copy URL"
                  aria-label="Copy the URL of {file.name}"
                  onclick={() => void copy(file.id, file.url)}
                >
                  {#if copied === file.id}
                    <Check size={12} />
                  {:else}
                    <Copy size={12} />
                  {/if}
                </button>
                <button
                  type="button"
                  class={confirming === file.name
                    ? "h-6 rounded-field bg-error px-1.5 text-[10px] font-semibold text-white"
                    : "grid size-6 place-items-center rounded-field bg-base-100/90 text-muted hover:text-error"}
                  title={confirming === file.name ? "Delete for good" : "Delete"}
                  aria-label="Delete {file.name}"
                  onclick={() => void destroy(file.name)}
                  onblur={() => (confirming = "")}
                >
                  {#if confirming === file.name}
                    Delete?
                  {:else}
                    <Trash2 size={12} />
                  {/if}
                </button>
              </div>
            </div>
            <figcaption class="flex flex-col px-2 py-1.5">
              <span class="truncate text-[11px] font-medium" title={file.name}>{file.name}</span>
              <span class="text-[10px] text-muted-2">
                {kb(file.size)}{file.width ? ` · ${file.width}×${file.height}` : ""}
              </span>
            </figcaption>
          </figure>
        {/each}
      </div>

      {#if !shelf.done}
        <div class="mt-3 flex justify-center">
          <Button
            variant="ghost"
            size="sm"
            onclick={() => void shelf.more()}
            disabled={shelf.loading}
          >
            {shelf.loading ? "Loading…" : "Load more"}
          </Button>
        </div>
      {/if}
    {/if}
  </div>
</section>
