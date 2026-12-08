<script lang="ts">
  import { untrack } from "svelte";
  import { api, type Collection, type Field, type RecordRow } from "$lib/api";
  import { app } from "$lib/state.svelte";
  import { toast } from "$lib/utils/toast.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import Input from "$lib/components/ui/Input.svelte";
  import Dropdown from "$lib/components/ui/Dropdown.svelte";
  import MarkdownEditor from "$lib/components/MarkdownEditor.svelte";
  import RelationPicker from "$lib/components/RelationPicker.svelte";
  import FileField from "$lib/components/FileField.svelte";

  let {
    collection,
    record,
    onSaved,
    onClose,
  }: {
    collection: Collection;
    /** The record being edited, or null when creating one. */
    record: RecordRow | null;
    onSaved: () => void;
    onClose: () => void;
  } = $props();

  // The server owns system, password and autodate columns.
  const NOT_EDITABLE = new Set(["password", "autodate"]);
  const fields = $derived(
    collection.fields.filter(
      (field) => !field.system && !field.hidden && !NOT_EDITABLE.has(field.type),
    ),
  );

  const initial = untrack(() => record);

  /** Text-ish values, including JSON and geolocations as their source text. */
  let texts = $state<Record<string, string>>({});
  /** Bools live on their own, a checkbox binds to a boolean. */
  let flags = $state<Record<string, boolean>>({});
  /** A multi-select keeps its choices as a list, like its column. */
  let lists = $state<Record<string, string[]>>({});
  /** A problem with one field's value, shown under that field. */
  let problems = $state<Record<string, string>>({});
  let busy = $state(false);
  let confirming = $state(false);

  $effect(() => {
    // A list row can be minutes old; ask for it once more before editing.
    const url = app.project?.url;
    const id = initial?.id;
    if (!url || id === undefined) return;
    untrack(async () => {
      try {
        fill(await api.getRecord(url, collection.name, String(id)));
      } catch {
        // The row may be gone already; saving reports it.
      }
    });
  });

  fill(initial);

  /** The three draft maps, from one record. */
  function fill(row: RecordRow | null) {
    for (const field of fields) {
      const value = row?.[field.name];
      texts[field.name] =
        value === null || value === undefined
          ? ""
          : typeof value === "object"
            ? JSON.stringify(value, null, 2)
            : String(value);
      flags[field.name] = value === true;
      lists[field.name] = Array.isArray(value) ? value.map(String) : [];
    }
  }

  function allows(field: Field, key: string): boolean {
    const raw = field.options[key];
    return typeof raw === "number" ? raw > 1 : false;
  }

  function choices(field: Field): { value: string; label: string }[] {
    const raw = field.options.values;
    return Array.isArray(raw)
      ? raw.map((value) => ({ value: String(value), label: String(value) }))
      : [];
  }

  /** What `convert` returns for a value the server would take as absent. */
  const missing = (value: unknown) =>
    value === null || value === "" || (Array.isArray(value) && value.length === 0);

  function blank(value: string): boolean {
    return value.trim() === "";
  }

  /** One field's draft as the JSON the server validates. */
  function convert(field: Field): unknown {
    const name = field.name;
    if (field.type === "bool") return flags[name] ?? false;
    if ((field.type === "select" || field.type === "file") && allows(field, "maxSelect")) {
      // A file list holds names, which is what the column stores.
      return lists[name]?.length ? lists[name] : null;
    }
    const text = (texts[name] ?? "").trim();
    if (blank(text)) return null;
    switch (field.type) {
      case "number": {
        const value = Number(text);
        if (!Number.isFinite(value)) throw new Error("Enter a number.");
        return value;
      }
      case "json":
      case "geoPoint":
        try {
          return JSON.parse(text);
        } catch {
          throw new Error("Enter valid JSON.");
        }
      case "relation":
        return allows(field, "maxSelect")
          ? lists[name]?.length
            ? lists[name]
            : null
          : text;
      default:
        return text;
    }
  }

  $effect(() => {
    // Read every draft value so any edit runs this; untrack keeps `problems` out.
    for (const field of fields) void [texts[field.name], flags[field.name], lists[field.name]];
    untrack(clear);
  });

  /** The draft as the server's JSON, or the messages to show under the fields. */
  function build(): { body: RecordRow; problems: Record<string, string> } {
    const body: RecordRow = {};
    const problems: Record<string, string> = {};
    for (const field of fields) {
      try {
        body[field.name] = convert(field);
        if (field.required && missing(body[field.name])) {
          problems[field.name] = "This field is required.";
        }
      } catch (cause) {
        problems[field.name] = String(cause instanceof Error ? cause.message : cause);
      }
    }
    return { body, problems };
  }

  async function save() {
    const { body, problems: found } = build();
    problems = found;
    if (Object.keys(found).length > 0) return;

    const url = app.project?.url;
    if (!url || busy) return;

    busy = true;
    try {
      if (record) {
        await api.updateRecord(url, collection.name, String(record.id), body);
      } else {
        await api.createRecord(url, collection.name, body);
      }
      toast.success(`${collection.name} ${record ? "record saved" : "record created"}.`);
      onSaved();
      onClose();
    } catch (cause) {
      toast.error(String(cause));
    } finally {
      busy = false;
    }
  }

  function clear() {
    // An edit invalidates the messages from the last attempt.
    if (Object.keys(problems).length > 0) problems = {};
  }

  async function remove() {
    const url = app.project?.url;
    if (!record || !url || busy) return;
    busy = true;
    try {
      await api.deleteRecord(url, collection.name, String(record.id));
      toast.success("Record deleted.");
      onSaved();
      onClose();
    } catch (cause) {
      toast.error(String(cause));
    } finally {
      busy = false;
    }
  }
