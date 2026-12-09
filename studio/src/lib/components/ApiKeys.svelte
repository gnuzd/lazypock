<script lang="ts">
  import { Copy, KeyRound, Loader, Plus, Trash2 } from "@lucide/svelte";
  import { onMount } from "svelte";
  import { api, type ApiKey, type CreatedApiKey } from "$lib/api";
  import Badge from "$lib/components/ui/Badge.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import Input from "$lib/components/ui/Input.svelte";
  import SettingsCard from "$lib/components/SettingsCard.svelte";
  import { app } from "$lib/state.svelte";
  import { toast } from "$lib/utils/toast.svelte";

  let keys = $state<ApiKey[]>([]);
  let loading = $state(true);
  let creating = $state(false);
  /** Days until expiry; empty means the key never expires. */
  let expires = $state("");
  let created = $state<CreatedApiKey | null>(null);
  let confirming = $state("");
  let copied = $state(false);

  const url = () => app.project?.url ?? "";

  async function reload() {
    loading = true;
    try {
      keys = await api.listApiKeys(url());
    } catch (cause) {
      toast.error(String(cause));
    } finally {
      loading = false;
    }
  }

  onMount(() => void reload());

  async function create() {
    const days = expires.trim() === "" ? 0 : Number(expires);
    if (!Number.isInteger(days) || days < 0) {
      toast.error("Expiry is a whole number of days; leave it empty for a key that never expires.");
      return;
    }
    creating = true;
    try {
      created = await api.createApiKey(url(), days);
      expires = "";
      copied = false;
      await reload();
      toast.success("Key created. Copy it now — it is not shown again.");
    } catch (cause) {
      toast.error(String(cause));
    } finally {
      creating = false;
    }
  }

  async function copy() {
    if (!created) return;
    await navigator.clipboard.writeText(created.key);
    copied = true;
    toast.success("Key copied.");
    setTimeout(() => (copied = false), 1200);
  }

  /** Two clicks, as everywhere else: the first one asks, the second one revokes. */
  async function revoke(key: ApiKey) {
    if (confirming !== key.id) {
      confirming = key.id;
      return;
    }
    confirming = "";
    try {
      await api.revokeApiKey(url(), key.id);
      await reload();
      toast.success("Key revoked.");
    } catch (cause) {
      toast.error(String(cause));
    }
  }

  const fmt = (iso: string) =>
    new Date(iso).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
</script>

<SettingsCard
  title="API keys"
  description="Keys the SDK generator uses to read your schema. A key reads collections only — never records, settings or writes."
>
  {#if created}
    <div class="bg-primary/5 px-5 py-4">
      <p class="text-[12px] font-medium">Copy this key now. It is not shown again.</p>
      <div class="mt-2 flex items-center gap-2 rounded-field border bg-base-100 px-3 py-2">
        <code class="min-w-0 flex-1 truncate font-mono text-[11px]">{created.key}</code>
        <Button size="sm" variant="ghost" onclick={copy}>
          <Copy size={13} /> {copied ? "Copied" : "Copy"}
        </Button>
      </div>
    </div>
  {/if}

  {#if loading}
    <div class="flex items-center gap-2 px-5 py-5 text-[12px] text-muted-2">
      <Loader size={13} class="animate-spin" /> Loading keys…
    </div>
  {:else if keys.length === 0}
    <div class="px-5 py-6 text-[12px] text-muted-2">
      No keys yet. Create one to point the SDK generator at this server.
    </div>
  {:else}
    {#each keys as key (key.id)}
      <div class="flex items-center gap-3 px-5 py-3">
        <span
          class="flex size-8 shrink-0 items-center justify-center rounded-box bg-base-300 text-muted"
        >
          <KeyRound size={15} />
        </span>
        <div class="min-w-0 flex-1">
          <p class="truncate font-mono text-[12px]">{key.id}</p>
          <p class="mt-0.5 text-[11px] text-muted-2">
            Created {fmt(key.created)} · {key.expiresAt
              ? `expires ${fmt(key.expiresAt)}`
              : "never expires"}
          </p>
        </div>
        {#if key.revoked}
          <Badge>revoked</Badge>
        {:else}
          <Badge variant="primary">active</Badge>
          <Button size="sm" variant="ghost" onclick={() => revoke(key)}>
            <Trash2 size={13} />
            {confirming === key.id ? "Confirm" : "Revoke"}
          </Button>
        {/if}
      </div>
    {/each}
  {/if}

  <div class="flex items-end gap-2 px-5 py-3.5">
    <label class="min-w-0 flex-1">
      <span class="mb-1 block text-[11px] text-muted-2">
        Expires after (days) — leave empty for never
      </span>
      <Input bind:value={expires} inputmode="numeric" placeholder="Never" mono />
    </label>
    <Button onclick={create} disabled={creating}>
      {#if creating}
        <Loader size={13} class="animate-spin" />
      {:else}
        <Plus size={13} />
      {/if}
      Create key
    </Button>
  </div>
</SettingsCard>