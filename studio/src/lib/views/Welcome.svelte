<script lang="ts">
  import { z } from "zod";
  import BgWelcome from "$lib/assets/bg-welcome.jpg";
  import { Server, X } from "@lucide/svelte";
  import { app } from "$lib/state.svelte";
  import { createForm } from "$lib/utils/form.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import Input from "$lib/components/ui/Input.svelte";
  import Badge from "$lib/components/ui/Badge.svelte";

  let filter = $state("");

  const form = createForm(
    z.object({
      name: z.string().trim().min(1, "Give the project a name."),
      url: z.string().trim().min(1, "Give the server an admin URL."),
    }),
    { name: "", url: "" },
    {
      onSubmit: async (values) => {
        if (
          app.projects.some(
            (project) =>
              project.name.toLowerCase() === values.name.toLowerCase(),
          )
        )
          return {
            success: false,
            errors: { name: `A project named ${values.name} is already here.` },
          };
        try {
          const project = await app.addProject(
            values.name,
            serverUrl(values.url),
          );
          form.reset();
          await app.open(project);
          return;
        } catch (cause) {
          return { success: false, errors: { _form: String(cause) } };
        }
      },
    },
  );

  const matching = $derived(
    app.projects.filter((project) => {
      const needle = filter.trim().toLowerCase();
      return (
        !needle ||
        project.name.toLowerCase().includes(needle) ||
        project.url.toLowerCase().includes(needle)
      );
    }),
  );

  function serverUrl(value: string) {
    return /^https?:\/\//i.test(value) ? value : `https://${value}`;
  }
</script>

<!-- deep: the fixed backdrop is the mousedown target, and a bare attribute only
     drags on direct clicks. The card opts back out so its text stays selectable. -->
<main
  class="relative flex h-screen items-center justify-center p-8"
  data-tauri-drag-region="deep"
>
  <div
    class="fixed inset-0 bg-cover saturate-50"
    style="background-image: url({BgWelcome});"
  ></div>
  <div
    class="rounded-box border bg-base-100 flex h-[500px] w-full max-w-[880px] overflow-hidden shadow-xl z-10"
    data-tauri-drag-region="false"
  >
    <section
      class="flex w-[360px] shrink-0 flex-col justify-between border-r bg-base-300 p-6"
    >
      <div>
        <div class="flex items-center gap-2">
          <span
            class="flex size-7 items-center justify-center rounded-md bg-primary text-primary-content"
          >
            <Server size={16} strokeWidth={2} />
          </span>
          <h1 class="text-xl font-semibold tracking-tight">lazypock</h1>
        </div>
        <p class="mt-2 text-[13px] leading-5 text-muted">
          The superuser console for your lazypock servers.
        </p>

        <form class="mt-7 flex flex-col gap-4" use:form.enhance>
          <h2
            class="text-[11px] font-bold uppercase tracking-[0.04em] text-muted"
          >
            Add a project
          </h2>
          <label class="flex flex-col gap-1.5">
            <span class="text-[13px] font-medium">Name</span>
            <Input
              bind:value={form.form.name}
              placeholder="Production"
              autocomplete="off"
            />
            {#if form.errors.name}
              <span class="text-[11px] leading-4 text-error"
                >{form.errors.name}</span
              >
            {/if}
          </label>
          <label class="flex flex-col gap-1.5">
            <span class="text-[13px] font-medium">Admin URL</span>
            <Input
              mono
              bind:value={form.form.url}
              placeholder="https://lazypock.example.com:7700"
              spellcheck="false"
              autocomplete="off"
            />
            {#if form.errors.url}
              <span class="text-[11px] leading-4 text-error"
                >{form.errors.url}</span
              >
            {/if}
          </label>
          {#if form.errors._form}
            <p
              class="rounded-md bg-error/10 px-3 py-2 text-[12px] leading-4 text-error"
            >
              {form.errors._form}
            </p>
          {/if}
          <Button type="submit" disabled={form.submitting} class="mt-1 w-full">
            {form.submitting ? "Adding…" : "Add project"}
          </Button>
        </form>
      </div>

      <p class="text-[11px] leading-4 text-muted">
        The URL points at the server's gRPC port. The device key stays on this
        machine.
      </p>
    </section>

    <section class="flex min-w-0 flex-1 flex-col">
      <header class="flex items-center gap-3 border-b px-6 py-4">
        <h2 class="text-[13px] font-semibold">Recent servers</h2>
        <Badge>{app.projects.length}</Badge>
        <Input
          class="ml-auto h-7 w-[180px] text-[12px]"
          bind:value={filter}
          placeholder="Filter projects…"
          aria-label="Filter projects"
        />
      </header>

      <div class="min-h-0 flex-1 overflow-y-auto p-3">
        {#if !app.loaded}
          <div
            class="flex h-full items-center justify-center text-[13px] text-muted"
          >
            Loading…
          </div>
        {:else if matching.length === 0}
          <div
            class="flex h-full flex-col items-center justify-center gap-3 rounded-lg border border-dashed p-8 text-center"
          >
            <Server size={26} class="text-muted" />
            <div>
              <p class="text-[13px] font-medium">
                {filter ? `No projects match “${filter}”.` : "No projects yet"}
              </p>
              <p class="mt-1 text-[12px] text-muted">
                {filter
                  ? "Try a different name or URL."
                  : "Add your first lazypock server on the left to get started."}
              </p>
            </div>
            <p class="max-w-[280px] text-[11px] leading-4 text-muted">
              Your device key is created once per server and signed in locally.
            </p>
          </div>
        {:else}
          <ul class="flex flex-col gap-1">
            {#each matching as project (project.url)}
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
              <li
                class="group flex items-center gap-3 rounded-field px-3 py-2.5 hover:bg-base-300"
                onclick={() => app.open(project)}
              >
                <span
                  class="flex size-8 shrink-0 items-center justify-center rounded-md bg-primary/15 text-[12px] font-semibold text-primary"
                >
                  {project.name.slice(0, 1).toUpperCase()}
                </span>
                <div class="min-w-0 flex-1">
                  <p class="truncate text-[13px] font-medium">{project.name}</p>
                  <p class="truncate font-mono text-[11px] text-muted">
                    {project.url}
                  </p>
                </div>
                <button
                  class="grid size-[26px] place-items-center rounded-field text-muted opacity-0 transition-colors group-hover:opacity-100 hover:bg-base-300 hover:text-base-content"
                  title={`Remove ${project.name}`}
                  aria-label={`Remove ${project.name}`}
                  onclick={(event) => {
                    event.stopPropagation();
                    void app.removeProject(project.url);
                  }}
                >
                  <X size={14} />
                </button>
              </li>
            {/each}
          </ul>
        {/if}
      </div>

      <footer
        class="flex h-7 items-center gap-2 border-t px-4 text-[11px] text-muted"
      >
        <span class="size-1.5 rounded-full bg-success"></span>
        {app.projects.length === 0
          ? "No projects yet — ready for initial setup"
          : "Ready — workspace active"}
        <span class="ml-auto">
          {app.projects.length}
          {app.projects.length === 1 ? "project" : "projects"}
        </span>
      </footer>
    </section>
  </div>
</main>
