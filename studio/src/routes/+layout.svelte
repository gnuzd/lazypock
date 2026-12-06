<script lang="ts">
  import "../app.css";
  import Toaster from "$lib/components/ui/Toaster.svelte";

  let { children } = $props();
</script>

<Toaster />
{@render children()}