</script>

<div class="flex h-full flex-col">
  <div class="min-h-0 flex-1 overflow-y-auto px-5 py-4">
    <div class="flex flex-col gap-3">
      {#each fields as field (field.id || field.name)}
        <div class="flex flex-col gap-1">
          <span
            class="text-[11px] font-bold uppercase tracking-[0.04em] {problems[field.name]
              ? 'text-error'
              : 'text-muted'}"
          >
            {field.name}
            {#if field.required}<span class="text-primary">*</span>{/if}
          </span>

          {#if field.type === "bool"}
            <input
              type="checkbox"
              class="size-4 accent-primary {problems[field.name] ? 'accent-error' : ''}"
              bind:checked={flags[field.name]}
              aria-label={field.name}
            />
          {:else if field.type === "select"}
            {#if allows(field, "maxSelect")}
              <Dropdown
                multiple
                options={choices(field)}
                value={lists[field.name]}
                onchange={(value) => (lists[field.name] = Array.isArray(value) ? value : [])}
                placeholder="Select values…"
                aria-label={field.name}
                invalid={Boolean(problems[field.name])}
              />
            {:else}
              <Dropdown
                options={choices(field)}
                value={texts[field.name] || null}
                onchange={(value) => (texts[field.name] = typeof value === "string" ? value : "")}
                placeholder="Select…"
                aria-label={field.name}
                invalid={Boolean(problems[field.name])}
              />
            {/if}
          {:else if field.type === "editor"}
            <MarkdownEditor bind:value={texts[field.name]} label={field.name} />
          {:else if field.type === "json" || field.type === "geoPoint"}
            <textarea
              bind:value={texts[field.name]}
              rows={4}
              spellcheck="false"
              placeholder={field.type === "geoPoint"
                ? '{"type":"Point","coordinates":[13.4,52.5]}'
                : "{}"}
              class="w-full resize-y rounded-field border bg-base-100 px-2.5 py-1.5 font-mono text-[12px] text-base-content transition-colors placeholder:text-muted-2 hover:border-base-content/25 focus:border-primary focus:outline-none {problems[
                field.name
              ]
                ? 'border-error'
                : ''}"
            ></textarea>
          {:else if field.type === "file"}
            <FileField
              {field}
              values={allows(field, "maxSelect")
                ? (lists[field.name] ?? [])
                : texts[field.name]
                  ? [texts[field.name]]
                  : []}
              multiple={allows(field, "maxSelect")}
              onchange={(names) => {
                if (allows(field, "maxSelect")) lists[field.name] = names;
                else texts[field.name] = names[0] ?? "";
              }}
            />
          {:else if field.type === "relation"}
            <RelationPicker
              {field}
              value={allows(field, "maxSelect") ? lists[field.name] : texts[field.name] || null}
              onchange={(next) => {
                if (Array.isArray(next)) lists[field.name] = next;
                else texts[field.name] = next ?? "";
              }}
              invalid={Boolean(problems[field.name])}
            />
          {:else}
            <Input
              mono={field.type === "date" || field.type === "number"}
              type={field.type === "number"
                ? "number"
                : field.type === "email"
                  ? "email"
                  : field.type === "url"
                    ? "url"
                    : "text"}
              bind:value={texts[field.name]}
              placeholder={field.type === "date" ? "2026-01-31T09:00:00Z" : ""}
              spellcheck="false"
              autocomplete="off"
              class={problems[field.name] ? "border-error" : ""}
            />
          {/if}

          {#if typeof field.options.help === "string" && field.options.help !== ""}
            <span class="text-[11px] leading-4 text-muted-2">{field.options.help}</span>
          {/if}

          {#if problems[field.name]}
            <span class="text-[11px] leading-4 text-error">{problems[field.name]}</span>
          {/if}
        </div>
      {/each}

      {#if fields.length === 0}
        <p class="text-[12px] text-muted">This collection has no fields to fill in.</p>
      {/if}
    </div>
  </div>

  <footer class="flex shrink-0 items-center gap-2 border-t px-5 py-3">
    {#if record}
      <Button
        variant={confirming ? "danger" : "ghost"}
        disabled={busy}
        onclick={() => (confirming ? void remove() : (confirming = true))}
      >
        {confirming ? "Delete for good" : "Delete"}
      </Button>
    {/if}
    <span class="flex-1"></span>
    <Button variant="ghost" onclick={onClose}>Close</Button>
    <Button disabled={busy} onclick={() => void save()}>
      {busy ? "Saving…" : record ? "Save" : "Create record"}
    </Button>
  </footer>
</div>
