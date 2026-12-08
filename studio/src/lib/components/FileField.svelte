<script lang="ts">
  import { ImagePlus, X } from "@lucide/svelte";
  import { fileSrc, type Field } from "$lib/api";
  import Button from "$lib/components/ui/Button.svelte";
  import FilePicker from "$lib/components/FilePicker.svelte";
  import { app } from "$lib/state.svelte";

  let {
    field,
    values,
    multiple,
    onchange,
  }: {
    field: Field;
    /** File names the field holds, as the server stores them. */
    values: string[];
    multiple: boolean;
    onchange: (names: string[]) => void;
  } = $props();

  let picking = $state(false);

  const origin = $derived(app.project?.url ?? "");
  const isImage = (name: string) => /\.(png|jpe?g|gif|webp|avif|svg)$/i.test(name);
  const thumb = (name: string) => fileSrc(origin, `/api/files/${name}`, "200x200");

  function take(name: string) {
    picking = false;
    // A maxSelect of one is a text column: the new file replaces the old one.
    onchange(multiple ? [...new Set([...values, name])] : [name]);
  }
</script>

<div class="relative flex flex-wrap items-start gap-2">
  {#each values as name (name)}
    <div class="relative size-16 overflow-hidden rounded-field border bg-base-200">
      {#if isImage(name)}
        <img src={thumb(name)} alt={name} class="size-full object-cover" />
      {:else}
        <span class="grid size-full place-items-center px-1 text-center text-[10px] break-all text-muted">
          {name}
        </span>
      {/if}
      <button
        type="button"
        class="absolute top-0 right-0 grid size-4 place-items-center bg-base-content/60 text-base-100 hover:bg-error"
        aria-label="Remove {name}"
        onclick={() => onchange(values.filter((value) => value !== name))}
      >
        <X size={10} />
      </button>
    </div>
  {/each}

  {#if multiple || values.length === 0}
    <Button
      variant="ghost"
      size="sm"
      class="size-16 flex-col gap-1 border border-dashed text-[10px] text-muted hover:text-base-content"
      onclick={() => (picking = !picking)}
      aria-label="Choose a file for {field.name}"
    >
      <ImagePlus size={16} />
      Choose
    </Button>
  {/if}

  {#if picking}
    <div class="absolute top-[calc(100%+4px)] left-0 z-50">
      <FilePicker onpick={(file) => take(file.name)} />
    </div>
  {/if}
</div>
