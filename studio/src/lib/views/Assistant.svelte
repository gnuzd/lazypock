<script lang="ts">
  import { onMount } from "svelte";
  import {
    Check,
    Loader,
    Send,
    Settings2,
    Sparkles,
    Trash2,
  } from "@lucide/svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import Input from "$lib/components/ui/Input.svelte";
  import { app } from "$lib/state.svelte";
  import { chat } from "$lib/ai/chat.svelte";
  import { toHtml } from "$lib/utils/markdown";
  import { toast } from "$lib/utils/toast.svelte";

  const SUGGESTIONS = [
    "Build a social app: users, posts, comments and likes, with owner-only edits.",
    "Set up an online shop: products, carts, orders and customer accounts.",
    "Configure SMTP and the allowed browser origins for this server.",
  ];

  let scroller: HTMLDivElement | undefined = $state();
  let input: HTMLTextAreaElement | undefined = $state();
  let draft = $state("");
  let settingsOpen = $state(false);
  let saving = $state(false);

  // The form's drafts. The key is write-only: an empty box keeps the stored one.
  let baseUrl = $state("");
  let model = $state("");
  let apiKey = $state("");
  let headers = $state("");

  const configured = $derived(
    Boolean(chat.config?.baseUrl && chat.config?.model),
  );

  onMount(async () => {
    if (!chat.loaded) await chat.load();
    baseUrl = chat.config?.baseUrl ?? "";
    model = chat.config?.model ?? "";
    headers = chat.config?.headers ?? "";
    settingsOpen = !configured;
    input?.focus();
  });

  // New output grows the list; keep the newest line in view.
  $effect(() => {
    if (chat.messages.length === 0) return;
    void chat.stream.length;
    void chat.reasoning.length;
    scroller?.scrollTo({ top: scroller.scrollHeight, behavior: "smooth" });
  });

  async function saveSettings() {
    saving = true;
    try {
      await chat.save(baseUrl, model, apiKey, headers);
      apiKey = "";
      settingsOpen = false;
      toast.success("Assistant provider saved.");
    } catch (cause) {
      toast.error(String(cause));
    } finally {
      saving = false;
    }
  }

  function submit() {
    const text = draft.trim();
    if (!text || chat.running) return;
    draft = "";
    void chat.send(text);
  }

  function keydown(event: KeyboardEvent) {
    if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      submit();
    }
  }

  /** True once the tool call has a result in the conversation. */
  function answered(id: string) {
    return chat.messages.some(
      (message) => message.role === "tool" && message.tool_call_id === id,
    );
  }

  /** A chip reads `create collection · rooms`: what ran and on what. */
  function label(call: { function: { name: string; arguments: string } }) {
    const name = call.function.name.replaceAll("_", " ");
    let args: Record<string, unknown> = {};
    try {
      args = JSON.parse(call.function.arguments) as Record<string, unknown>;
    } catch {
      return name;
    }
    const subject = args.name ?? args.collection ?? args.question;
    return subject ? `${name} · ${String(subject)}` : name;
  }
</script>

