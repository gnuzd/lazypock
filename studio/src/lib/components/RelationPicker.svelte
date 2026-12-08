<script lang="ts">
  import { api, type Field } from "$lib/api";
  import Dropdown, { type Option } from "$lib/components/ui/Dropdown.svelte";
  import { app } from "$lib/state.svelte";
  import { debounce } from "$lib/utils/debounce";

  /**
   * A relation as a searchable dropdown. Rows come a page at a time from the
   * target collection; the label is whichever column the field names, else its id.
   */
  let {
    field,
    value = null,
    onchange,
    invalid = false,
  }: {
    field: Field;
    /** A record id, or the ids of a multi relation. */
    value?: string | string[] | null;
    onchange?: (value: string | string[] | null) => void;
    invalid?: boolean;
  } = $props();

  const PER_PAGE = 25;
  const target = $derived(String(field.options.collectionName ?? ""));
  const display = $derived(
    typeof field.options.displayField === "string" ? field.options.displayField : "",
  );
  const multiple = $derived(Number(field.options.maxSelect ?? 1) > 1);

  let options = $state<Option<string>[]>([]);
  let query = $state("");
  let loading = $state(false);
  let done = $state(false);
  let page = $state(0);
  let seq = 0;

  const selected = $derived(Array.isArray(value) ? value : value ? [value] : []);

  async function load(more: boolean) {
    const url = app.project?.url;
    if (!url || !target) return;
    if (more && (loading || done)) return;
    const at = more ? page + 1 : 1;
    const mine = ++seq;
    loading = true;
    try {
      const term = query.trim().replace(/[\\']/g, "\\$&");
      const filter = term
        ? [display, "id"]
            .filter(Boolean)
            .map((name) => `${name} ~ '${term}'`)
            .join(" || ")
        : "";
      const reply = await api.listRecords(url, target, { filter, page: at, perPage: PER_PAGE });
      if (mine !== seq) return;
      const rows = reply.items.map((row) => ({
        value: String(row.id),
        label: display && row[display] != null ? String(row[display]) : String(row.id),
        description: display ? String(row.id) : undefined,
      }));
      options = more ? [...options, ...rows] : rows;
      page = at;
      done = rows.length < PER_PAGE;
    } finally {
      if (mine === seq) loading = false;
    }
  }

  /** A letter is not a query: wait for a pause before asking the server. */
  const settle = debounce((text: string) => {
    query = text;
    void load(false);
  }, 250);

  /** Name the ids already chosen, so an existing record does not show raw ids. */
  $effect(() => {
    const url = app.project?.url;
    const known = selected.filter((id) => !options.some((option) => option.value === id));
    if (!url || !target) return;
    for (const id of known) {
      api
        .getRecord(url, target, id)
        .then((row) => {
          const label = display && row[display] != null ? String(row[display]) : id;
          options = [...options, { value: id, label, description: display ? id : undefined }];
        })
        .catch(() => {
          // The row is gone; the id stays readable and saving reports it.
        });
    }
  });
</script>

<Dropdown
  {options}
  value={multiple ? ((value as string[] | null) ?? []) : (value as string | null)}
  {multiple}
  searchable
  aria-label={field.name}
  placeholder={multiple ? "Add records…" : "Pick a record…"}
  emptyText={loading ? "Loading…" : "No records"}
  {invalid}
  onchange={(next) => onchange?.(next)}
  onopen={() => void load(false)}
  onsearch={(text) => settle(text)}
  onend={() => void load(true)}
  {loading}
/>
