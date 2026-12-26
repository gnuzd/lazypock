<script lang="ts">
  import { Loader, Trash2, Upload } from "@lucide/svelte";
  import { onMount } from "svelte";
  import { api, type PluginItem } from "$lib/api";
  import Button from "$lib/components/ui/Button.svelte";
  import Input from "$lib/components/ui/Input.svelte";
  import SettingsCard from "$lib/components/SettingsCard.svelte";
  import { app } from "$lib/state.svelte";
  import { toast } from "$lib/utils/toast.svelte";

  let plugins = $state<PluginItem[]>([]);
  let loading = $state(true);
  let busy = $state("");
  let confirming = $state("");
  let purgeCollections = $state(false);
  let bundleFile = $state<File | null>(null);
  let manifestFile = $state<File | null>(null);
  let wasmFile = $state<File | null>(null);
  let signatureFile = $state<File | null>(null);
  let settingKey = $state("");
  let settingValue = $state("");
  let secretKey = $state("");
  let secretValue = $state("");
  let selected = $state("");

  const url = () => app.project?.url ?? "";

  async function reload() {
    loading = true;
    try {
      plugins = await api.listPlugins(url());
      if (!plugins.some((p) => p.id === selected)) selected = plugins[0]?.id ?? "";
    } catch (cause) {
      toast.error(String(cause));
    } finally {
      loading = false;
    }
  }

  onMount(() => void reload());

  function toBase64(bytes: Uint8Array) {
    let binary = "";
    for (let at = 0; at < bytes.length; at += 8192) {
      binary += String.fromCharCode(...bytes.subarray(at, at + 8192));
    }
    return btoa(binary);
  }

  async function install() {
    busy = "install";
    try {
      let manifest = "";
      let wasm = "";
      let signature = "";
      if (bundleFile) {
        const bundle = JSON.parse(await bundleFile.text()) as {
          manifest?: string;
          wasm?: string;
          signature?: string;
        };
        if (!bundle.manifest || !bundle.wasm) throw new Error("Bundle needs manifest and wasm.");
        manifest = bundle.manifest;
        wasm = bundle.wasm;
        signature = bundle.signature ?? "";
      } else if (manifestFile && wasmFile) {
        manifest = await manifestFile.text();
        wasm = toBase64(new Uint8Array(await wasmFile.arrayBuffer()));
        signature = signatureFile
          ? toBase64(new Uint8Array(await signatureFile.arrayBuffer()))
          : "";
      } else {
        toast.error("Choose a bundle.json or a manifest (.toml) and wasm component.");
        return;
      }
      await api.installPlugin(url(), manifest, wasm, signature);
      bundleFile = manifestFile = wasmFile = signatureFile = null;
      await reload();
      toast.success("Plugin installed. Enable it after reviewing its manifest.");
    } catch (cause) {
      toast.error(String(cause));
    } finally {
      busy = "";
    }
  }

  async function toggle(plugin: PluginItem) {
    busy = plugin.id;
    try {
      await api.setPluginEnabled(url(), plugin.id, !plugin.enabled);
      await reload();
    } catch (cause) {
      toast.error(String(cause));
    } finally {
      busy = "";
    }
  }

  async function remove(plugin: PluginItem) {
    if (confirming !== plugin.id) {
      confirming = plugin.id;
      purgeCollections = false;
      return;
    }
    const purge = purgeCollections;
    confirming = "";
    purgeCollections = false;
    busy = plugin.id;
    try {
      await api.deletePlugin(url(), plugin.id, purge);
      await reload();
      toast.success(purge ? "Plugin and its collections deleted." : "Plugin deleted.");
    } catch (cause) {
      toast.error(String(cause));
    } finally {
      busy = "";
    }
  }

  async function loadSetting() {
    if (!selected || !settingKey.trim()) return;
    try {
      settingValue = (await api.getPluginSetting(url(), selected, settingKey.trim())) ?? "";
    } catch (cause) {
      toast.error(String(cause));
    }
  }

  async function saveSetting() {
    if (!selected || !settingKey.trim()) return;
    busy = "setting";
    try {
      await api.setPluginSetting(url(), selected, settingKey.trim(), settingValue);
      toast.success("Setting saved.");
    } catch (cause) {
      toast.error(String(cause));
    } finally {
      busy = "";
    }
  }

  async function saveSecret() {
    if (!selected || !secretKey.trim() || !secretValue) return;
    busy = "secret";
    try {
      await api.setPluginSecret(url(), selected, secretKey.trim(), secretValue);
      secretValue = "";
      toast.success("Secret stored encrypted.");
    } catch (cause) {
      toast.error(String(cause));
    } finally {
      busy = "";
    }
  }

  async function deleteSecret() {
    if (!selected || !secretKey.trim()) return;
    busy = "secret";
    try {
      await api.deletePluginSecret(url(), selected, secretKey.trim());
      toast.success("Secret removed.");
    } catch (cause) {
      toast.error(String(cause));
    } finally {
      busy = "";
    }
  }

  const file = (event: Event) => (event.currentTarget as HTMLInputElement).files?.[0] ?? null;
