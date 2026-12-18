<script lang="ts">
  import { z } from "zod";
  import { onMount } from "svelte";
  import {
    ArrowLeft,
    KeyRound,
    LoaderCircle,
    ShieldCheck,
    TriangleAlert,
  } from "@lucide/svelte";
  import { app } from "$lib/state.svelte";
  import { createForm } from "$lib/utils/form.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import Input from "$lib/components/ui/Input.svelte";

  const form = createForm(
    z.object({
      setupToken: z
        .string()
        .trim()
        .min(1, "Paste the setup token the server printed at its first start."),
      deviceName: z
        .string()
        .trim()
        .min(
          1,
          "Give this device a name, so the server can tell its devices apart.",
        ),
    }),
    { setupToken: "", deviceName: "Studio on this device" },
    {
      onSubmit: async (values) => {
        await app.enroll(values.setupToken, values.deviceName);
      },
    },
  );

  onMount(() => {
    if (app.step === "checking" && !app.health && !app.error) void app.check();
  });

  const clockHint = $derived(/timestamp|clock/i.test(app.error));
  const shownError = $derived(app.error);
</script>

<main
  class="flex h-screen items-center justify-center bg-base-200 p-8"
  data-tauri-drag-region="deep"
>
  <div
    class="rounded-box border bg-base-100 w-full max-w-[460px] p-7 shadow-xl"
    data-tauri-drag-region="false"
  >
    <div class="mt-1 flex items-center gap-3">
      <span
        class="flex size-9 items-center justify-center rounded-box bg-primary/15 text-primary"
      >
        <ShieldCheck size={18} />
      </span>
      <div class="min-w-0">
        <h1 class="truncate text-[15px] font-semibold">
          {app.project?.name ?? "Connect"}
        </h1>
        <p class="truncate font-mono text-[11px] text-muted">
          {app.project?.url ?? ""}
        </p>
      </div>
    </div>

    <ol class="mt-6 flex items-center gap-2 text-[11px] text-muted">
      <li class="flex items-center gap-1.5">
        <span class="size-1.5 rounded-full bg-success"></span> Reach server
      </li>
      <li class="h-px flex-1 bg-base-content/25"></li>
      <li
        class="flex items-center gap-1.5"
        aria-current={app.step !== "enroll" ? "step" : undefined}
      >
        <span
          class="size-1.5 rounded-full {app.step === 'enroll'
            ? 'bg-base-content/25'
            : 'bg-success'}"
        ></span>
        Verify device
      </li>
      <li class="h-px flex-1 bg-base-content/25"></li>
      <li class="flex items-center gap-1.5">
        <span
          class="size-1.5 rounded-full {app.step === 'enroll'
            ? 'bg-base-content/25'
            : 'bg-success'}"
        ></span>
        Enter
      </li>
    </ol>

    {#if app.step === "checking" && !app.error}
      <div
        class="mt-7 flex items-center gap-3 rounded-field border bg-base-300 px-4 py-5"
      >
        <LoaderCircle size={18} class="animate-spin text-primary" />
        <div>
          <p class="text-[13px] font-medium">Checking the server…</p>
          <p class="mt-0.5 text-[12px] text-muted">Health, then device key.</p>
        </div>
      </div>
    {:else if app.step === "signing"}
      <div
        class="mt-7 flex items-center gap-3 rounded-field border bg-base-300 px-4 py-5"
      >
        <LoaderCircle size={18} class="animate-spin text-primary" />
        <div>
          <p class="text-[13px] font-medium">Signing in with this device…</p>
          <p class="mt-0.5 text-[12px] text-muted">
            {app.device?.deviceName ?? app.session?.deviceName ?? "Device key"}
          </p>
        </div>
      </div>
    {:else if app.step === "enroll"}
      <form class="mt-7 flex flex-col gap-4" use:form.enhance>
        <div class="rounded-md border bg-base-300 px-3 py-2.5">
          <p class="flex items-center gap-2 text-[12px] font-medium">
            <KeyRound size={14} class="text-primary" /> Enroll this device
          </p>
          <p class="mt-1 text-[11px] leading-4 text-muted">
            The server printed a one-time setup token when it first started.
          </p>
        </div>

        <label class="flex flex-col gap-1.5">
          <span class="text-[13px] font-medium">Setup token</span>
          <Input
            mono
            bind:value={form.form.setupToken}
            placeholder="paste the token"
            spellcheck="false"
            autocomplete="off"
          />
          {#if form.errors.setupToken}
            <span class="text-[11px] leading-4 text-error"
              >{form.errors.setupToken}</span
            >
          {/if}
        </label>

        <label class="flex flex-col gap-1.5">
          <span class="text-[13px] font-medium">Device name</span>
          <Input
            bind:value={form.form.deviceName}
            placeholder="Studio on this device"
            autocomplete="off"
          />
          {#if form.errors.deviceName}
            <span class="text-[11px] leading-4 text-error"
              >{form.errors.deviceName}</span
            >
          {/if}
        </label>

        <div class="space-y-2">
          <Button
            type="submit"
            disabled={form.submitting || app.busy}
            class="w-full"
          >
            {form.submitting || app.busy ? "Enrolling…" : "Enroll and sign in"}
          </Button>
          <Button
            variant="ghost"
            onclick={() => app.backToWelcome()}
            class="w-full">Choose another project</Button
          >
        </div>
      </form>
    {/if}

    {#if shownError}
      <div
        class="mt-4 rounded-md border border-error/30 bg-error/10 px-3 py-2.5"
      >
        <p class="flex items-start gap-2 text-[12px] leading-4 text-error">
          <TriangleAlert size={14} class="mt-px shrink-0" />
          <span>{shownError}</span>
        </p>
        {#if clockHint}
          <p class="mt-1.5 pl-6 text-[11px] leading-4 text-error/80">
            This usually means the server and this machine disagree about the
            time. Check both clocks, then try again.
          </p>
        {/if}
        <div class="mt-2.5 flex justify-end gap-2">
          {#if app.step !== "enroll"}
            <Button
              variant="ghost"
              size="sm"
              onclick={() => app.backToWelcome()}>Choose another project</Button
            >
          {/if}
          <Button variant="outline" size="sm" onclick={() => void app.check()}>
            Try again
          </Button>
        </div>
      </div>
    {/if}
  </div>
</main>
