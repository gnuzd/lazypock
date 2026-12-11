<script lang="ts">
  import { onMount } from "svelte";
  import { fly, slide } from "svelte/transition";
  import { api, type StorageSetting } from "$lib/api";
  import Button from "$lib/components/ui/Button.svelte";
  import Input from "$lib/components/ui/Input.svelte";
  import SettingsCard from "$lib/components/SettingsCard.svelte";
  import SettingRow from "$lib/components/SettingRow.svelte";
  import Switch from "$lib/components/ui/Switch.svelte";
  import { app } from "$lib/state.svelte";
  import { toast } from "$lib/utils/toast.svelte";

  const url = () => app.project?.url ?? "";

  let form = $state<StorageSetting | null>(null);
  let secret = $state("");
  /** Presigning is seconds; kept as text so an empty field means off. */
  let presign = $state("");
  let saving = $state(false);
  let testing = $state(false);
  let result = $state<{ ok: boolean; error: string } | null>(null);

  function load(setting: StorageSetting) {
    form = { ...setting, secretAccessKey: "" };
    secret = "";
    presign = setting.presignTtl ? String(setting.presignTtl) : "";
  }

  onMount(async () => {
    try {
      load(await api.storage(url()));
    } catch (cause) {
      toast.error(String(cause));
    }
  });

  /** The setting to send: the edited form, with the secret and ttl read back in. */
  function payload(): StorageSetting | null {
    if (!form) return null;
    const ttl = presign.trim() === "" ? 0 : Number(presign);
    if (!Number.isInteger(ttl) || ttl < 0) {
      toast.error(
        "Presign expiry is a whole number of seconds; leave it empty to turn it off.",
      );
      return null;
    }
    return { ...form, secretAccessKey: secret, presignTtl: ttl };
  }

  async function save() {
    const setting = payload();
    if (!setting) return;
    saving = true;
    try {
      load(await api.saveStorage(url(), setting));
      result = null;
      toast.success("Storage settings saved.");
    } catch (cause) {
      toast.error(String(cause));
    } finally {
      saving = false;
    }
  }

  async function test() {
    const setting = payload();
    if (!setting) return;
    testing = true;
    result = null;
    try {
      const error = await api.testStorage(url(), setting);
      result = { ok: error === null, error: error ?? "" };
    } catch (cause) {
      result = { ok: false, error: String(cause) };
    } finally {
      testing = false;
    }
  }

  const BACKENDS = [
    { id: "local", name: "Local disk" },
    { id: "s3", name: "S3 bucket" },
  ] as const;

  const label = "mb-1 block text-[11px] text-muted-2";
</script>

<SettingsCard
  title="Storage"
  description="Where uploaded files live: this server's disk, or an S3-compatible bucket."
>
  {#snippet footer()}
    <div class="flex items-center gap-2">
      <Button
        variant="outline"
        disabled={testing || !form}
        onclick={() => void test()}
      >
        {testing ? "Testing…" : "Test connection"}
      </Button>
      <Button disabled={saving || !form} onclick={() => void save()}>
        {saving ? "Saving…" : "Save changes"}
      </Button>
    </div>
  {/snippet}

  {#if form}
    <SettingRow label="Backend">
      <div class="flex justify-end">
        <div class="inline-flex rounded-field border p-0.5">
          {#each BACKENDS as backend (backend.id)}
            <button
              type="button"
              class="rounded-[6px] px-2.5 py-1 text-[12px] transition-colors {form.backend ===
              backend.id
                ? 'bg-base-300 text-base-content'
                : 'text-muted-2 hover:text-base-content'}"
              onclick={() => {
                if (!form) return;
                form.backend = backend.id;
                result = null;
              }}
            >
              {backend.name}
            </button>
          {/each}
        </div>
      </div>
    </SettingRow>

    {#key form.backend}
      <div transition:slide={{ duration: 180 }}>
        {#if form.backend === "local"}
          <div class="grid gap-3 px-5 py-4">
            <label class="min-w-0">
              <span class={label}>Directory</span>
              <Input
                bind:value={form.dir}
                placeholder="files/ — the server's default"
              />
              <span class="mt-1 block text-[11px] text-muted-2">
                Files already stored elsewhere are not moved when this changes.
              </span>
            </label>
          </div>
        {:else}
          <div class="grid gap-3 px-5 py-4 sm:grid-cols-2">
            <label class="min-w-0">
              <span class={label}>Endpoint *</span>
              <Input
                bind:value={form.endpoint}
                placeholder="https://s3.example.com"
              />
            </label>
            <label class="min-w-0">
              <span class={label}>Region</span>
              <Input bind:value={form.region} placeholder="us-east-1" />
            </label>
            <label class="min-w-0">
              <span class={label}>Bucket *</span>
              <Input bind:value={form.bucket} placeholder="lazypock" />
            </label>
            <label class="min-w-0">
              <span class={label}>Prefix</span>
              <Input
                bind:value={form.prefix}
                placeholder="uploads/ — the bucket root"
              />
            </label>
            <label class="min-w-0">
              <span class={label}>Access key ID</span>
              <Input bind:value={form.accessKeyId} autocomplete="off" />
            </label>
            <label class="min-w-0">
              <span class={label}>Secret access key</span>
              <Input
                bind:value={secret}
                type="password"
                autocomplete="new-password"
                placeholder={form.hasSecret
                  ? "Stored — leave empty to keep"
                  : ""}
              />
            </label>
            <label class="min-w-0">
              <span class={label}>Public base URL</span>
              <Input
                bind:value={form.publicBaseUrl}
                placeholder="https://files.example.com"
              />
              <span class="mt-1 block text-[11px] text-muted-2">
                Reads are sent here instead of being served by this server.
                Empty means a presigned URL.
              </span>
            </label>
            <label class="min-w-0">
              <span class={label}>Presign expiry (seconds)</span>
              <Input
                bind:value={presign}
                inputmode="numeric"
                placeholder="900 — empty turns it off"
              />
              <span class="mt-1 block text-[11px] text-muted-2">
                How long a presigned read stays valid, up to seven days.
              </span>
            </label>
          </div>
          <div class="px-5 py-2">
            <Switch bind:checked={form.forcePathStyle}>
              <span class="text-[13px]">
                Path-style requests <span class="text-muted-2"
                  >(MinIO and R2 want this)</span
                >
              </span>
            </Switch>
          </div>
        {/if}
      </div>
    {/key}

    {#if result}
      <div class="px-5 py-3" in:fly={{ y: 4, duration: 140 }}>
        {#if result.ok}
          <p
            class="rounded-md bg-success/10 px-3 py-2 text-[12px] text-success"
          >
            Wrote, read back and removed a probe object. The settings work.
          </p>
        {:else}
          <p
            class="rounded-md bg-error/10 px-3 py-2 text-[12px] break-words text-error"
          >
            {result.error}
          </p>
        {/if}
      </div>
    {/if}
  {:else}
    <div class="px-5 py-5 text-[12px] text-muted-2">
      Loading storage settings…
    </div>
  {/if}
</SettingsCard>

