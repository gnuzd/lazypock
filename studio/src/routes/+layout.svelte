<script lang="ts">
  import "../app.css";
  import Toaster from "$lib/components/ui/Toaster.svelte";
  import DrawerContainer from "$lib/components/ui/DrawerContainer.svelte";

  let { children } = $props();
</script>

<Toaster />
<DrawerContainer />
{@render children()}
