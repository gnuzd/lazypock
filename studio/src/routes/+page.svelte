<script lang="ts">
  import { app } from "$lib/state.svelte";
  import Connect from "$lib/views/Connect.svelte";
  import Main from "$lib/views/Main.svelte";
  import Welcome from "$lib/views/Welcome.svelte";
  import { fade } from "svelte/transition";
</script>

{#key app.route}
  <div in:fade={{ duration: 200 }}>
    {#if app.route === "welcome"}
      <Welcome />
    {:else if app.route === "connect"}
      <Connect />
    {:else}
      <Main />
    {/if}
  </div>
{/key}