</script>

<SettingsCard
  title="Plugins"
  description="Signed WebAssembly components, sandboxed per project. Installed plugins start disabled."
>
  {#if loading}
    <div class="flex items-center gap-2 px-5 py-5 text-[12px] text-muted">
      <Loader size={13} class="animate-spin" /> Loading plugins…
    </div>
  {:else if plugins.length === 0}
    <p class="px-5 py-5 text-[12px] text-muted">No plugins installed yet.</p>
  {:else}
    {#each plugins as plugin (plugin.id)}
      <div class="flex items-start gap-3 border-b px-5 py-3 last:border-0">
        <div class="min-w-0 flex-1">
          <p class="truncate text-[13px] font-medium">
            {plugin.name} <span class="font-mono text-[11px] text-muted">v{plugin.version}</span>
          </p>
          <p class="mt-0.5 truncate font-mono text-[11px] text-muted">
            {plugin.id} · api {plugin.api} · {plugin.sha256.slice(0, 12)}
          </p>
          <details class="mt-1">
            <summary class="cursor-pointer text-[11px] text-muted">Manifest</summary>
            <pre class="mt-1 max-h-48 overflow-auto rounded-box bg-base-300 p-2 font-mono text-[11px] whitespace-pre-wrap">{plugin.manifest}</pre>
          </details>
        </div>
        <div class="flex shrink-0 items-center gap-2">
          <Button size="sm" variant="ghost" onclick={() => void toggle(plugin)} disabled={busy === plugin.id}>
            {plugin.enabled ? "Pause" : "Enable"}
          </Button>
          {#if confirming === plugin.id}
            <label class="flex cursor-pointer items-center gap-1 text-[11px] text-muted">
              <input class="checkbox checkbox-xs" type="checkbox" bind:checked={purgeCollections} />
              Delete collections
            </label>
          {/if}
          <Button
            size="sm"
            variant="ghost"
            onclick={() => void remove(plugin)}
            disabled={busy === plugin.id}
            title="Delete"
          >
            <Trash2 size={13} />
            {confirming === plugin.id ? "Confirm" : ""}
          </Button>
        </div>
      </div>
    {/each}
  {/if}
</SettingsCard>

<SettingsCard title="Install bundle" description="Manifest, WebAssembly component and optional Ed25519 signature.">
  <div class="space-y-3 px-5 py-4">
    <label class="flex cursor-pointer items-center gap-3 rounded-box border border-dashed bg-base-200/30 px-3 py-2.5 transition-colors hover:border-primary focus-within:border-primary focus-within:ring-2 focus-within:ring-primary/20">
      <span class="flex size-8 shrink-0 items-center justify-center rounded-field bg-base-200 text-muted">
        <Upload size={15} />
      </span>
      <span class="min-w-0 flex-1">
        <span class="block text-[12px] font-medium">Plugin bundle</span>
        <span class="block truncate text-[11px] text-muted">
          {bundleFile?.name ?? "Choose bundle.json from lazypock-plugin pack"}
        </span>
      </span>
      <span class="shrink-0 rounded-field border px-2 py-1 text-[11px] font-medium">Browse</span>
      <input
        class="sr-only"
        type="file"
        accept=".json,application/json"
        onchange={(e) => (bundleFile = file(e))}
      />
    </label>

    <div class="flex items-center gap-2 text-[11px] text-muted">
      <span class="h-px flex-1 bg-base-300"></span>
      or install separate files
      <span class="h-px flex-1 bg-base-300"></span>
    </div>

    <div class="grid gap-3 sm:grid-cols-3">
      <label class="cursor-pointer rounded-box border border-dashed px-3 py-2 transition-colors hover:border-primary focus-within:border-primary focus-within:ring-2 focus-within:ring-primary/20">
        <span class="block text-[12px] font-medium">manifest.toml</span>
        <span class="mt-0.5 block truncate text-[11px] text-muted">
          {manifestFile?.name ?? "Choose .toml"}
        </span>
        <input class="sr-only" type="file" accept=".toml,text/plain" onchange={(e) => (manifestFile = file(e))} />
      </label>
      <label class="cursor-pointer rounded-box border border-dashed px-3 py-2 transition-colors hover:border-primary focus-within:border-primary focus-within:ring-2 focus-within:ring-primary/20">
        <span class="block text-[12px] font-medium">plugin.wasm</span>
        <span class="mt-0.5 block truncate text-[11px] text-muted">
          {wasmFile?.name ?? "Choose .wasm"}
        </span>
        <input class="sr-only" type="file" accept=".wasm,application/wasm" onchange={(e) => (wasmFile = file(e))} />
      </label>
      <label class="cursor-pointer rounded-box border border-dashed px-3 py-2 transition-colors hover:border-primary focus-within:border-primary focus-within:ring-2 focus-within:ring-primary/20">
        <span class="block text-[12px] font-medium">plugin.sig <span class="font-normal text-muted">(optional)</span></span>
        <span class="mt-0.5 block truncate text-[11px] text-muted">
          {signatureFile?.name ?? "Choose signature file"}
        </span>
        <input class="sr-only" type="file" onchange={(e) => (signatureFile = file(e))} />
      </label>
    </div>
  </div>

  {#snippet footer()}
    <Button size="sm" onclick={() => void install()} disabled={busy === "install"}>
      {#if busy === "install"}<Loader size={13} class="animate-spin" />{:else}<Upload size={13} />{/if}
      Install
    </Button>
  {/snippet}
</SettingsCard>

{#if plugins.length > 0}
  <SettingsCard title="Plugin state" description="Settings and encrypted secrets for the selected plugin.">
    <div class="grid gap-3 px-5 py-4">
      <label class="text-[12px] text-muted">
        Plugin
        <select class="mt-1 block w-full rounded-box border bg-base-100 px-2 py-1.5 text-[13px]" bind:value={selected}>
          {#each plugins as plugin (plugin.id)}
            <option value={plugin.id}>{plugin.id}</option>
          {/each}
        </select>
      </label>
      <div class="flex flex-wrap items-end gap-2">
        <label class="min-w-32 flex-1 text-[12px] text-muted">
          Setting key
          <Input bind:value={settingKey} placeholder="api_url" />
        </label>
        <label class="min-w-32 flex-[2] text-[12px] text-muted">
          Setting value
          <Input bind:value={settingValue} placeholder="value" />
        </label>
        <Button size="sm" variant="outline" onclick={() => void loadSetting()}>Load</Button>
        <Button size="sm" onclick={() => void saveSetting()} disabled={busy === "setting"}>Save setting</Button>
      </div>
      <div class="flex flex-wrap items-end gap-2">
        <label class="min-w-32 flex-1 text-[12px] text-muted">
          Secret key
          <Input bind:value={secretKey} placeholder="api_key" />
        </label>
        <label class="min-w-32 flex-[2] text-[12px] text-muted">
          Secret value
          <Input type="password" bind:value={secretValue} placeholder="write-only" />
        </label>
        <Button size="sm" onclick={() => void saveSecret()} disabled={busy === "secret"}>Save secret</Button>
        <Button size="sm" variant="ghost" onclick={() => void deleteSecret()} disabled={busy === "secret"}>Delete</Button>
      </div>
    </div>
  </SettingsCard>
{/if}
