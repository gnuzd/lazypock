<script lang="ts">
  import { FlaskConical, Loader, Rocket } from "@lucide/svelte";
  import { onMount } from "svelte";
  import { transform } from "sucrase";
  import { api, type HookTest, type HooksSetting } from "$lib/api";
  import CodeEditor from "$lib/components/CodeEditor.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import Dropdown from "$lib/components/ui/Dropdown.svelte";
  import Input from "$lib/components/ui/Input.svelte";
  import Switch from "$lib/components/ui/Switch.svelte";
  import { app } from "$lib/state.svelte";
  import { toast } from "$lib/utils/toast.svelte";

  /** The file the editor opens with. Deploy strips the types and keeps the functions. */
  const STARTER = `type Record = { [key: string]: unknown };

type Event = {
  event: "record.create" | "record.update" | "record.delete";
  collection: string;
  record: Record;
  auth: { id: string; email: string; collectionName: string; claims: Record };
};

// Runs on the server, inside the write, before it lands. Return a record to store
// that one instead, return nothing to keep the record as it came in, and throw to
// refuse the write. A delete hands you the id: there is nothing to return.

export function onRecordCreate(event: Event): Record | void {
  return event.record;
}

export function onRecordUpdate(event: Event): Record | void {
  return event.record;
}

export function onRecordDelete(event: Event): void {}
`;

  const EVENTS = [
    { value: "record.create", label: "onRecordCreate" },
    { value: "record.update", label: "onRecordUpdate" },
    { value: "record.delete", label: "onRecordDelete" },
  ];

  let source = $state("");
  let enabled = $state(false);
  /** What the server holds, or null until the first load answers. */
  let deployed = $state<HooksSetting | null>(null);
  /** The first read has answered, so a hint about `deployed` is no longer a guess. */
  let ready = $state(false);

  let picked = $state<string | null>("record.create");
  let collection = $state("posts");
  let sample = $state('{\n  "title": "Hello"\n}');
  let panel = $state<HookTest | null>(null);
  let output = $state("");
  /** The last run threw: the panel paints it as an error. */
  let failed = $state(false);
  let running = $state(false);
  let saving = $state(false);

  const event = $derived(picked ?? "record.create");
  /* Nothing deployed at all also counts as pending: the server has no program. */
  const pending = $derived(
    ready && (!deployed?.source || deployed.source !== source || deployed.enabled !== enabled),
  );

  onMount(async () => {
    try {
      const hooks = await api.hooks(app.project!.url);
      // A deploy that already landed knows better than this slower read.
      if (!deployed) {
        deployed = hooks;
        source = hooks.source || STARTER;
        enabled = hooks.enabled;
      }
    } catch (cause) {
      // The editor still works offline of the read: say why, do not lock the form.
      if (!deployed) source = STARTER;
      toast.error(String(cause));
    } finally {
      ready = true;
    }
  });

  /** Sucrase drops the types and writes the functions onto `exports`, which is the
      CommonJS surface the server's sandbox hands the program. */
  function compile(code: string) {
    return transform(code, { transforms: ["typescript", "imports"] }).code;
  }

  /** Runs the editor's text once — deployed or not — against a sample record. */
  async function run() {
    running = true;
    panel = null;
    output = "";
    failed = false;
    try {
      const result = await api.testHook(app.project!.url, compile(source), event, collection, sample);
      panel = result;
      if (!result.handled) {
        output = `${event} ran nothing: this program has no ${EVENTS.find((entry) => entry.value === event)?.label}.`;
      } else if (!result.recordJson) {
        output = "The hook returned nothing, so the write would go through unchanged.";
      } else {
        output = JSON.stringify(JSON.parse(result.recordJson), null, 2);
      }
    } catch (cause) {
      failed = true;
      output = String(cause);
    } finally {
      running = false;
    }
  }

  async function deploy() {
    saving = true;
    try {
      deployed = await api.saveHooks(app.project!.url, { source, compiled: compile(source), enabled });
      toast.success(
        enabled ? "Hooks deployed: the next write runs them." : "Hooks saved, disabled.",
      );
    } catch (cause) {
      toast.error(String(cause));
    } finally {
      saving = false;
    }
  }
</script>

<section class="flex h-full flex-col">
  <header class="flex items-center gap-3 border-b px-6 py-4">
    <div class="min-w-0">
      <h1 class="text-[15px] font-semibold tracking-tight">Event hooks</h1>
      <p class="mt-0.5 text-[12px] text-muted">
        One program the server runs inside every create, update and delete.
      </p>
    </div>
    <div class="ml-auto flex items-center gap-3">
      {#if pending}
        <span class="text-[11px] text-muted-2">Unpublished changes</span>
      {/if}
      <span class="flex items-center gap-2 text-[12px] text-muted">
        Enabled
        <Switch bind:checked={enabled} label="Run the hooks on every write" />
      </span>
      <Button variant="outline" size="sm" onclick={() => void run()} disabled={running}>
        {#if running}
          <Loader size={13} class="animate-spin" />
        {:else}
          <FlaskConical size={13} />
        {/if}
        Test
      </Button>
      <Button size="sm" onclick={() => void deploy()} disabled={saving}>
        {#if saving}
          <Loader size={13} class="animate-spin" />
        {:else}
          <Rocket size={13} />
        {/if}
        Deploy
      </Button>
    </div>
  </header>

  <div class="grid min-h-0 flex-1 grid-rows-[minmax(0,1fr)_auto]">
    <div class="min-h-0 overflow-hidden">
      <CodeEditor bind:value={source} />
    </div>

    <div class="flex max-h-[280px] min-h-0 flex-col border-t bg-base-200">
      <div class="flex items-center gap-2 px-6 py-2.5">
        <Dropdown bind:value={picked} options={EVENTS} size="sm" clearable={false} class="w-44" />
        <Input bind:value={collection} placeholder="collection" class="h-7 w-40" aria-label="Collection" />
        <span class="ml-auto text-[11px] text-muted-2">
          Runs against this record and writes nothing.
        </span>
      </div>

      <div class="grid min-h-0 gap-2 px-6 pb-3 sm:grid-cols-2">
        <textarea
          bind:value={sample}
          rows="4"
          spellcheck="false"
          aria-label="Sample record"
          class="min-h-0 resize-y rounded-field border bg-base-100 px-2.5 py-2 font-mono text-[12px] leading-5 text-base-content transition-colors placeholder:text-muted-2 hover:border-base-content/25 focus:border-primary focus:outline-none"
        ></textarea>

        <div class="min-h-[76px] overflow-auto rounded-field border bg-base-100 px-2.5 py-2">
          {#if !panel && !output}
            <p class="text-[12px] text-muted-2">Run a hook to see what it does.</p>
          {:else}
            {#if panel?.logs.length}
              {#each panel.logs as line}
                <p class="font-mono text-[12px] whitespace-pre-wrap text-muted">{line}</p>
              {/each}
            {/if}
            <pre
              class="font-mono text-[12px] whitespace-pre-wrap {failed
                ? 'text-error'
                : panel?.handled
                  ? 'text-base-content'
                  : 'text-muted-2'}">{output}</pre>
          {/if}
        </div>
      </div>
    </div>
  </div>
</section>
