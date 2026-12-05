<script lang="ts">
  import { app } from "$lib/state.svelte";
  import Connect from "$lib/views/Connect.svelte";
  import Main from "$lib/views/Main.svelte";
  import Welcome from "$lib/views/Welcome.svelte";
</script>

{#if app.route === "welcome"}
  <Welcome />
{:else if app.route === "connect"}
  <Connect />
{:else}
  <Main />
{/if}