<section class="flex h-full flex-col">
  <header class="flex items-center gap-3 border-b px-6 py-4">
    <div class="min-w-0">
      <h1 class="text-[15px] font-semibold tracking-tight">Assistant</h1>
      <p class="mt-0.5 text-[12px] text-muted">
        Describe the product; the assistant designs collections, rules and server
        settings, and applies them here.
      </p>
    </div>
    <div class="ml-auto flex items-center gap-1.5">
      {#if chat.config?.model}
        <span
          class="hidden max-w-[180px] truncate rounded-field bg-base-200 px-2 py-1 font-mono text-[11px] text-muted sm:block"
          title={chat.config.model}>{chat.config.model}</span
        >
      {/if}
      {#if chat.messages.length > 0}
        <Button variant="ghost" size="sm" onclick={() => chat.clear()}>
          <Trash2 size={13} />
          Clear
        </Button>
      {/if}
      <Button
        variant="ghost"
        size="sm"
        aria-expanded={settingsOpen}
        onclick={() => (settingsOpen = !settingsOpen)}
      >
        <Settings2 size={14} />
        Provider
      </Button>
    </div>
  </header>

  {#if settingsOpen}
    <div class="border-b bg-base-200/40 px-6 py-4">
      <p class="text-[12px] text-muted">
        Any OpenAI-compatible endpoint works: OpenAI, OpenRouter, Groq, or a local
        gateway. Requests go from this app to the base URL you set; the key is stored
        on this Mac and never shown again.
      </p>
      <div class="mt-3 grid gap-3 sm:grid-cols-2">
        <label class="block">
          <span class="mb-1 block text-[12px] text-base-content">Base URL</span>
          <Input
            mono
            placeholder="https://api.openai.com/v1"
            bind:value={baseUrl}
          />
        </label>
        <label class="block">
          <span class="mb-1 block text-[12px] text-base-content">Model</span>
          <Input mono placeholder="gpt-4.1-mini" bind:value={model} />
        </label>
        <label class="block">
          <span class="mb-1 block text-[12px] text-base-content">API key</span>
          <Input
            type="password"
            mono
            placeholder={chat.config?.hasKey
              ? "Stored — leave blank to keep"
              : "sk-…"}
            bind:value={apiKey}
          />
        </label>
        <label class="block">
          <span class="mb-1 block text-[12px] text-base-content">
            Extra headers (JSON, optional)
          </span>
          <Input
            mono
            placeholder={'{"HTTP-Referer": "https://studio.lazypock.dev"}'}
            bind:value={headers}
          />
        </label>
      </div>
      <div class="mt-3 flex justify-end gap-2">
        <Button
          variant="outline"
          size="sm"
          onclick={() => (settingsOpen = false)}
        >
          Cancel
        </Button>
        <Button size="sm" disabled={saving || !baseUrl.trim() || !model.trim()} onclick={saveSettings}>
          {#if saving}<Loader size={13} class="animate-spin" />{/if}
          Save provider
        </Button>
      </div>
    </div>
  {/if}

  <div bind:this={scroller} class="min-h-0 flex-1 overflow-y-auto px-6 py-5">
    {#if !configured && !settingsOpen}
      <div class="grid h-full place-items-center text-center">
        <div>
          <p class="text-[13px] font-medium">Connect a provider first</p>
          <p class="mt-0.5 text-[12px] text-muted">
            The assistant needs a chat endpoint and a model.
          </p>
          <Button class="mt-3" size="sm" onclick={() => (settingsOpen = true)}>
            Open provider settings
          </Button>
        </div>
      </div>
    {:else if chat.messages.length === 0}
      <div class="mx-auto flex h-full max-w-[620px] flex-col justify-center">
        <div
          class="grid size-9 place-items-center rounded-box bg-primary/15 text-primary"
        >
          <Sparkles size={18} />
        </div>
        <h2 class="mt-3 text-[15px] font-semibold">What are you building?</h2>
        <p class="mt-1 text-[12px] leading-5 text-muted">
          The assistant creates collections and rules, seeds records, and configures
          mail, CORS, OAuth2, storage, hooks and cron. It asks before deleting
          anything.
        </p>
        <div class="mt-4 flex flex-col gap-1.5">
          {#each SUGGESTIONS as suggestion (suggestion)}
            <Button
              variant="outline"
              class="h-auto justify-start px-3 py-2 text-left text-[12px] whitespace-normal"
              onclick={() => {
                draft = suggestion;
                input?.focus();
              }}
            >
              {suggestion}
            </Button>
          {/each}
        </div>
      </div>
    {:else}
      <div class="mx-auto flex max-w-[720px] flex-col gap-4">
        {#each chat.messages as message, index (index)}
          {#if message.role === "user"}
            <div class="flex justify-end">
              <p
                class="max-w-[80%] rounded-box bg-base-200 px-3.5 py-2 text-[13px] whitespace-pre-wrap"
              >
                {message.content}
              </p>
            </div>
          {:else if message.role === "assistant"}
            {#if message.reasoning}
              <details class="rounded-field bg-base-200/60 px-3 py-2" open>
                <summary
                  class="cursor-pointer list-none text-[11px] font-medium text-muted select-none"
                >
                  Reasoning
                </summary>
                <p
                  class="mt-1 max-h-64 overflow-y-auto text-[12px] leading-5 whitespace-pre-wrap text-muted"
                >
                  {message.reasoning}
                </p>
              </details>
            {/if}
            {#if message.content}
              <div
                class="markdown max-w-none text-[13px] leading-6 text-base-content"
              >
                {@html toHtml(message.content, app.apiBase)}
              </div>
            {/if}
            {#if message.tool_calls?.length}
              <div class="flex flex-wrap gap-1.5">
                {#each message.tool_calls as call (call.id)}
                  <span
                    class="inline-flex max-w-[320px] items-center gap-1 rounded-field bg-base-200 px-2 py-1 font-mono text-[11px] text-muted"
                  >
                    {#if answered(call.id)}
                      <Check size={12} class="shrink-0 text-success" />
                    {:else}
                      <Loader size={12} class="shrink-0 animate-spin" />
                    {/if}
                    <span class="truncate">{label(call)}</span>
                  </span>
                {/each}
              </div>
            {/if}
          {/if}
        {/each}

        {#if chat.running}
          {#if chat.reasoning}
            <details class="rounded-field bg-base-200/60 px-3 py-2" open>
              <summary
                class="cursor-pointer list-none text-[11px] font-medium text-muted select-none"
              >
                Reasoning
              </summary>
              <p class="mt-1 max-h-64 overflow-y-auto text-[12px] leading-5 whitespace-pre-wrap text-muted">
                {chat.reasoning}
              </p>
            </details>
          {/if}
          {#if chat.stream}
            <div
              class="markdown max-w-none text-[13px] leading-6 text-base-content"
            >
              {@html toHtml(chat.stream, app.apiBase)}
            </div>
          {/if}
          {#if !chat.stream}
            <div class="flex items-center gap-2 text-[12px] text-muted">
              <Loader size={13} class="animate-spin" />
              {chat.status || "Thinking…"}
            </div>
          {/if}
        {/if}
        {#if chat.choice}
          {#if chat.choice.picked}
            <!-- Answered: keep the question readable, folded away. -->
            <details class="rounded-box border bg-base-200/60 px-3 py-2">
              <summary
                class="cursor-pointer list-none text-[12px] text-muted select-none"
              >
                {chat.choice.question}
                <span class="text-success">→ {chat.choice.picked}</span>
              </summary>
              <ul class="mt-1.5 flex flex-col gap-1">
                {#each chat.choice.options as option (option.label)}
                  <li
                    class="text-[11px]"
                    class:text-base-content={option.label === chat.choice.picked}
                    class:text-muted={option.label !== chat.choice.picked}
                  >
                    {option.label}
                  </li>
                {/each}
              </ul>
            </details>
          {:else}
            <div class="rounded-box border bg-base-200/60 p-3">
              <p class="text-[12px] font-medium text-base-content">
                {chat.choice.question}
              </p>
              <div class="mt-2 flex flex-col gap-1.5">
                {#each chat.choice.options as option (option.label)}
                  <button
                    type="button"
                    class="rounded-field border bg-base-100 px-3 py-2 text-left transition-colors hover:border-primary"
                    onclick={() => chat.pick(option.label)}
                  >
                    <span class="block text-[12px] text-base-content"
                      >{option.label}</span
                    >
                    {#if option.detail}
                      <span class="mt-0.5 block text-[11px] text-muted"
                        >{option.detail}</span
                      >
                    {/if}
                  </button>
                {/each}
              </div>
            </div>
          {/if}
        {/if}
        {#if chat.error}
          <p class="rounded-field bg-error/10 px-3 py-2 text-[12px] text-error">
            {chat.error}
          </p>
        {/if}
      </div>
    {/if}
  </div>

  <footer class="border-t bg-base-200/40 px-6 py-3">
    <div class="mx-auto flex max-w-[720px] items-end gap-2">
      <textarea
        bind:this={input}
        bind:value={draft}
        onkeydown={keydown}
        rows="2"
        placeholder={configured
          ? "Describe the product, or ask what a collection should look like…"
          : "Set a provider, then describe the product…"}
        disabled={!configured || chat.running}
        class="max-h-40 min-h-[64px] flex-1 resize-none rounded-field border bg-base-100 px-3 py-2 text-[13px] text-base-content transition-colors placeholder:text-muted hover:border-base-content/25 focus:border-primary focus:outline-none disabled:opacity-50"
      ></textarea>
      <Button
        class="size-8 px-0"
        aria-label="Send"
        disabled={!configured || chat.running || !draft.trim()}
        onclick={submit}
      >
        <Send size={15} />
      </Button>
    </div>
    <p class="mx-auto mt-1.5 max-w-[720px] text-[11px] text-muted">
      Enter sends, Shift+Enter adds a line. Changes apply to this server immediately.
    </p>
  </footer>
</section>
