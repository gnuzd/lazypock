<script lang="ts">
  import { HighlightStyle, syntaxHighlighting } from "@codemirror/language";
  import { PostgreSQL, sql } from "@codemirror/lang-sql";
  import { javascript } from "@codemirror/lang-javascript";
  import { Compartment } from "@codemirror/state";
  import { EditorView, basicSetup } from "codemirror";
  import { tags } from "@lezer/highlight";
  import { onMount } from "svelte";

  let {
    value = $bindable(""),
    language = "javascript",
    schema = null,
  }: {
    value?: string;
    /** `sql` adds Postgres keywords and completion from `schema`. */
    language?: "javascript" | "sql";
    /** Table name → column names, the SQL editor's completion. */
    schema?: Record<string, string[]> | null;
  } = $props();

  /* The palette lives on `:root`, so the editor follows the OS with the rest of the
     app. `--color-muted` is `@theme inline` and never emitted, hence the mixes. */
  const MUTED = "color-mix(in oklab, var(--base-content) 62%, transparent)";
  const MUTED_2 = "color-mix(in oklab, var(--base-content) 42%, transparent)";
  const SELECTION = "color-mix(in oklab, var(--primary) 28%, transparent)";

  const theme = EditorView.theme(
    {
      "&": { color: "var(--base-content)", backgroundColor: "transparent", height: "100%" },
      ".cm-scroller": {
        fontFamily: "var(--font-mono)",
        fontSize: "12.5px",
        lineHeight: "1.65",
      },
      ".cm-content": { padding: "12px 0", caretColor: "var(--base-content)" },
      ".cm-gutters": { backgroundColor: "transparent", color: MUTED_2, border: "none" },
      ".cm-activeLine": {
        backgroundColor: "color-mix(in oklab, var(--base-content) 4%, transparent)",
      },
      ".cm-activeLineGutter": { backgroundColor: "transparent", color: MUTED },
      ".cm-selectionBackground, .cm-content ::selection": { backgroundColor: SELECTION },
      "&.cm-focused .cm-selectionBackground": { backgroundColor: SELECTION },
      ".cm-cursor, .cm-dropCursor": { borderLeftColor: "var(--base-content)" },
      ".cm-panels": { backgroundColor: "var(--base-200)", color: "var(--base-content)" },
      ".cm-tooltip": { backgroundColor: "var(--base-100)", border: "1px solid var(--base-300)" },
      ".cm-tooltip-autocomplete > ul > li[aria-selected]": {
        backgroundColor: "var(--primary)",
        color: "var(--primary-content)",
      },
    },
    { dark: window.matchMedia("(prefers-color-scheme: dark)").matches },
  );

  const highlight = HighlightStyle.define([
    { tag: [tags.keyword, tags.operatorKeyword, tags.modifier], color: "var(--info)" },
    { tag: [tags.function(tags.variableName), tags.labelName], color: "var(--primary)" },
    { tag: [tags.typeName, tags.className, tags.namespace], color: "var(--warning)" },
    {
      tag: [tags.number, tags.bool, tags.null, tags.atom, tags.constant(tags.name)],
      color: "var(--warning)",
    },
    { tag: [tags.string, tags.special(tags.string), tags.regexp], color: "var(--success)" },
    {
      tag: [tags.comment, tags.lineComment, tags.blockComment, tags.docComment],
      color: MUTED_2,
      fontStyle: "italic",
    },
    { tag: [tags.punctuation, tags.bracket, tags.separator], color: MUTED },
    { tag: tags.propertyName, color: "var(--base-content)" },
    { tag: tags.invalid, color: "var(--error)" },
  ]);

  let host: HTMLDivElement;
  let view: EditorView | undefined;
  const languageConf = new Compartment();

  /* The schema can arrive after the editor is mounted, so the language is
     reconfigured rather than fixed at construction. */
  const languageExtension = () =>
    language === "sql"
      ? sql({ dialect: PostgreSQL, schema: schema ?? undefined, upperCaseKeywords: true })
      : javascript({ typescript: true });

  onMount(() => {
    view = new EditorView({
      parent: host,
      doc: value,
      extensions: [
        basicSetup,
        languageConf.of(languageExtension()),
        theme,
        syntaxHighlighting(highlight),
        EditorView.lineWrapping,
        EditorView.updateListener.of((update) => {
          if (update.docChanged) value = update.state.doc.toString();
        }),
      ],
    });
    return () => view?.destroy();
  });

  // A reload can replace the text while the editor is open.
  $effect(() => {
    const text = value;
    if (!view || text === view.state.doc.toString()) return;
    view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: text } });
  });

  // The schema is loaded when the pane opens, after the editor exists.
  $effect(() => {
    if (!view) return;
    view.dispatch({ effects: languageConf.reconfigure(languageExtension()) });
  });
</script>

<div
  bind:this={host}
  class="h-full min-h-0 overflow-hidden [&_.cm-editor]:h-full [&_.cm-editor.cm-focused]:outline-none [&_.cm-scroller]:overflow-auto"
></div>
