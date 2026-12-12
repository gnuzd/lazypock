/** The assistant's conversation and its provider settings, kept outside the view
 *  so switching rail sections does not throw the chat away. */

import { Channel } from "@tauri-apps/api/core";
import { api, type AiConfig, type AiDelta } from "$lib/api";
import { app } from "$lib/state.svelte";
import { SYSTEM, runTool, tools, type ToolCall, type Wire } from "./tools";

/** One request may need a few rounds of tool calls; this bounds a runaway loop. */
const MAX_STEPS = 12;
/** Older turns are dropped: the schema is read again by tools, not remembered. */
const KEEP = 40;

type Choice = {
  question: string;
  options: { label: string; detail?: string }[];
  /** Set once clicked; the card folds into a one-line record. */
  picked?: string;
};

type Reply = {
  choices?: {
    message?: {
      content?: string | null;
      reasoning_content?: string | null;
      tool_calls?: ToolCall[];
    };
  }[];
  error?: { message?: string };
};

class Chat {
  messages = $state<Wire[]>([]);
  running = $state(false);
  /** What the assistant is doing right now, under the composer. */
  status = $state("");
  /** The reply as it streams in, before it becomes a message. */
  stream = $state("");
  reasoning = $state("");
  /** The assistant's question with its options, waiting for a click. */
  choice = $state<Choice | null>(null);
  error = $state("");
  config = $state<AiConfig | null>(null);
  loaded = $state(false);
  private decide: ((picked: string) => void) | null = null;

  async load() {
    try {
      this.config = await api.aiConfig();
    } catch (cause) {
      this.error = String(cause);
    } finally {
      this.loaded = true;
    }
  }

  /** An empty key keeps the stored one, matching the form's promise. */
  async save(
    baseUrl: string,
    model: string,
    apiKey: string,
    headers: string,
  ) {
    this.config = await api.saveAiConfig(baseUrl, model, apiKey, headers);
  }

  clear() {
    this.messages = [];
    this.stream = "";
    this.reasoning = "";
    this.choice = null;
    this.error = "";
  }

  /** Answer the assistant's question; the loop resumes with the picked label. */
  pick(label: string) {
    if (!this.choice) return;
    this.choice.picked = label;
    this.decide?.(label);
    this.decide = null;
  }

  async send(text: string) {
    const config = this.config;
    if (!config || this.running) return;
    if (!config.baseUrl || !config.model) {
      this.error = "Set the provider's base URL and model first.";
      return;
    }
    const project = app.project;
    if (!project) return;

    this.running = true;
    this.error = "";
    this.messages.push({ role: "user", content: text });
    try {
      for (let step = 0; step < MAX_STEPS; step++) {
        this.status = step === 0 ? "Thinking…" : "Working…";
        this.stream = "";
        this.reasoning = "";
        const message = await this.complete(config);
        const calls = message.tool_calls ?? [];
        this.messages.push({
          role: "assistant",
          content: message.content ?? null,
          reasoning: message.reasoning_content ?? null,
          ...(calls.length ? { tool_calls: calls } : {}),
        });
        this.stream = "";
        this.reasoning = "";
        if (!calls.length) break;

        // Some providers repeat the same call inside one reply; run it once.
        const done = new Set<string>();
        for (const call of calls) {
          const name = call.function.name;
          this.status = `${name}…`;
          const key = `${name}:${call.function.arguments}`;
          if (done.has(key)) {
            this.messages.push({
              role: "tool",
              tool_call_id: call.id,
              name,
              content: JSON.stringify({ skipped: "this call already ran" }),
            });
            continue;
          }
          done.add(key);
          const result =
            name === "ask_options"
              ? await this.ask(call.function.arguments)
              : await runTool(call);
          this.messages.push({
            role: "tool",
            tool_call_id: call.id,
            name,
            content: result,
          });
        }
        if (step === MAX_STEPS - 1) {
          this.error = `Stopped after ${MAX_STEPS} steps; the request may be too large.`;
        }
      }
    } catch (cause) {
      this.error = String(cause);
    } finally {
      this.running = false;
      this.status = "";
      this.stream = "";
      this.reasoning = "";
    }
  }

  /** Shows the question in the transcript and waits for a click. */
  private async ask(raw: string) {
    let parsed: Choice;
    try {
      parsed = JSON.parse(raw) as Choice;
    } catch {
      return JSON.stringify({ error: "ask_options needs JSON arguments" });
    }
    const question = String(parsed.question ?? "Pick one").trim();
    const options = (parsed.options ?? [])
      .slice(0, 4)
      .map((option) => ({
        label: String(option.label),
        detail: option.detail ? String(option.detail) : undefined,
      }));
    if (options.length < 2) {
      return JSON.stringify({ error: "ask_options needs 2 to 4 options" });
    }
    this.choice = { question, options };
    this.status = "Waiting for your choice…";
    const picked = await new Promise<string>(
      (resolve) => (this.decide = resolve),
    );
    return JSON.stringify({ picked });
  }

  private async complete(config: AiConfig) {
    const collections = app.collections
      .map((collection) => `${collection.name} (${collection.type})`)
      .join(", ");
    // `reasoning` is kept for the transcript only; providers reject it back.
    const history = this.messages.slice(-KEEP).map((message) => {
      if (message.role !== "assistant") return message;
      const { reasoning: _kept, ...rest } = message;
      return rest;
    });
    const channel = new Channel<AiDelta>();
    let streamed = false;
    channel.onmessage = (delta) => {
      if (delta.content) {
        streamed = true;
        this.stream += delta.content;
      }
      if (delta.reasoning) this.reasoning += delta.reasoning;
    };
    const reply = (await api.aiChat(
      {
        model: config.model,
        temperature: 0.2,
        tool_choice: "auto",
        tools,
        messages: [
          {
            role: "system",
            content: `${SYSTEM}\n\nCollections on this server: ${collections || "none yet"}.`,
          },
          ...history,
        ],
      },
      channel,
    )) as Reply;
    const message = reply.choices?.[0]?.message;
    if (!message) {
      throw new Error(reply.error?.message ?? "The provider returned no message.");
    }
    // A gateway that ignored `stream` left the text only in the reply.
    if (!streamed && message.content) this.stream = message.content;
    return message;
  }
}

export const chat = new Chat();
