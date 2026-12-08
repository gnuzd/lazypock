<script lang="ts">
  import {
    Image as ImageIcon,
    Italic,
    Link as LinkIcon,
    List,
    ListOrdered,
    Upload,
  } from "@lucide/svelte";
  import { tick } from "svelte";
  import { FILE_SCHEME, api, type FileItem } from "$lib/api";
  import FilePicker from "$lib/components/FilePicker.svelte";
  import { app } from "$lib/state.svelte";
  import { toast } from "$lib/utils/toast.svelte";
  import { toHtml } from "$lib/utils/markdown";

  let {
    value = $bindable(""),
    label,
    placeholder = "Write in markdown…",
  }: { value?: string; label?: string; placeholder?: string } = $props();

  let mode = $state<"write" | "preview">("write");
  let area: HTMLTextAreaElement | undefined = $state();
  /** `menu` for the two choices, `pick` once the library is open. */
  let image = $state<"menu" | "pick" | null>(null);
  let uploader: HTMLInputElement | undefined = $state();

  // The preview loads `/api/files/…` through the scheme the app serves.
  const html = $derived(toHtml(value, FILE_SCHEME));

  async function focusSelection(start: number, end: number) {
    await tick();
    area?.focus();
    area?.setSelectionRange(start, end);
  }

  /** Wraps the selection, or the sample word when nothing is selected. */
  function wrap(before: string, after = before, sample = "text") {
    if (!area) return;
    const { selectionStart: start, selectionEnd: end } = area;
    const picked = value.slice(start, end) || sample;
    value = value.slice(0, start) + before + picked + after + value.slice(end);
    void focusSelection(start + before.length, start + before.length + picked.length);
  }

  /** Marks every line the selection touches, toggling the marker off first. */
  function prefix(marker: string) {
    if (!area) return;
    const { selectionStart: start, selectionEnd: end } = area;
    const from = value.lastIndexOf("\n", start - 1) + 1;
    const block = value.slice(from, end) || "text";
    const next = block
      .split("\n")
      .map((line) => marker + line.replace(marker, ""))
      .join("\n");
    value = value.slice(0, from) + next + value.slice(end);
    void focusSelection(from + next.length, from + next.length);
  }

  function link() {
    if (!area) return;
    const url = window.prompt("Link URL", "https://");
    if (url) wrap("[", `](${url})`, "text");
  }

  /** Inserts `![name](/api/files/…)` at the cursor: the record keeps a path, not a host. */
  function insertImage(file: FileItem) {
    image = null;
    const snippet = `![${file.name}](${file.url})`;
    if (!area) {
      value = `${value}${snippet}`;
      return;
    }
    const { selectionStart: start, selectionEnd: end } = area;
    value = value.slice(0, start) + snippet + value.slice(end);
    void focusSelection(start + snippet.length, start + snippet.length);
  }

  async function uploadImage(file: File | undefined) {
    if (!file) return;
    try {
      insertImage(await api.uploadFile(app.project?.url ?? "", file));
    } catch (cause) {
      toast.error(String(cause));
    }
  }

  const TABS = ["write", "preview"] as const;

  const TOOLS: {
    label: string;
    glyph?: string;
    icon?: typeof Italic;
    action: () => void;
  }[] = [
    { label: "Bold", glyph: "B", action: () => wrap("**") },
    { label: "Italic", icon: Italic, action: () => wrap("*") },
    { label: "Code", glyph: "`", action: () => wrap("`") },
    { label: "Link", icon: LinkIcon, action: link },
    { label: "Bullet list", icon: List, action: () => prefix("- ") },
    { label: "Numbered list", icon: ListOrdered, action: () => prefix("1. ") },
    { label: "Heading", glyph: "H", action: () => prefix("## ") },
  ];
</script>

<div class="rounded-field border bg-base-100 focus-within:border-primary">
  <div class="flex items-center gap-0.5 border-b px-1.5 py-1">
    <div class="flex items-center gap-0.5" role="toolbar" aria-label="Formatting">
      {#each TOOLS as tool (tool.label)}
        {@const Icon = tool.icon}
        <button
          type="button"
          class="grid size-6 place-items-center rounded-field text-muted hover:bg-base-300 hover:text-base-content"
          aria-label={tool.label}
          title={tool.label}
          disabled={mode === "preview"}
          onmousedown={(event) => event.preventDefault()}
          onclick={tool.action}
        >
          {#if Icon}
            <Icon size={13} />
          {:else}
            <span class="font-mono text-[12px] font-semibold">{tool.glyph}</span>
          {/if}
        </button>
      {/each}
      <div class="relative">
        <button
          type="button"
          class="grid size-6 place-items-center rounded-field text-muted hover:bg-base-300 hover:text-base-content"
          aria-label="Image"
          title="Image"
          aria-expanded={image !== null}
          disabled={mode === "preview"}
          onmousedown={(event) => event.preventDefault()}
          onclick={() => (image = image ? null : "menu")}
        >
          <ImageIcon size={13} />
        </button>
        {#if image}
          <div class="absolute top-[calc(100%+4px)] left-0 z-50">
            {#if image === "menu"}
              <div class="flex w-[170px] flex-col rounded-box border bg-base-100 p-1 shadow-xl">
                <button
                  type="button"
                  class="flex items-center gap-2 rounded-field px-2 py-1.5 text-left text-[12px] hover:bg-base-300"
                  onclick={() => uploader?.click()}
                >
                  <Upload size={13} /> Upload new
                </button>
                <button
                  type="button"
                  class="flex items-center gap-2 rounded-field px-2 py-1.5 text-left text-[12px] hover:bg-base-300"
                  onclick={() => (image = "pick")}
                >
                  <ImageIcon size={13} /> Pick existing
                </button>
              </div>
            {:else}
              <FilePicker onpick={insertImage} />
            {/if}
          </div>
        {/if}
      </div>
    </div>
    <div class="ml-auto flex items-center gap-0.5 rounded-field bg-base-200 p-0.5">
      {#each TABS as tab (tab)}
        <button
          type="button"
          class="rounded-field px-2 py-0.5 text-[11px] transition-colors {mode === tab
            ? 'bg-base-100 text-base-content'
            : 'text-muted hover:text-base-content'}"
          aria-pressed={mode === tab}
          onclick={() => (mode = tab)}
        >
          {tab === "write" ? "Write" : "Preview"}
        </button>
      {/each}
    </div>
  </div>

  {#if mode === "write"}
    <textarea
      bind:this={area}
      bind:value
      rows={8}
      spellcheck="false"
      {placeholder}
      aria-label={label ?? placeholder}
      class="block min-h-[180px] w-full resize-none bg-transparent px-3 py-2 font-mono text-[12px] leading-5 outline-none placeholder:text-muted-2"
    ></textarea>
  {:else if value.trim() === ""}
    <p class="min-h-[180px] px-3 py-2 text-[12px] text-muted">Nothing to preview.</p>
  {:else}
    <div class="markdown min-h-[180px] px-3 py-2 text-[13px] leading-5">
      {@html html}
    </div>
  {/if}
</div>
<input
  bind:this={uploader}
  type="file"
  accept="image/*"
  class="hidden"
  onchange={(event) => {
    void uploadImage(event.currentTarget.files?.[0]);
    event.currentTarget.value = "";
  }}
/>
