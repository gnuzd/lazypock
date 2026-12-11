<script lang="ts">
  import { Download, Loader, Upload } from "@lucide/svelte";
  import { open, save } from "@tauri-apps/plugin-dialog";
  import { api, type BackupPreview, type ImportResult } from "$lib/api";
  import Button from "$lib/components/ui/Button.svelte";
  import SettingsCard from "$lib/components/SettingsCard.svelte";
  import Switch from "$lib/components/ui/Switch.svelte";
  import { app } from "$lib/state.svelte";
  import { toast } from "$lib/utils/toast.svelte";

  /** The chosen file and what it says it holds, read before anything is changed. */
  let file = $state<{ path: string; name: string } | null>(null);
  let preview = $state<BackupPreview | null>(null);
  let deleteMissing = $state(false);
  let reading = $state(false);
  let exporting = $state(false);
  let importing = $state(false);
  let result = $state<ImportResult | null>(null);

  const url = () => app.project?.url ?? "";
  const ZIP = [{ name: "Backup", extensions: ["zip"] }];

  const when = (iso: string) =>
    new Date(iso).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });

  async function write() {
    if (!app.project) return;
    const path = await save({
      defaultPath: `lazypock-backup-${new Date().toISOString().slice(0, 10)}.zip`,
      filters: ZIP,
    });
    if (!path) return;
    exporting = true;
    try {
      const bytes = await api.exportBackup(url(), path);
      toast.success(`Backup saved (${(bytes / 1024 / 1024).toFixed(1)} MB).`);
    } catch (cause) {
      toast.error(String(cause));
    } finally {
      exporting = false;
    }
  }

  async function choose() {
    const path = await open({ multiple: false, directory: false, filters: ZIP });
    if (!path) return;
    result = null;
    reading = true;
    try {
      preview = await api.previewBackup(path);
      deleteMissing = false;
      file = { path, name: path.split(/[\\/]/).pop() ?? path };
    } catch (cause) {
      preview = null;
      file = null;
      toast.error(String(cause));
    } finally {
      reading = false;
    }
  }

  function clear() {
    file = null;
    preview = null;
    result = null;
  }

  async function restore() {
    if (!file || !app.project) return;
    importing = true;
    try {
      result = await api.importBackup(url(), file.path, deleteMissing);
      preview = null;
      file = null;
      // A restore can add, change or remove collections; the sidebar must not lag.
      await app.loadCollections();
      if (app.collection && !app.collections.some((c) => c.name === app.collection)) {
        app.collection = null;
      }
      toast.success("Backup restored.");
    } catch (cause) {
      toast.error(String(cause));
    } finally {
      importing = false;
    }
  }
</script>

<SettingsCard
  title="Export"
  description="Schema, records and file details in one zip. File contents stay on the server."
>
  <div class="flex items-center justify-between gap-4 px-5 py-4">
    <p class="text-[12px] leading-5 text-muted-2">
      Useful before a destructive change, or to move a project to another server.
    </p>
    <Button onclick={write} disabled={exporting}>
      {#if exporting}<Loader size={14} class="animate-spin" />{:else}<Download size={14} />{/if}
      Save backup…
    </Button>
  </div>
</SettingsCard>

<SettingsCard title="Import" description="Restore a backup made by this server.">
  {#if result}
    <div class="space-y-3 px-5 py-4">
      <p class="text-[13px] font-medium">Restored.</p>
      <ul class="space-y-1 text-[12px] leading-5 text-muted-2">
        <li>{result.collectionsCreated} collections created, {result.collectionsUpdated} updated.</li>
        <li>{result.recordsCreated.toLocaleString()} records created, {result.recordsUpdated.toLocaleString()} updated.</li>
        <li>{result.files} files.</li>
      </ul>
      {#if result.notes.length}
        <div>
          <p class="mb-1 text-[12px] font-medium">Left alone</p>
          <ul class="space-y-1 text-[12px] leading-5 text-muted-2">
            {#each result.notes as note (note)}
              <li>{note}</li>
            {/each}
          </ul>
        </div>
      {/if}
      <Button variant="outline" size="sm" onclick={clear}>Done</Button>
    </div>
  {:else if file && preview}
    <div class="space-y-3 px-5 py-4">
      <div>
        <p class="truncate text-[13px] font-medium" title={file.path}>{file.name}</p>
        <p class="text-[12px] leading-5 text-muted-2">
          {when(preview.createdAt)} · {preview.records.toLocaleString()} records · {preview.files} files
        </p>
      </div>
      <div class="max-h-40 space-y-1 overflow-y-auto rounded-field border bg-base-200/50 px-3 py-2">
        {#each preview.collections as collection (collection.name)}
          <p class="flex justify-between gap-3 text-[12px]">
            <span class="truncate">{collection.name}</span>
            <span class="shrink-0 text-muted-2">{collection.records.toLocaleString()}</span>
          </p>
        {:else}
          <p class="text-[12px] text-muted-2">No collections in this backup.</p>
        {/each}
      </div>
      <Switch bind:checked={deleteMissing}>
        Delete collections and fields the backup leaves out
      </Switch>
      <div class="flex gap-2">
        <Button onclick={restore} disabled={importing}>
          {#if importing}<Loader size={14} class="animate-spin" />{:else}<Upload size={14} />{/if}
          Restore
        </Button>
        <Button variant="outline" onclick={clear} disabled={importing}>Cancel</Button>
      </div>
    </div>
  {:else}
    <div class="flex items-center justify-between gap-4 px-5 py-4">
      <p class="text-[12px] leading-5 text-muted-2">
        Existing records with the same id are updated; everything else is added.
      </p>
      <Button variant="outline" onclick={choose} disabled={reading}>
        {#if reading}<Loader size={14} class="animate-spin" />{:else}<Upload size={14} />{/if}
        Choose backup…
      </Button>
    </div>
  {/if}
</SettingsCard>