/** The assistant's conversation and its provider settings, kept outside the view
 *  so switching rail sections does not throw the chat away. */

import { api, type AiConfig } from "$lib/api";
import { app } from "$lib/state.svelte";
import { SYSTEM, runTool, tools, type ToolCall, type Wire } from "./tools";

/** One request may need a few rounds of tool calls; this bounds a runaway loop. */
const MAX_STEPS = 12;
/** Older turns are dropped: the schema is read again by tools, not remembered. */
const KEEP = 40;

type Reply = {
  choices?: { message?: { content?: string | null; tool_calls?: ToolCall[] } }[];
  error?: { message?: string };
};

class Chat {
  messages = $state<Wire[]>([]);
  running = $state(false);
  /** What the assistant is doing right now, under the composer. */
  status = $state("");
  error = $state("");
  config = $state<AiConfig | null>(null);
  loaded = $state(false);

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
    this.error = "";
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
        const message = await this.complete(config);
        const calls = message.tool_calls ?? [];
        this.messages.push({
          role: "assistant",
          content: message.content ?? null,
          ...(calls.length ? { tool_calls: calls } : {}),
        });
        if (!calls.length) break;

        for (const call of calls) {
          this.status = `${call.function.name}…`;
          const result = await runTool(call);
          this.messages.push({
            role: "tool",
            tool_call_id: call.id,
            name: call.function.name,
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
    }
  }

  private async complete(config: AiConfig) {
    const collections = app.collections
      .map((collection) => `${collection.name} (${collection.type})`)
      .join(", ");
    const history = this.messages.slice(-KEEP);
    const reply = (await api.aiChat({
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
    })) as Reply;
    const message = reply.choices?.[0]?.message;
    if (!message) {
      throw new Error(reply.error?.message ?? "The provider returned no message.");
    }
    return message;
  }
}

export const chat = new Chat();
